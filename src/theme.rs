//! The Fjord theme: a Codeberg-inspired layout language with an original
//! blue/teal/warm-highlight palette. See DESIGN.md.

use crate::model::ForgeKind;
use egui::{
    Color32, CornerRadius, FontFamily, FontId, Stroke, Style, TextStyle, Visuals,
    style::{Selection, WidgetVisuals},
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ThemeMode {
    Light,
    #[default]
    Dark,
}

impl ThemeMode {
    pub fn toggle(self) -> Self {
        match self {
            Self::Light => Self::Dark,
            Self::Dark => Self::Light,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Light => "Light",
            Self::Dark => "Dark",
        }
    }

    pub fn egui_theme(self) -> egui::Theme {
        match self {
            Self::Light => egui::Theme::Light,
            Self::Dark => egui::Theme::Dark,
        }
    }
}

/// Semantic colors. Every UI color comes from here.
#[derive(Clone, Debug)]
pub struct Palette {
    pub canvas: Color32,
    pub panel: Color32,
    pub sidebar: Color32,
    pub sidebar_hover: Color32,
    pub sidebar_text: Color32,
    pub sidebar_muted: Color32,
    pub brand: Color32,
    pub brand_strong: Color32,
    pub brand_soft: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub border: Color32,
    pub field_bg: Color32,
    pub gold: Color32,
    pub gold_soft: Color32,
    pub success: Color32,
    pub success_soft: Color32,
    pub warning: Color32,
    pub danger: Color32,
    pub danger_soft: Color32,
    pub on_brand: Color32,
}

impl Palette {
    pub fn for_mode(mode: ThemeMode) -> Self {
        match mode {
            ThemeMode::Light => Self {
                canvas: hex(0xF3F7F9),
                panel: hex(0xFFFFFF),
                sidebar: hex(0x0F2C3B),
                sidebar_hover: hex(0x1A4154),
                sidebar_text: hex(0xE6F2F6),
                sidebar_muted: hex(0x8CAAB8),
                brand: hex(0x27859C),
                brand_strong: hex(0x1A6A80),
                brand_soft: hex(0xD8EEF3),
                text: hex(0x152E3B),
                muted: hex(0x5E7986),
                border: hex(0xD2E0E6),
                field_bg: hex(0xFFFFFF),
                gold: hex(0xD99A2E),
                gold_soft: hex(0xFBF0D6),
                success: hex(0x2F8E6C),
                success_soft: hex(0xDDF1E9),
                warning: hex(0xC8763A),
                danger: hex(0xC8524B),
                danger_soft: hex(0xF9E5E4),
                on_brand: hex(0xFFFFFF),
            },
            ThemeMode::Dark => Self {
                canvas: hex(0x0B1820),
                panel: hex(0x112430),
                sidebar: hex(0x07131A),
                sidebar_hover: hex(0x152D3A),
                sidebar_text: hex(0xE5F0F4),
                sidebar_muted: hex(0x7E9BA9),
                brand: hex(0x3DAFC7),
                brand_strong: hex(0x64C8DB),
                brand_soft: hex(0x183B47),
                text: hex(0xE8F1F5),
                muted: hex(0x91A9B5),
                border: hex(0x223D4A),
                field_bg: hex(0x0D1D26),
                gold: hex(0xE8B64F),
                gold_soft: hex(0x3A321D),
                success: hex(0x58C493),
                success_soft: hex(0x1B3D33),
                warning: hex(0xE8A25F),
                danger: hex(0xF08A85),
                danger_soft: hex(0x402526),
                on_brand: hex(0x071319),
            },
        }
    }

    /// A small colored dot identifying the forge of an account or repo.
    pub fn forge_dot(&self, kind: &ForgeKind) -> Color32 {
        if kind == ForgeKind::GITHUB {
            hex(0x3C4A55)
        } else if kind == ForgeKind::CODEBERG {
            self.brand
        } else {
            self.muted
        }
    }
}

pub const fn hex(rgb: u32) -> Color32 {
    Color32::from_rgb(
        ((rgb >> 16) & 0xFF) as u8,
        ((rgb >> 8) & 0xFF) as u8,
        (rgb & 0xFF) as u8,
    )
}

/// Install Fjord visuals for both egui themes and activate `mode`.
pub fn install(ctx: &egui::Context, mode: ThemeMode) {
    for theme in [ThemeMode::Light, ThemeMode::Dark] {
        let p = Palette::for_mode(theme);
        let mut visuals = if theme == ThemeMode::Dark {
            Visuals::dark()
        } else {
            Visuals::light()
        };

        visuals.window_fill = p.canvas;
        visuals.panel_fill = p.canvas;
        visuals.extreme_bg_color = p.field_bg;
        visuals.text_edit_bg_color = Some(p.field_bg);
        visuals.faint_bg_color = p.canvas;
        visuals.code.bg_color = p.brand_soft;
        visuals.hyperlink_color = p.brand;
        visuals.warn_fg_color = p.warning;
        visuals.error_fg_color = p.danger;
        visuals.dark_mode = theme == ThemeMode::Dark;
        visuals.override_text_color = Some(p.text);
        visuals.selection = Selection {
            bg_fill: p.brand_soft,
            stroke: Stroke::new(1.0, p.text),
        };

        let inactive = WidgetVisuals {
            bg_fill: p.panel,
            weak_bg_fill: p.panel,
            bg_stroke: Stroke::new(1.0, p.border),
            corner_radius: CornerRadius::same(5),
            fg_stroke: Stroke::new(1.0, p.text),
            expansion: 0.0,
        };
        let hovered = WidgetVisuals {
            bg_fill: p.brand_soft,
            weak_bg_fill: p.brand_soft,
            bg_stroke: Stroke::new(1.0, p.brand),
            corner_radius: CornerRadius::same(5),
            ..inactive
        };
        let active = WidgetVisuals {
            bg_fill: p.brand,
            weak_bg_fill: p.brand,
            bg_stroke: Stroke::new(1.0, p.brand_strong),
            fg_stroke: Stroke::new(1.0, p.on_brand),
            ..inactive
        };

        visuals.widgets.noninteractive = WidgetVisuals {
            bg_fill: p.panel,
            weak_bg_fill: p.canvas,
            bg_stroke: Stroke::NONE,
            corner_radius: CornerRadius::same(5),
            fg_stroke: Stroke::new(1.0, p.muted),
            expansion: 0.0,
        };
        visuals.widgets.inactive = inactive;
        visuals.widgets.hovered = hovered;
        visuals.widgets.active = active;
        visuals.widgets.open = hovered;

        let style = Style {
            spacing: egui::Spacing {
                item_spacing: egui::vec2(8.0, 6.0),
                window_margin: egui::Margin::same(0),
                button_padding: egui::vec2(10.0, 6.0),
                ..Default::default()
            },
            override_font_id: Some(FontId::new(13.0, FontFamily::Proportional)),
            text_styles: text_styles(),
            visuals,
            ..ctx.style_of(theme.egui_theme()).as_ref().clone()
        };
        ctx.set_style_of(theme.egui_theme(), style);
    }
    ctx.set_theme(mode.egui_theme());
}

fn text_styles() -> BTreeMap<TextStyle, FontId> {
    let prop = || FontFamily::Proportional;
    [
        (TextStyle::Heading, FontId::new(21.0, prop())),
        (TextStyle::Body, FontId::new(13.0, prop())),
        (TextStyle::Button, FontId::new(13.0, prop())),
        (TextStyle::Small, FontId::new(11.5, prop())),
        (
            TextStyle::Monospace,
            FontId::new(12.0, FontFamily::Monospace),
        ),
    ]
    .into_iter()
    .collect()
}

/// A rounded, flat card frame matching the Fjord geometry.
pub fn card_frame(p: &Palette) -> egui::Frame {
    egui::Frame::default()
        .fill(p.panel)
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(egui::Margin::symmetric(16, 14))
}

/// Accent button with guaranteed contrast in both modes.
pub fn primary_button(p: &Palette, text: impl Into<egui::WidgetText>) -> egui::Button<'_> {
    let text = text.into().color(p.on_brand);
    egui::Button::new(text)
        .fill(p.brand)
        .stroke(Stroke::new(1.0, p.brand_strong))
        .corner_radius(5.0)
}

pub fn subtle_button(p: &Palette, text: impl Into<egui::WidgetText>) -> egui::Button<'_> {
    egui::Button::new(text)
        .fill(p.panel)
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(5.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn palettes_are_distinct_and_forges_have_distinct_dots() {
        let light = Palette::for_mode(ThemeMode::Light);
        let dark = Palette::for_mode(ThemeMode::Dark);
        assert_ne!(light.canvas, dark.canvas);
        assert_ne!(
            light.forge_dot(&ForgeKind::GITHUB.into()),
            light.forge_dot(&ForgeKind::CODEBERG.into())
        );
        assert_ne!(light.brand, hex(0x2185D0)); // not Codeberg's exact blue
    }
}
