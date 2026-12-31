//! Native desktop entry point.

use eframe::egui;

fn main() -> eframe::Result {
    prefer_xwayland_for_tray();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("jigit")
            .with_app_id("jigit")
            .with_inner_size([1180.0, 780.0])
            .with_min_inner_size([920.0, 600.0])
            .with_icon(window_icon()),
        ..Default::default()
    };

    eframe::run_native(
        "jigit",
        options,
        Box::new(|cc| Ok(Box::new(jigit::ui::JigitApp::new(cc)))),
    )
}

/// On niri, native Wayland windows cannot be hidden: winit's `set_visible` is a
/// no-op on Wayland and niri ignores `xdg_toplevel.set_minimized`. XWayland
/// supports unmapping, which makes close-to-tray work. Set
/// `JIGIT_NATIVE_WAYLAND=1` to force native Wayland.
fn prefer_xwayland_for_tray() {
    #[cfg(target_os = "linux")]
    {
        if std::env::var_os("JIGIT_NATIVE_WAYLAND").is_some_and(|value| !value.is_empty()) {
            return;
        }
        let desktop = std::env::var("XDG_CURRENT_DESKTOP")
            .unwrap_or_default()
            .to_ascii_lowercase();
        let is_niri = desktop.split([':', ';']).any(|part| part == "niri");
        let has_x11 = std::env::var_os("DISPLAY").is_none_or(|value| !value.is_empty());
        let has_wayland =
            std::env::var_os("WAYLAND_DISPLAY").is_some_and(|value| !value.is_empty());
        if is_niri && has_x11 && has_wayland {
            // SAFETY: called at startup before any threads are spawned.
            unsafe {
                std::env::remove_var("WAYLAND_DISPLAY");
                std::env::remove_var("WAYLAND_SOCKET");
            }
        }
    }
}

/// A 32x32 RGBA window icon echoing the Fjord mountain mark.
fn window_icon() -> egui::IconData {
    const SIZE: usize = 32;
    egui::IconData {
        rgba: jigit::icon::rgba(SIZE),
        width: SIZE as u32,
        height: SIZE as u32,
    }
}
