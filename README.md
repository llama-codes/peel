# Peel

Peel a screenshot off your Windows desktop and keep it floating above your other windows. Grab a chart, drag it next to your notes, or paste it straight into a chat.

We're vibe-coding this one for fun. We wanted to play around with Rust and [Rune](https://github.com/anomalyco/rune) and see how much desktop magic we could squeeze into a screenshot tool. Expect a few rough edges.

## Run it

You'll need Windows x64, Git, and Visual Studio Build Tools with the **Desktop development with C++** workload and a Windows SDK.

In PowerShell, clone the repo and launch Peel.

```powershell
git clone https://github.com/llama-codes/peel.git
cd peel
.\build.ps1 -Run
```

The first run downloads Rust into `.tools` and builds Peel. Later runs reuse that local toolchain.

## Use it

1. Press **Ctrl+Shift+4** or choose **Capture** from the system tray. Drag to select a region on the monitor under your pointer. Press **Esc** to cancel.
2. Release to copy the original crop to your clipboard. The screenshot also floats above your desktop. Drag it wherever you like.
3. Hover over the cutout and choose **Edit**. Pick a background, change the aspect ratio, or adjust padding, corners, and shadow.
4. Choose **Copy** to put the edited image on your clipboard or **Save** to export a PNG. **Reset to original** clears your edits.

Peel keeps one cutout at a time. Copy or save any edits before starting another capture. Click **×** to dismiss the cutout or choose **Exit** from the tray to quit Peel.

## Contribute

Got a fun idea or found a bug? [Open an issue](https://github.com/llama-codes/peel/issues) or send a pull request.

## License

[MIT](LICENSE)
