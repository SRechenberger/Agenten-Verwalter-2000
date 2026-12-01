fn main() {
    // Die Beispiele (Proben) linken wie die App gegen Tauri/wry; unter Windows
    // braucht das Common-Controls v6 (comctl32, etwa `TaskDialogIndirect`).
    // `tauri_build` bettet das Manifest nur in die App-Binary ein, ohne es
    // startet eine Probe mit STATUS_ENTRYPOINT_NOT_FOUND (0xc0000139).
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows")
        && std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc")
    {
        println!("cargo:rustc-link-arg-examples=/MANIFEST:EMBED");
        println!(
            "cargo:rustc-link-arg-examples=/MANIFESTDEPENDENCY:type='win32' name='Microsoft.Windows.Common-Controls' version='6.0.0.0' processorArchitecture='*' publicKeyToken='6595b64144ccf1df' language='*'"
        );
    }
    tauri_build::build()
}
