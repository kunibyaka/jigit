//! Native desktop entry point.

fn main() -> eframe::Result {
    eframe::run_native(
        "jigit",
        eframe::NativeOptions::default(),
        Box::new(|_cc| Ok(Box::new(Jigit))),
    )
}

struct Jigit;

impl eframe::App for Jigit {
    fn ui(&mut self, ui: &mut eframe::egui::Ui, _frame: &mut eframe::Frame) {
        ui.label("jigit");
    }
}
