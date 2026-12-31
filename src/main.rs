//! Native desktop entry point.

use eframe::egui;

fn main() -> eframe::Result {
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

/// A 32x32 RGBA window icon echoing the Fjord mountain mark.
fn window_icon() -> egui::IconData {
    const SIZE: usize = 32;
    egui::IconData {
        rgba: jigit::icon::rgba(SIZE),
        width: SIZE as u32,
        height: SIZE as u32,
    }
}
