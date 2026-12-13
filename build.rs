fn main() {
    // Rune builds the overlay renderer on the main thread. Its debug frames
    // exceed the default 1 MiB MSVC stack. Leave the initial commit unchanged.
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        println!("cargo::rustc-link-arg-bin=peel=/STACK:8388608");
    }
}
