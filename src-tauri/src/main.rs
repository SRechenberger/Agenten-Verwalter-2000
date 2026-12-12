// Prevents additional console window on Windows in release, DO NOT REMOVE!!
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(String::as_str) == Some(verwalter_lib::standalone::SUBCOMMAND) {
        std::process::exit(verwalter_lib::standalone::run(args[2..].to_vec()));
    }
    if args.get(1).map(String::as_str) == Some(verwalter_lib::codex::SUBCOMMAND) {
        std::process::exit(verwalter_lib::codex::run(args[2..].to_vec()));
    }
    // Unter X11 legt WebKitGTK mit NVIDIA-Treibern keine GBM-Puffer an ("Failed to create GBM
    // buffer"), das Fenster bleibt leer; FORCE_SHM reicht die Bilder über Shared Memory und
    // rendert weiter mit der GPU. WEBKIT_DISABLE_DMABUF_RENDERER=1 nähme die GPU ganz weg und
    // machte die Oberfläche träge (#414). Unter Wayland setzen wir nichts; ein selbst gesetzter
    // Wert gilt (Regeln in `webkit_renderer`).
    // ponytail: FORCE_SHM gilt unter X11 für jede GPU; mit Mesa (AMD/Intel) ginge DMA-BUF auch
    // ohne, die Übergabe über Shared Memory kostet dort eine Kopie; auf NVIDIA beschränken,
    // falls das spürbar wird.
    #[cfg(target_os = "linux")]
    if let Some((name, value)) =
        verwalter_lib::webkit_renderer::renderer_override(|name| std::env::var_os(name))
    {
        // SAFETY: Hier läuft noch kein zweiter Thread; Tauri startet erst danach.
        unsafe { std::env::set_var(name, value) };
    }
    verwalter_lib::run()
}
