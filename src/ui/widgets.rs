//! Small, reusable Fjord-styled building blocks.

use crate::model::{ForgeKind, ItemState, SubjectType};
use crate::theme::{Palette, card_frame};
use egui::{Color32, RichText, Sense, Stroke, Vec2};

/// Jigit's own geometric mountain mark (not the Codeberg logo).
pub fn logo(ui: &mut egui::Ui, p: &Palette, size: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    let x = rect.left();
    let y = rect.top();
    let s = size;
    let paint = ui.painter();

    paint.rect_filled(rect, 4.0, p.brand);
    paint.add(egui::Shape::convex_polygon(
        vec![
            egui::pos2(x + s * 0.12, y + s * 0.68),
            egui::pos2(x + s * 0.36, y + s * 0.28),
            egui::pos2(x + s * 0.55, y + s * 0.56),
            egui::pos2(x + s * 0.70, y + s * 0.36),
            egui::pos2(x + s * 0.90, y + s * 0.68),
        ],
        p.on_brand,
        Stroke::NONE,
    ));
    paint.add(egui::Shape::convex_polygon(
        vec![
            egui::pos2(x + s * 0.36, y + s * 0.28),
            egui::pos2(x + s * 0.42, y + s * 0.38),
            egui::pos2(x + s * 0.30, y + s * 0.38),
        ],
        p.gold,
        Stroke::NONE,
    ));
    paint.line_segment(
        [
            egui::pos2(x + s * 0.12, y + s * 0.76),
            egui::pos2(x + s * 0.88, y + s * 0.76),
        ],
        Stroke::new(2.0, p.gold),
    );
}

pub fn forge_dot(ui: &mut egui::Ui, p: &Palette, kind: &ForgeKind) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(8.0), Sense::hover());
    ui.painter()
        .circle_filled(rect.center(), 4.0, p.forge_dot(kind));
}

pub fn avatar(ui: &mut egui::Ui, p: &Palette, initials: &str, kind: &ForgeKind) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(28.0), Sense::hover());
    ui.painter().rect_filled(rect, 5.0, p.forge_dot(kind));
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        initials,
        egui::FontId::proportional(11.0),
        p.on_brand,
    );
}

/// A compact pill badge with a soft background.
pub fn badge(ui: &mut egui::Ui, _p: &Palette, text: &str, bg: Color32, fg: Color32) {
    let font = egui::FontId::proportional(10.5);
    let galley = ui.painter().layout_no_wrap(text.to_owned(), font, fg);
    let padding = egui::vec2(7.0, 3.0);
    let size = galley.size() + padding * 2.0;
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let paint = ui.painter();
    paint.rect_filled(rect, 3.0, bg);
    paint.add(egui::Shape::galley(rect.left_top() + padding, galley, fg));
}

pub fn state_badge(ui: &mut egui::Ui, p: &Palette, state: ItemState) {
    let (bg, fg) = match state {
        ItemState::Open => (p.success_soft, p.success),
        ItemState::Closed => (p.danger_soft, p.danger),
        ItemState::Merged => (p.brand_soft, p.brand_strong),
        ItemState::Draft => (p.gold_soft, p.warning),
    };
    badge(ui, p, state.as_str(), bg, fg);
}

pub fn subject_badge(ui: &mut egui::Ui, p: &Palette, kind: SubjectType) {
    let label = match kind {
        SubjectType::Issue => "issue",
        SubjectType::PullRequest => "pull",
        SubjectType::Release => "release",
        SubjectType::Repository => "repo",
        SubjectType::Commit => "commit",
        SubjectType::Other => "note",
    };
    badge(ui, p, label, p.canvas, p.muted);
}

pub fn card<R>(ui: &mut egui::Ui, p: &Palette, add_contents: impl FnOnce(&mut egui::Ui) -> R) -> R {
    card_frame(p).show(ui, add_contents).inner
}

pub fn section_title(ui: &mut egui::Ui, p: &Palette, title: &str, meta: Option<&str>) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(title).heading().color(p.text));
        if let Some(meta) = meta {
            ui.label(RichText::new(meta).small().color(p.muted));
        }
    });
}

pub fn status_line(ui: &mut egui::Ui, p: &Palette, text: &str, is_error: bool) {
    let (bg, fg) = if is_error {
        (p.danger_soft, p.danger)
    } else {
        (p.brand_soft, p.brand_strong)
    };
    egui::Frame::default()
        .fill(bg)
        .corner_radius(5.0)
        .inner_margin(egui::Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.label(RichText::new(text).color(fg));
        });
}

pub fn link_button(ui: &mut egui::Ui, p: &Palette, label: &str, url: &str) {
    if ui
        .button(RichText::new(label).small().color(p.brand_strong))
        .on_hover_text(url)
        .clicked()
        && let Err(err) = open::that(url)
    {
        eprintln!("jigit: failed to open {url}: {err}");
    }
}
