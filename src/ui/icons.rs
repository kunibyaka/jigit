//! Small internal line-icon set painted with egui primitives.
//!
//! Icons avoid dependence on emoji or external icon fonts: they are simple
//! vector strokes using palette colors, with tooltips and accessibility labels
//! provided by the button helpers.

use crate::theme::Palette;
use egui::{
    Color32, CornerRadius, Pos2, Rect, Response, RichText, Sense, Stroke, StrokeKind, Ui, Vec2,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Dashboard,
    Repository,
    Issues,
    PullRequest,
    Bell,
    History,
    Download,
    Settings,
    User,
    Plus,
    Refresh,
    Search,
    Star,
    Eye,
    Fork,
    Pin,
    Link,
    External,
    Edit,
    Trash,
    Close,
    More,
    Check,
    Filter,
    Lock,
    Comment,
    Smile,
    Play,
    Stop,
    Folder,
    Branch,
    Commit,
    Sync,
    ChevronDown,
    ChevronLeft,
    ChevronRight,
    Keyboard,
    Menu,
    Info,
    ArrowLeft,
    ArrowDown,
    ArrowUp,
    Upload,
    Tag,
}

/// Paint `icon` inside `rect` using `color`.
pub fn paint(painter: &egui::Painter, rect: Rect, icon: Icon, color: Color32) {
    let s = rect.width().min(rect.height());
    let center = rect.center();
    let pt =
        |x: f32, y: f32| -> Pos2 { egui::pos2(center.x + (x - 0.5) * s, center.y + (y - 0.5) * s) };
    let stroke = Stroke::new((s * 0.085).clamp(1.1, 2.0), color);
    let line = |a: (f32, f32), b: (f32, f32)| {
        painter.line_segment([pt(a.0, a.1), pt(b.0, b.1)], stroke);
    };
    let rect_stroke = |x0: f32, y0: f32, x1: f32, y1: f32, r: f32| {
        painter.rect_stroke(
            Rect::from_min_max(pt(x0, y0), pt(x1, y1)),
            CornerRadius::same((r * s).round() as u8),
            stroke,
            StrokeKind::Inside,
        );
    };
    let circle = |cx: f32, cy: f32, r: f32| {
        painter.circle_stroke(pt(cx, cy), r * s, stroke);
    };
    let dot = |cx: f32, cy: f32, r: f32| {
        painter.circle_filled(pt(cx, cy), r * s, color);
    };
    let polyline = |points: &[(f32, f32)]| {
        let pts: Vec<Pos2> = points.iter().map(|(x, y)| pt(*x, *y)).collect();
        painter.add(egui::Shape::line(pts, stroke));
    };
    let arc = |cx: f32, cy: f32, r: f32, start: f32, end: f32| {
        let steps = 24;
        let pts: Vec<Pos2> = (0..=steps)
            .map(|i| {
                let t = i as f32 / steps as f32;
                let angle = start + (end - start) * t;
                egui::pos2(
                    center.x + (cx + r * angle.cos() - 0.5) * s,
                    center.y + (cy + r * angle.sin() - 0.5) * s,
                )
            })
            .collect();
        painter.add(egui::Shape::line(pts, stroke));
    };
    match icon {
        Icon::Dashboard => {
            rect_stroke(0.16, 0.16, 0.44, 0.44, 0.06);
            rect_stroke(0.56, 0.16, 0.84, 0.44, 0.06);
            rect_stroke(0.16, 0.56, 0.44, 0.84, 0.06);
            rect_stroke(0.56, 0.56, 0.84, 0.84, 0.06);
        }
        Icon::Repository => {
            rect_stroke(0.2, 0.14, 0.82, 0.86, 0.07);
            line((0.36, 0.14), (0.36, 0.86));
            line((0.46, 0.38), (0.7, 0.38));
            line((0.46, 0.54), (0.64, 0.54));
        }
        Icon::Issues => {
            circle(0.5, 0.5, 0.31);
            dot(0.5, 0.5, 0.07);
        }
        Icon::PullRequest => {
            circle(0.3, 0.24, 0.09);
            circle(0.3, 0.76, 0.09);
            line((0.3, 0.33), (0.3, 0.67));
            circle(0.7, 0.76, 0.09);
            line((0.7, 0.67), (0.7, 0.46));
            polyline(&[(0.61, 0.46), (0.7, 0.36), (0.79, 0.46)]);
        }
        Icon::Bell => {
            polyline(&[
                (0.22, 0.68),
                (0.3, 0.58),
                (0.3, 0.42),
                (0.36, 0.3),
                (0.5, 0.24),
                (0.64, 0.3),
                (0.7, 0.42),
                (0.7, 0.58),
                (0.78, 0.68),
                (0.22, 0.68),
            ]);
            line((0.44, 0.78), (0.56, 0.78));
            line((0.5, 0.18), (0.5, 0.24));
        }
        Icon::History => {
            circle(0.5, 0.5, 0.32);
            line((0.5, 0.32), (0.5, 0.52));
            line((0.5, 0.52), (0.64, 0.61));
        }
        Icon::Download => {
            line((0.5, 0.2), (0.5, 0.68));
            polyline(&[(0.34, 0.52), (0.5, 0.68), (0.66, 0.52)]);
            line((0.24, 0.8), (0.76, 0.8));
        }
        Icon::Upload => {
            line((0.5, 0.68), (0.5, 0.2));
            polyline(&[(0.34, 0.36), (0.5, 0.2), (0.66, 0.36)]);
            line((0.24, 0.8), (0.76, 0.8));
        }
        Icon::Settings => {
            circle(0.5, 0.5, 0.1);
            for i in 0..8 {
                let angle = i as f32 * std::f32::consts::TAU / 8.0;
                let (sin, cos) = angle.sin_cos();
                line(
                    (0.5 + cos * 0.24, 0.5 + sin * 0.24),
                    (0.5 + cos * 0.35, 0.5 + sin * 0.35),
                );
            }
            circle(0.5, 0.5, 0.23);
        }
        Icon::User => {
            circle(0.5, 0.34, 0.14);
            arc(0.5, 0.84, 0.28, std::f32::consts::PI, std::f32::consts::TAU);
        }
        Icon::Plus => {
            line((0.5, 0.2), (0.5, 0.8));
            line((0.2, 0.5), (0.8, 0.5));
        }
        Icon::Refresh | Icon::Sync => {
            arc(0.5, 0.5, 0.3, -0.9, 4.3);
            polyline(&[(0.7, 0.18), (0.76, 0.4), (0.54, 0.34)]);
        }
        Icon::Search => {
            circle(0.43, 0.42, 0.22);
            line((0.59, 0.58), (0.82, 0.82));
        }
        Icon::Tag => {
            polyline(&[
                (0.16, 0.48),
                (0.48, 0.16),
                (0.84, 0.16),
                (0.84, 0.52),
                (0.52, 0.84),
                (0.16, 0.48),
            ]);
            dot(0.66, 0.34, 0.055);
        }
        Icon::Star => {
            let mut points = Vec::new();
            for i in 0..10 {
                let angle = -std::f32::consts::FRAC_PI_2 + i as f32 * std::f32::consts::PI / 5.0;
                let r = if i % 2 == 0 { 0.36 } else { 0.16 };
                points.push((0.5 + angle.cos() * r, 0.52 + angle.sin() * r));
            }
            points.push(points[0]);
            polyline(&points);
        }
        Icon::Eye => {
            polyline(&[
                (0.16, 0.5),
                (0.32, 0.32),
                (0.5, 0.26),
                (0.68, 0.32),
                (0.84, 0.5),
                (0.68, 0.68),
                (0.5, 0.74),
                (0.32, 0.68),
                (0.16, 0.5),
            ]);
            circle(0.5, 0.5, 0.12);
        }
        Icon::Fork => {
            circle(0.32, 0.24, 0.09);
            circle(0.68, 0.24, 0.09);
            circle(0.5, 0.78, 0.09);
            line((0.32, 0.33), (0.32, 0.44));
            line((0.68, 0.33), (0.68, 0.44));
            polyline(&[(0.32, 0.44), (0.5, 0.55), (0.68, 0.44)]);
            line((0.5, 0.55), (0.5, 0.69));
        }
        Icon::Pin => {
            circle(0.5, 0.42, 0.16);
            line((0.5, 0.58), (0.5, 0.86));
            line((0.38, 0.84), (0.62, 0.84));
        }
        Icon::Link => {
            polyline(&[
                (0.42, 0.3),
                (0.32, 0.3),
                (0.22, 0.4),
                (0.22, 0.6),
                (0.32, 0.7),
                (0.42, 0.7),
            ]);
            polyline(&[
                (0.58, 0.3),
                (0.68, 0.3),
                (0.78, 0.4),
                (0.78, 0.6),
                (0.68, 0.7),
                (0.58, 0.7),
            ]);
            line((0.4, 0.5), (0.6, 0.5));
        }
        Icon::External => {
            polyline(&[
                (0.44, 0.28),
                (0.24, 0.28),
                (0.24, 0.76),
                (0.72, 0.76),
                (0.72, 0.56),
            ]);
            line((0.46, 0.54), (0.78, 0.22));
            polyline(&[(0.6, 0.22), (0.78, 0.22), (0.78, 0.4)]);
        }
        Icon::Edit => {
            polyline(&[
                (0.22, 0.78),
                (0.3, 0.58),
                (0.68, 0.2),
                (0.8, 0.32),
                (0.42, 0.7),
                (0.22, 0.78),
            ]);
            line((0.6, 0.28), (0.72, 0.4));
        }
        Icon::Trash => {
            line((0.22, 0.3), (0.78, 0.3));
            line((0.4, 0.2), (0.6, 0.2));
            line((0.3, 0.3), (0.32, 0.82));
            line((0.7, 0.3), (0.68, 0.82));
            line((0.32, 0.82), (0.68, 0.82));
            line((0.44, 0.42), (0.44, 0.7));
            line((0.56, 0.42), (0.56, 0.7));
        }
        Icon::Close => {
            line((0.24, 0.24), (0.76, 0.76));
            line((0.76, 0.24), (0.24, 0.76));
        }
        Icon::More => {
            dot(0.26, 0.5, 0.06);
            dot(0.5, 0.5, 0.06);
            dot(0.74, 0.5, 0.06);
        }
        Icon::Check => {
            polyline(&[(0.2, 0.52), (0.42, 0.74), (0.82, 0.28)]);
        }
        Icon::Filter => {
            polyline(&[
                (0.18, 0.26),
                (0.82, 0.26),
                (0.58, 0.52),
                (0.58, 0.78),
                (0.42, 0.7),
                (0.42, 0.52),
                (0.18, 0.26),
            ]);
        }
        Icon::Lock => {
            rect_stroke(0.24, 0.46, 0.76, 0.84, 0.06);
            arc(0.5, 0.44, 0.18, std::f32::consts::PI, std::f32::consts::TAU);
            dot(0.5, 0.63, 0.05);
        }
        Icon::Comment => {
            rect_stroke(0.16, 0.22, 0.84, 0.7, 0.08);
            polyline(&[(0.34, 0.7), (0.34, 0.86), (0.5, 0.7)]);
            line((0.3, 0.42), (0.7, 0.42));
            line((0.3, 0.54), (0.58, 0.54));
        }
        Icon::Smile => {
            circle(0.5, 0.5, 0.32);
            dot(0.4, 0.42, 0.035);
            dot(0.6, 0.42, 0.035);
            arc(0.5, 0.5, 0.17, 0.25, std::f32::consts::PI - 0.25);
        }
        Icon::Play => {
            polyline(&[(0.34, 0.22), (0.76, 0.5), (0.34, 0.78), (0.34, 0.22)]);
        }
        Icon::Stop => {
            rect_stroke(0.28, 0.28, 0.72, 0.72, 0.04);
        }
        Icon::Folder => {
            polyline(&[
                (0.16, 0.32),
                (0.42, 0.32),
                (0.5, 0.4),
                (0.84, 0.4),
                (0.84, 0.78),
                (0.16, 0.78),
                (0.16, 0.32),
            ]);
        }
        Icon::Branch => {
            circle(0.3, 0.24, 0.09);
            circle(0.3, 0.78, 0.09);
            line((0.3, 0.33), (0.3, 0.69));
            circle(0.7, 0.24, 0.09);
            line((0.7, 0.33), (0.7, 0.5));
            polyline(&[(0.7, 0.5), (0.52, 0.62), (0.3, 0.62)]);
        }
        Icon::Commit => {
            circle(0.5, 0.5, 0.14);
            line((0.18, 0.5), (0.36, 0.5));
            line((0.64, 0.5), (0.82, 0.5));
        }
        Icon::ChevronDown => {
            polyline(&[(0.28, 0.4), (0.5, 0.62), (0.72, 0.4)]);
        }
        Icon::ChevronLeft => {
            polyline(&[(0.62, 0.28), (0.4, 0.5), (0.62, 0.72)]);
        }
        Icon::ChevronRight => {
            polyline(&[(0.38, 0.28), (0.6, 0.5), (0.38, 0.72)]);
        }
        Icon::ArrowDown => {
            line((0.5, 0.22), (0.5, 0.76));
            polyline(&[(0.32, 0.58), (0.5, 0.76), (0.68, 0.58)]);
        }
        Icon::ArrowUp => {
            line((0.5, 0.78), (0.5, 0.24));
            polyline(&[(0.32, 0.42), (0.5, 0.24), (0.68, 0.42)]);
        }
        Icon::ArrowLeft => {
            line((0.78, 0.5), (0.24, 0.5));
            polyline(&[(0.42, 0.32), (0.24, 0.5), (0.42, 0.68)]);
        }
        Icon::Keyboard => {
            rect_stroke(0.14, 0.3, 0.86, 0.7, 0.06);
            for x in [0.26, 0.38, 0.5, 0.62, 0.74] {
                dot(x, 0.43, 0.025);
            }
            line((0.32, 0.57), (0.68, 0.57));
        }
        Icon::Menu => {
            line((0.22, 0.3), (0.78, 0.3));
            line((0.22, 0.5), (0.78, 0.5));
            line((0.22, 0.7), (0.78, 0.7));
        }
        Icon::Info => {
            circle(0.5, 0.5, 0.32);
            dot(0.5, 0.36, 0.04);
            line((0.5, 0.48), (0.5, 0.68));
        }
    }
}

fn button_ex(
    ui: &mut Ui,
    p: &Palette,
    icon: Icon,
    tooltip: &str,
    active: bool,
    color: Option<Color32>,
) -> Response {
    let size = 32.0;
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());
    let hovered = response.hovered();
    if hovered || active {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(8), p.brand_soft);
    }
    let icon_rect = Rect::from_center_size(rect.center(), Vec2::splat(20.0));
    let icon_color = if active || hovered {
        p.brand_strong
    } else {
        color.unwrap_or(p.muted)
    };
    paint(ui.painter(), icon_rect, icon, icon_color);
    let response = response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(tooltip);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tooltip));
    response
}

/// Compact icon-only button with hover background and tooltip.
pub fn icon_button(ui: &mut Ui, p: &Palette, icon: Icon, tooltip: &str) -> Response {
    button_ex(ui, p, icon, tooltip, false, None)
}

pub fn icon_button_colored(
    ui: &mut Ui,
    p: &Palette,
    icon: Icon,
    tooltip: &str,
    color: Color32,
) -> Response {
    button_ex(ui, p, icon, tooltip, false, Some(color))
}

pub fn icon_toggle(ui: &mut Ui, p: &Palette, icon: Icon, active: bool, tooltip: &str) -> Response {
    button_ex(ui, p, icon, tooltip, active, None)
}

/// Icon button that opens a popup menu anchored to it.
pub fn menu_button<R>(
    ui: &mut Ui,
    p: &Palette,
    icon: Icon,
    tooltip: &str,
    content: impl FnOnce(&mut Ui) -> R,
) -> Response {
    let response = icon_button(ui, p, icon, tooltip);
    egui::Popup::menu(&response).show(|ui| {
        ui.set_min_width(190.0);
        ui.set_max_width(240.0);
        let _ = content(ui);
    });
    response
}

/// Icon + label button used in compact toolbars.
pub fn labeled_button(
    ui: &mut Ui,
    p: &Palette,
    icon: Icon,
    label: &str,
    tooltip: &str,
) -> Response {
    let font = egui::FontId::proportional(12.5);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font.clone(), p.text);
    let width = 36.0 + galley.size().x + 12.0;
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 32.0), Sense::click());
    let hovered = response.hovered();
    let (bg, fg) = if hovered {
        (p.brand_soft, p.brand_strong)
    } else {
        (p.field_bg, p.text)
    };
    ui.painter().rect(
        rect,
        CornerRadius::same(7),
        bg,
        Stroke::new(1.0, if hovered { p.brand } else { p.border }),
        StrokeKind::Inside,
    );
    let icon_rect = Rect::from_center_size(
        egui::pos2(rect.left() + 16.0, rect.center().y),
        Vec2::splat(15.0),
    );
    paint(
        ui.painter(),
        icon_rect,
        icon,
        if hovered { fg } else { p.muted },
    );
    ui.painter().text(
        egui::pos2(rect.left() + 29.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        font,
        fg,
    );
    let response = response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(tooltip);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    response
}

/// Tab-style button with icon and label, highlighted when selected.
pub fn tab_button(ui: &mut Ui, p: &Palette, icon: Icon, label: &str, selected: bool) -> Response {
    let font = egui::FontId::proportional(13.0);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font.clone(), p.text);
    let width = 38.0 + galley.size().x + 14.0;
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 32.0), Sense::click());
    let hovered = response.hovered();
    let fill = if selected {
        p.brand
    } else if hovered {
        p.brand_soft
    } else {
        p.panel
    };
    let fg = if selected {
        p.on_brand
    } else if hovered {
        p.brand_strong
    } else {
        p.text
    };
    ui.painter().rect(
        rect,
        CornerRadius::same(8),
        fill,
        Stroke::new(1.0, if selected { p.brand } else { p.border }),
        StrokeKind::Inside,
    );
    let icon_rect = Rect::from_center_size(
        egui::pos2(rect.left() + 20.0, rect.center().y),
        Vec2::splat(18.0),
    );
    paint(ui.painter(), icon_rect, icon, fg);
    ui.painter().text(
        egui::pos2(rect.left() + 36.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        font,
        fg,
    );
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    response
}

/// Menu row with an icon and label. Returns true when clicked.
pub fn menu_item(ui: &mut Ui, p: &Palette, icon: Icon, label: &str) -> bool {
    let width = ui.available_width().clamp(170.0, 220.0);
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 32.0), Sense::click());
    let hovered = response.hovered();
    if hovered {
        ui.painter().rect_filled(
            rect.shrink2(Vec2::new(2.0, 1.0)),
            CornerRadius::same(6),
            p.brand_soft,
        );
    }
    let icon_rect = Rect::from_center_size(
        egui::pos2(rect.left() + 20.0, rect.center().y),
        Vec2::splat(18.0),
    );
    paint(
        ui.painter(),
        icon_rect,
        icon,
        if hovered { p.brand_strong } else { p.muted },
    );
    ui.painter().text(
        egui::pos2(rect.left() + 38.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        egui::FontId::proportional(13.0),
        if hovered { p.brand_strong } else { p.text },
    );
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    response.clicked()
}

/// Menu row with a custom right-side shortcut hint.
pub fn menu_item_with_hint(ui: &mut Ui, p: &Palette, icon: Icon, label: &str, hint: &str) -> bool {
    let width = ui.available_width().clamp(170.0, 240.0);
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 32.0), Sense::click());
    let hovered = response.hovered();
    if hovered {
        ui.painter().rect_filled(
            rect.shrink2(Vec2::new(2.0, 1.0)),
            CornerRadius::same(6),
            p.brand_soft,
        );
    }
    let icon_rect = Rect::from_center_size(
        egui::pos2(rect.left() + 20.0, rect.center().y),
        Vec2::splat(18.0),
    );
    paint(
        ui.painter(),
        icon_rect,
        icon,
        if hovered { p.brand_strong } else { p.muted },
    );
    ui.painter().text(
        egui::pos2(rect.left() + 38.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        egui::FontId::proportional(13.0),
        if hovered { p.brand_strong } else { p.text },
    );
    ui.painter().text(
        egui::pos2(rect.right() - 8.0, rect.center().y),
        egui::Align2::RIGHT_CENTER,
        hint,
        egui::FontId::monospace(10.5),
        p.muted,
    );
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    response.clicked()
}

/// Render a small inline icon followed by text; returns a response for hover.
pub fn inline(ui: &mut Ui, _p: &Palette, icon: Icon, text: &str, color: Color32) -> Response {
    let font = egui::FontId::proportional(12.5);
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_owned(), font.clone(), color);
    let desired = Vec2::new(23.0 + galley.size().x, galley.size().y.max(20.0));
    let (rect, response) = ui.allocate_exact_size(desired, Sense::hover());
    let icon_rect = Rect::from_center_size(
        egui::pos2(rect.left() + 9.0, rect.center().y),
        Vec2::splat(17.0),
    );
    paint(ui.painter(), icon_rect, icon, color);
    ui.painter().text(
        egui::pos2(rect.left() + 23.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        text,
        font,
        color,
    );
    response
}

/// Helper for building menu section headers.
pub fn menu_heading(ui: &mut Ui, p: &Palette, text: &str) {
    ui.label(RichText::new(text).small().strong().color(p.muted));
}
