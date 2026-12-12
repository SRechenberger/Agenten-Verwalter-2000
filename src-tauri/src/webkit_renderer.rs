//! Welche Umgebungsvariable WebKitGTK unter Linux vor dem Start bekommt.
//!
//! 1. Ist `WEBKIT_DISABLE_DMABUF_RENDERER` oder `WEBKIT_DMABUF_RENDERER_FORCE_SHM`
//!    gesetzt (jeder Wert, auch leer), bleibt alles, wie es ist.
//! 2. Unter Wayland setzen wir nichts: `WAYLAND_DISPLAY` ist nicht leer und der erste
//!    Eintrag von `GDK_BACKEND` (Komma-getrennt) ist nicht `x11`; fehlt `GDK_BACKEND`,
//!    zählt nur `WAYLAND_DISPLAY`.
//! 3. Sonst (X11) gilt `WEBKIT_DMABUF_RENDERER_FORCE_SHM=1`.

use std::ffi::OsString;

const DISABLE: &str = "WEBKIT_DISABLE_DMABUF_RENDERER";
const FORCE_SHM: &str = "WEBKIT_DMABUF_RENDERER_FORCE_SHM";

/// Name und Wert, die vor dem Start zu setzen sind, oder `None`. `var` liest die Umgebung.
pub fn renderer_override(
    var: impl Fn(&str) -> Option<OsString>,
) -> Option<(&'static str, &'static str)> {
    if var(DISABLE).is_some() || var(FORCE_SHM).is_some() {
        return None;
    }
    let wayland_display = var("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty());
    let backend_is_x11 = var("GDK_BACKEND")
        .is_some_and(|v| v.to_str().and_then(|s| s.split(',').next()) == Some("x11"));
    if wayland_display && !backend_is_x11 {
        return None;
    }
    Some((FORCE_SHM, "1"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn decide(env: &[(&str, &str)]) -> Option<(&'static str, &'static str)> {
        let map: HashMap<&str, &str> = env.iter().copied().collect();
        renderer_override(|name| map.get(name).map(OsString::from))
    }

    const SHM: Option<(&str, &str)> = Some((FORCE_SHM, "1"));

    #[test]
    fn x11_forces_shm() {
        assert_eq!(decide(&[]), SHM);
    }

    #[test]
    fn wayland_sets_nothing() {
        assert_eq!(decide(&[("WAYLAND_DISPLAY", "wayland-0")]), None);
    }

    #[test]
    fn empty_wayland_display_counts_as_x11() {
        assert_eq!(decide(&[("WAYLAND_DISPLAY", "")]), SHM);
    }

    #[test]
    fn gdk_backend_x11_under_wayland_forces_shm() {
        let env = [("WAYLAND_DISPLAY", "wayland-0"), ("GDK_BACKEND", "x11")];
        assert_eq!(decide(&env), SHM);
    }

    #[test]
    fn gdk_backend_takes_its_first_entry() {
        let x11_first = [("WAYLAND_DISPLAY", "w"), ("GDK_BACKEND", "x11,wayland")];
        assert_eq!(decide(&x11_first), SHM);
        let wayland_first = [("WAYLAND_DISPLAY", "w"), ("GDK_BACKEND", "wayland,x11")];
        assert_eq!(decide(&wayland_first), None);
    }

    #[test]
    fn own_disable_value_is_left_alone() {
        assert_eq!(decide(&[(DISABLE, "")]), None);
        assert_eq!(decide(&[(DISABLE, "0")]), None);
    }

    #[test]
    fn own_force_shm_value_is_left_alone() {
        assert_eq!(decide(&[(FORCE_SHM, "0")]), None);
        assert_eq!(decide(&[(FORCE_SHM, "")]), None);
    }
}
