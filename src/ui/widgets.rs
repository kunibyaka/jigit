//! Small, reusable Fjord-styled building blocks.

use crate::model::{ForgeKind, ItemState, SubjectType};
use crate::theme::{Palette, card_frame};
use crate::tr_fmt;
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
    let padding = egui::vec2(8.0, 3.0);
    let size = galley.size() + padding * 2.0;
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let paint = ui.painter();
    paint.rect_filled(rect, 6.0, bg);
    paint.add(egui::Shape::galley(rect.left_top() + padding, galley, fg));
}

/// A text label that clearly reads as a link on hover: the text shifts to
/// the accent color, gains an underline, and gets a soft pill background.
pub fn clickable_name(ui: &mut egui::Ui, p: &Palette, text: &str, strong: bool) -> egui::Response {
    clickable_name_impl(ui, p, text, p.text, strong, None)
}

/// Like [`clickable_name`], with a custom resting text color (for example a
/// selected issue title).
pub fn clickable_name_colored(
    ui: &mut egui::Ui,
    p: &Palette,
    text: &str,
    base_color: Color32,
    strong: bool,
) -> egui::Response {
    clickable_name_impl(ui, p, text, base_color, strong, None)
}

/// A fixed-width clickable name used in tables; long text is ellipsized.
pub fn clickable_name_sized(
    ui: &mut egui::Ui,
    p: &Palette,
    text: &str,
    base_color: Color32,
    strong: bool,
    width: f32,
) -> egui::Response {
    clickable_name_impl(ui, p, text, base_color, strong, Some(width))
}

fn clickable_name_impl(
    ui: &mut egui::Ui,
    p: &Palette,
    text: &str,
    base_color: Color32,
    strong: bool,
    fixed_width: Option<f32>,
) -> egui::Response {
    let font = egui::FontId::proportional(if strong { 13.5 } else { 13.0 });
    let full = ui
        .painter()
        .layout_no_wrap(text.to_owned(), font.clone(), base_color);
    let available = fixed_width.unwrap_or_else(|| full.size().x + 6.0);
    let shown = if full.size().x + 6.0 > available {
        fit_with_ellipsis(ui, &font, text, base_color, (available - 6.0).max(8.0))
    } else {
        text.to_owned()
    };
    let measured = ui
        .painter()
        .layout_no_wrap(shown.clone(), font.clone(), base_color);
    let desired = egui::vec2(available, measured.size().y + 5.0);
    let (rect, response) = ui.allocate_exact_size(desired, Sense::click());
    let hovered = response.hovered();
    let color = if hovered { p.brand_strong } else { base_color };
    let galley = ui.painter().layout_no_wrap(shown, font, color);
    let galley_size = galley.size();
    let text_pos = rect.left_top() + egui::vec2(3.0, 1.5);
    let painter = ui.painter();
    if hovered {
        painter.rect_filled(rect, 6.0, p.brand_soft);
    }
    painter.add(egui::Shape::galley(text_pos, galley, color));
    if hovered {
        painter.line_segment(
            [
                egui::pos2(text_pos.x, text_pos.y + galley_size.y + 1.0),
                egui::pos2(text_pos.x + galley_size.x, text_pos.y + galley_size.y + 1.0),
            ],
            Stroke::new(1.0, p.brand_strong),
        );
    }
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, text));
    response
}

fn fit_with_ellipsis(
    ui: &egui::Ui,
    font: &egui::FontId,
    text: &str,
    color: Color32,
    max_width: f32,
) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut low = 0usize;
    let mut high = chars.len();
    while low < high {
        let mid = low + (high - low).div_ceil(2);
        let mut candidate: String = chars[..mid].iter().collect();
        candidate.push('…');
        let width = ui
            .painter()
            .layout_no_wrap(candidate, font.clone(), color)
            .size()
            .x;
        if width <= max_width {
            low = mid;
        } else {
            high = mid - 1;
        }
    }
    let mut result: String = chars[..low].iter().collect();
    result.push('…');
    result
}

pub fn state_badge(ui: &mut egui::Ui, p: &Palette, state: ItemState) {
    let (bg, fg) = match state {
        ItemState::Open => (p.success_soft, p.success),
        ItemState::Closed => (p.danger_soft, p.danger),
        ItemState::Merged => (p.brand_soft, p.brand_strong),
        ItemState::Draft => (p.gold_soft, p.warning),
    };
    badge(ui, p, crate::i18n::tr(state.as_str()), bg, fg);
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
    badge(ui, p, crate::i18n::tr(label), p.canvas, p.muted);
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

/// Full-width clickable row button used for release assets and source archives.
pub fn full_row_button(
    ui: &mut egui::Ui,
    p: &Palette,
    title: &str,
    meta: &str,
    action: &str,
) -> egui::Response {
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, 38.0), Sense::click());
    let hovered = response.hovered();
    let bg = if hovered { p.brand_soft } else { p.field_bg };
    let stroke = if hovered {
        Stroke::new(1.0, p.brand)
    } else {
        Stroke::new(1.0, p.border)
    };
    let title_color = if hovered { p.brand_strong } else { p.text };
    let painter = ui.painter();
    painter.rect(
        rect,
        egui::CornerRadius::same(8),
        bg,
        stroke,
        egui::StrokeKind::Inside,
    );
    painter.text(
        egui::pos2(rect.left() + 12.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        title,
        egui::FontId::proportional(13.0),
        title_color,
    );
    let right = if meta.is_empty() {
        action.to_owned()
    } else {
        tr_fmt!("{}   {}", meta, action)
    };
    painter.text(
        egui::pos2(rect.right() - 12.0, rect.center().y),
        egui::Align2::RIGHT_CENTER,
        right,
        egui::FontId::proportional(11.5),
        p.muted,
    );
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, title));
    response
}
