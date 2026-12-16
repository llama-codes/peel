#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(not(target_os = "windows"))]
compile_error!("Peel currently supports Windows only");

mod native;
mod selector;
mod annotate;
mod annotation_render;
mod cutout;
mod toolbar;
mod export;
mod composition;
mod editor;
mod icons;
mod magic;

use std::sync::{Arc, Mutex, MutexGuard};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use rune::{
    App, AppHandle, AppSpec, Cx, DisplayTarget, El, KeyPolicy, NativeDisplayId, OverlayInput,
    OverlayLevel, OverlayOptions, OverlayPlacement, OverlaySpec, Pixels, Tray, TrayEvent,
    TrayIcon, TrayItem, TraySpec, el,
};

use native::{DesktopCapture, InputSample, Monitor, Point, RectPx};
use selector::{SelectorState, view};
use cutout::{CutoutLayout, CutoutState};

struct MonitorOverlay {
    monitor: Monitor,
    handle: rune::OverlayHandle<SelectorState>,
}

struct CutoutOverlay {
    monitor: Monitor,
    handle: rune::OverlayHandle<CutoutState>,
    dismiss_handle: Arc<Mutex<Option<rune::OverlayHandle<CutoutState>>>>,
    note_editor: Arc<Mutex<Option<native::NoteEditor>>>,
    visible: Arc<AtomicBool>,
}

struct SelectionSession {
    capture: DesktopCapture,
    overlay_index: usize,
    reduced_motion: bool,
    last_left_down: bool,
    last_cursor: Point,
    start: Option<Point>,
    selection: Option<RectPx>,
    charge_started: Option<Instant>,
    last_charge_frame: Instant,
}

struct CaptureController {
    overlays: Vec<MonitorOverlay>,
    cutouts: Vec<CutoutOverlay>,
    active: Mutex<Option<SelectionSession>>,
    app: AppHandle<()>,
    stop: Arc<AtomicBool>,
    capture_active: Arc<AtomicBool>,
    pointer_active: Arc<AtomicBool>,
    undo_active: Arc<AtomicBool>,
}

impl CaptureController {
    fn begin_capture(self: &Arc<Self>) {
        let active = lock(&self.active);
        if active.is_some() {
            return;
        }
        drop(active);

        self.close_note_editors();

        if let Some(cutout) = self
            .cutouts
            .iter()
            .find(|cutout| cutout.visible.load(Ordering::Acquire))
        {
            let controller = Arc::clone(self);
            cutout.handle.after_hidden(move |_, _| controller.begin_capture_ready());
            self.hide_cutouts();
            return;
        }
        self.hide_cutouts();

        self.begin_capture_ready();
    }

    fn begin_capture_ready(&self) {
        let mut active = lock(&self.active);
        if active.is_some() {
            return;
        }
        let cursor = match native::cursor_position() {
            Ok(cursor) => cursor,
            Err(error) => {
                eprintln!("Peel: could not locate the cursor: {error}");
                return;
            }
        };
        let Some((overlay_index, overlay)) = self
            .overlays
            .iter()
            .enumerate()
            .find(|(_, overlay)| overlay.monitor.bounds().contains(cursor))
        else {
            eprintln!("Peel: cursor is not on an available monitor");
            return;
        };
        let monitor = overlay.monitor;
        let capture = match DesktopCapture::capture(monitor) {
            Ok(capture) => capture,
            Err(error) => {
                eprintln!("Peel: desktop capture failed: {error}");
                return;
            }
        };
        let reduced_motion = native::reduced_motion();

        let pixels = Pixels::from_rgba(
            monitor.width as u32,
            monitor.height as u32,
            capture.rgba.clone(),
        );
        overlay.handle.update(move |state, tx| {
            tx.settle();
            state.screenshot = Some(pixels);
            state.selection = None;
            state.cursor = cursor;
            state.drag_start = None;
            state.charge_enabled = !reduced_motion;
            state.charge_elapsed = 0.0;
        });

        *active = Some(SelectionSession {
            capture,
            overlay_index,
            reduced_motion,
            last_left_down: native::left_button_down(),
            last_cursor: cursor,
            start: None,
            selection: None,
            charge_started: None,
            last_charge_frame: Instant::now(),
        });
        self.capture_active.store(true, Ordering::Release);
        overlay.handle.show();
    }

    fn handle_input(self: &Arc<Self>, input: InputSample) {
        let mut active = lock(&self.active);
        let Some(session) = active.as_mut() else {
            drop(active);
            self.handle_cutout_pointer(input);
            return;
        };
        let overlay_index = session.overlay_index;
        let overlay = &self.overlays[overlay_index];
        let bounds = session.capture.monitor.bounds();
        let previous_selection = session.selection;

        if input.escape_down {
            self.capture_active.store(false, Ordering::Release);
            let controller = Arc::clone(self);
            overlay.handle.after_hidden(move |_, _| {
                let mut active = lock(&controller.active);
                if active.as_ref().is_some_and(|session| session.overlay_index == overlay_index) {
                    active.take();
                }
            });
            self.hide_and_release_frame(overlay_index);
            return;
        }

        let cursor = if session.start.is_some() {
            clamp_point(bounds, input.cursor)
        } else {
            input.cursor
        };
        if input.left_down && !session.last_left_down && bounds.contains(cursor) {
            session.start = Some(cursor);
            session.selection = Some(RectPx::from_points(cursor, cursor));
            session.charge_started = Some(Instant::now());
        } else if let Some(start) = session.start {
            let clamped = clamp_point(bounds, cursor);
            session.selection = Some(RectPx::from_points(start, clamped));
        }

        let selection = session.selection;
        let drag_start = session.start;
        let charge_elapsed = session.charge_started.map_or(0.0, |started| started.elapsed().as_secs_f32());
        let reduced_motion = session.reduced_motion;
        let display_cursor = session.start.map(|_| clamp_point(bounds, cursor));
        let now = Instant::now();
        let charge_frame_due = !reduced_motion
            && input.left_down
            && session.start.is_some()
            && now.duration_since(session.last_charge_frame) >= Duration::from_millis(33);
        let redraw = match (selection, display_cursor) {
            (Some(selection), Some(cursor)) => {
                let changed = Some(selection) != previous_selection || cursor != session.last_cursor || charge_frame_due;
                session.last_cursor = cursor;
                if charge_frame_due {
                    session.last_charge_frame = now;
                }
                changed
            }
            _ => false,
        };
        let released = !input.left_down && session.last_left_down && session.start.is_some();
        session.last_left_down = input.left_down;

        if redraw {
            if let (Some(selection), Some(cursor)) = (selection, display_cursor) {
                overlay.handle.update(move |state, tx| {
                    // These are external pointer samples, so Rune cannot infer a drag.
                    tx.instant();
                    state.cursor = cursor;
                    state.selection = Some(selection);
                    state.drag_start = drag_start;
                    state.charge_elapsed = charge_elapsed;
                });
            }
        }

        if released {
            let completed_crop = selection.and_then(|selection| {
                match session.capture.crop(selection) {
                    Ok(crop) => Some((selection, crop)),
                    Err(error) => {
                        eprintln!("Peel: selected crop failed: {error}");
                        None
                    }
                }
            });

            if let Some((_, (width, height, pixels))) = &completed_crop {
                if let Err(error) = native::write_clipboard_dib(*width, *height, pixels) {
                    eprintln!("Peel: clipboard copy failed: {error}");
                }
            }

            self.capture_active.store(false, Ordering::Release);
            let controller = Arc::clone(self);
            overlay.handle.after_hidden(move |_, _| {
                if let Some((selection, (width, height, pixels))) = completed_crop {
                    controller.show_cutout(overlay_index, selection, cursor, width, height, pixels, reduced_motion);
                }
                let mut active = lock(&controller.active);
                if active.as_ref().is_some_and(|session| session.overlay_index == overlay_index) {
                    active.take();
                }
            });
            self.hide_and_release_frame(overlay_index);
        }
    }

    fn handle_cutout_pointer(&self, input: InputSample) {
        for cutout in &self.cutouts {
            if !cutout.visible.load(Ordering::Acquire) {
                continue;
            }
            cutout.handle.update(move |state, tx| {
                if state.handle_annotation_pointer(input.cursor, input.left_down, tx) {
                    tx.instant();
                }
            });
        }
    }

    fn undo_annotations(&self) {
        if lock(&self.active).is_some() {
            return;
        }
        for cutout in &self.cutouts {
            if !cutout.visible.load(Ordering::Acquire) {
                continue;
            }
            cutout.handle.update(|state, _| {
                state.undo_annotations();
            });
        }
    }

    fn hide_cutouts(&self) {
        self.pointer_active.store(false, Ordering::Release);
        self.undo_active.store(false, Ordering::Release);
        for cutout in &self.cutouts {
            close_note_editor(&cutout.note_editor);
            if cutout.visible.load(Ordering::Acquire) {
                let visible = Arc::clone(&cutout.visible);
                cutout.handle.after_hidden(move |_, _| visible.store(false, Ordering::Release));
            }
            lock(&cutout.dismiss_handle).take();
            cutout.handle.set_input(OverlayInput::None);
            cutout.handle.hide();
            cutout.handle.update(|state, _| state.clear());
        }
    }

    fn close_note_editors(&self) {
        for cutout in &self.cutouts {
            close_note_editor(&cutout.note_editor);
        }
    }

    fn show_cutout(&self, overlay_index: usize, selection: RectPx, release_point: Point, width: u32, height: u32, rgba: Vec<u8>, reduced_motion: bool) {
        let cutout = &self.cutouts[overlay_index];
        let Some(layout) = CutoutLayout::new(cutout.monitor, selection, release_point, reduced_motion) else { return };

        self.hide_cutouts();
        *lock(&cutout.dismiss_handle) = Some(cutout.handle.clone());
        cutout.handle.set_display(DisplayTarget::Native(NativeDisplayId::Windows(cutout.monitor.handle)));
        cutout.handle.set_placement(Some(layout.placement));
        cutout.handle.set_input(OverlayInput::Regions);
        cutout.handle.update(move |state, _| {
            state.present(Pixels::from_rgba(width, height, rgba), layout);
        });
        self.pointer_active.store(true, Ordering::Release);
        self.undo_active.store(false, Ordering::Release);
        cutout.visible.store(true, Ordering::Release);
        cutout.handle.show();
    }

    fn hide_and_release_frame(&self, overlay_index: usize) {
        let overlay = &self.overlays[overlay_index];
        overlay.handle.hide();
        overlay.handle.update(|state, tx| {
            tx.settle();
            state.screenshot = None;
            state.selection = None;
            state.drag_start = None;
            state.charge_enabled = false;
        });
    }

    fn exit(&self) {
        self.stop.store(true, Ordering::Release);
        let mut active = lock(&self.active);
        if let Some(session) = active.take() {
            self.hide_and_release_frame(session.overlay_index);
        }
        self.capture_active.store(false, Ordering::Release);
        self.hide_cutouts();
        self.app.quit();
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    native::set_dpi_awareness();
    let monitors = native::enumerate_monitors()?;
    let available_monitors = monitors.clone();

    let mut app = App::new(AppSpec::new("Peel", (1.0, 1.0), || (), empty_view)).windowless();
    let pointer_active = Arc::new(AtomicBool::new(false));
    let undo_active = Arc::new(AtomicBool::new(false));
    let cutout_capturable = std::env::var_os("PEEL_DEBUG_CAPTURE").is_some();
    let mut overlays = Vec::with_capacity(monitors.len());
    let mut cutouts = Vec::with_capacity(monitors.len());
    for monitor in monitors {
        let options = OverlayOptions {
            display: DisplayTarget::Native(NativeDisplayId::Windows(monitor.handle)),
            placement: Some(OverlayPlacement::FullScreen),
            prewarm: true,
            input: OverlayInput::All,
            keys: KeyPolicy::None,
            exclude_from_capture: true,
            ..Default::default()
        };
        let spec = OverlaySpec::new("Peel selector", monitor.logical_size(), view)
            .options(options)
            .interactive(true);
        let handle = app.overlay(
            spec,
            SelectorState {
                monitor,
                screenshot: None,
                selection: None,
                cursor: Point { x: monitor.left, y: monitor.top },
                drag_start: None,
                charge_enabled: false,
                charge_elapsed: 0.0,
            },
        );
        overlays.push(MonitorOverlay { monitor, handle });

        let dismiss_handle = Arc::new(Mutex::new(None));
        let note_editor = Arc::new(Mutex::new(None));
        let visible = Arc::new(AtomicBool::new(false));
        let cutout_options = OverlayOptions {
            display: DisplayTarget::Native(NativeDisplayId::Windows(monitor.handle)),
            placement: Some(OverlayPlacement::Rect {
                x: 0.0,
                y: 0.0,
                width: 1.0,
                height: 1.0,
            }),
            level: OverlayLevel::AboveStatus,
            input: OverlayInput::Regions,
            keys: KeyPolicy::None,
            exclude_from_capture: !cutout_capturable,
            ..Default::default()
        };
        let cutout_spec = OverlaySpec::new("Peel cutout", (1.0, 1.0), cutout::view)
            .options(cutout_options)
            .animate_reveal()
            .interactive(true);
        let cutout_handle = app.overlay(
            cutout_spec,
            CutoutState::new(
                Arc::clone(&dismiss_handle),
                Arc::clone(&note_editor),
                Arc::clone(&visible),
                Arc::clone(&pointer_active),
                Arc::clone(&undo_active),
                monitor,
                available_monitors.clone(),
            ),
        );
        cutouts.push(CutoutOverlay {
            monitor,
            handle: cutout_handle,
            dismiss_handle,
            note_editor,
            visible,
        });
    }

    let stop = Arc::new(AtomicBool::new(false));
    let capture_active = Arc::new(AtomicBool::new(false));
    let controller = Arc::new(CaptureController {
        overlays,
        cutouts,
        active: Mutex::new(None),
        app: app.handle(),
        stop: Arc::clone(&stop),
        capture_active: Arc::clone(&capture_active),
        pointer_active: Arc::clone(&pointer_active),
        undo_active: Arc::clone(&undo_active),
    });

    let tray_controller = Arc::clone(&controller);
    let tray = Tray::new(
        TraySpec::new("com.peel.capture", "Peel", tray_icon())
            .tooltip("Peel screen capture")
            .menu(vec![
                TrayItem::Action { id: "capture".into(), label: "Capture".into(), enabled: true },
                TrayItem::Separator,
                TrayItem::Action { id: "exit".into(), label: "Exit".into(), enabled: true },
            ]),
        move |event| match event {
            TrayEvent::Activate { .. } => tray_controller.begin_capture(),
            TrayEvent::Menu(id) if id == "capture" => tray_controller.begin_capture(),
            TrayEvent::Menu(id) if id == "exit" => tray_controller.exit(),
            _ => {}
        },
    )?;

    let input_controller = Arc::clone(&controller);
    let hotkey_controller = Arc::clone(&controller);
    let undo_controller = Arc::clone(&controller);
    native::spawn_input_monitor(
        Arc::clone(&stop),
        capture_active,
        pointer_active,
        undo_active,
        move |sample| input_controller.handle_input(sample),
        move || hotkey_controller.begin_capture(),
        move || undo_controller.undo_annotations(),
    );

    app.run();
    stop.store(true, Ordering::Release);
    drop(tray);
    Ok(())
}

fn empty_view(_: &(), _: &mut Cx<()>) -> El {
    el()
}

fn close_note_editor(editor: &Mutex<Option<native::NoteEditor>>) {
    let editor = lock(editor).take();
    if let Some(editor) = editor {
        native::close_note_editor(editor);
    }
}

fn tray_icon() -> TrayIcon {
    let mut rgba = vec![0u8; 16 * 16 * 4];
    for y in 0..16 {
        for x in 0..16 {
            let on_crosshair = ((x == 7 || x == 8) && (2..=13).contains(&y))
                || ((y == 7 || y == 8) && (2..=13).contains(&x));
            if on_crosshair {
                let offset = (y * 16 + x) * 4;
                rgba[offset..offset + 4].copy_from_slice(&[186, 168, 255, 255]);
            }
        }
    }
    TrayIcon::rgba(16, 16, rgba)
}

fn clamp_point(bounds: RectPx, point: Point) -> Point {
    Point {
        x: point.x.clamp(bounds.left, bounds.right - 1),
        y: point.y.clamp(bounds.top, bounds.bottom - 1),
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}
