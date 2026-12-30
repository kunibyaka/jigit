//! Native desktop entry point.

use eframe::egui;

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("jigit")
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
    let mut rgba = vec![0u8; SIZE * SIZE * 4];
    let brand = [0x2A, 0x86, 0x9C];
    let snow = [0xD9, 0xEF, 0xF3];
    let gold = [0xF0, 0xC8, 0x6A];

    for y in 0..SIZE {
        for x in 0..SIZE {
            let fx = x as f32 / SIZE as f32;
            let fy = y as f32 / SIZE as f32;
            let mut color = brand;

            // Two mountain ridges.
            let ridge1 = 0.70 - (fx - 0.34).abs() * 1.25;
            let ridge2 = 0.70 - (fx - 0.70).abs() * 1.15;
            let ridge = ridge1.min(ridge2);
            if fy > ridge && fy < 0.78 {
                color = if fy < ridge + 0.09 { snow } else { brand };
            }
            // Waterline.
            if (0.78..0.84).contains(&fy) {
                color = gold;
            }
            // Rounded-square mask.
            let dx = (fx - 0.5).abs();
            let dy = (fy - 0.5).abs();
            let alpha = if dx > 0.44 && dy > 0.44 && (dx - 0.44).hypot(dy - 0.44) > 0.06 {
                0
            } else {
                255
            };

            let i = (y * SIZE + x) * 4;
            rgba[i..i + 3].copy_from_slice(&color);
            rgba[i + 3] = alpha;
        }
    }

    egui::IconData {
        rgba,
        width: SIZE as u32,
        height: SIZE as u32,
    }
}
