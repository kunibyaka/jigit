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
    Midnight,
    Nord,
    Orchid,
}

impl ThemeMode {
    pub const ALL: [Self; 5] = [
        Self::Dark,
        Self::Light,
        Self::Midnight,
        Self::Nord,
        Self::Orchid,
    ];

    pub fn toggle(self) -> Self {
        match self {
            Self::Light => Self::Dark,
            Self::Dark => Self::Midnight,
            Self::Midnight => Self::Nord,
            Self::Nord => Self::Orchid,
            Self::Orchid => Self::Light,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Light => "Fjord Light",
            Self::Dark => "Fjord Dark",
            Self::Midnight => "Midnight",
            Self::Nord => "Nord",
            Self::Orchid => "Orchid",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::Light => "Bright neutral surfaces with a calm teal accent.",
            Self::Dark => "Default slate workspace with soft cyan highlights.",
            Self::Midnight => "Near-black OLED-friendly surfaces with violet accents.",
            Self::Nord => "Cool arctic blue-grays inspired by the Nord palette.",
            Self::Orchid => "Cinny-inspired plum dark theme with lavender accents.",
        }
    }

    pub fn is_dark(self) -> bool {
        !matches!(self, Self::Light)
    }

    pub fn egui_theme(self) -> egui::Theme {
        if self.is_dark() {
            egui::Theme::Dark
        } else {
            egui::Theme::Light
        }
    }
}

/// Optional accent override applied on top of a theme palette.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Accent {
    #[default]
    Default,
    Teal,
    Blue,
    Violet,
    Rose,
    Amber,
    Green,
}

impl Accent {
    pub const ALL: [Self; 7] = [
        Self::Default,
        Self::Teal,
        Self::Blue,
        Self::Violet,
        Self::Rose,
        Self::Amber,
        Self::Green,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Default => "Theme default",
            Self::Teal => "Teal",
            Self::Blue => "Blue",
            Self::Violet => "Violet",
            Self::Rose => "Rose",
            Self::Amber => "Amber",
            Self::Green => "Green",
        }
    }

    fn triplet(self, dark: bool) -> (u32, u32, u32) {
        match (self, dark) {
            (Self::Teal, false) => (0x148A7A, 0x0F6E61, 0xDDF3EE),
            (Self::Teal, true) => (0x4CC9B0, 0x7DDEC9, 0x1B3D37),
            (Self::Blue, false) => (0x2563EB, 0x1D4ED8, 0xDCE7FD),
            (Self::Blue, true) => (0x6EA1FF, 0x9BBFFF, 0x1D2C4D),
            (Self::Violet, false) => (0x6D47D9, 0x5634B8, 0xE9E1FB),
            (Self::Violet, true) => (0xB18CFF, 0xCCB1FF, 0x32244F),
            (Self::Rose, false) => (0xC23A66, 0x9F2C51, 0xFADFE8),
            (Self::Rose, true) => (0xF28BA8, 0xF7B0C4, 0x4A2431),
            (Self::Amber, false) => (0xB56A12, 0x95540D, 0xFAE8CF),
            (Self::Amber, true) => (0xF2B25C, 0xF7CA8A, 0x46341A),
            (Self::Green, false) => (0x23855C, 0x1B6B49, 0xDDF2E7),
            (Self::Green, true) => (0x62CC99, 0x8ADDB3, 0x1C3D2E),
            _ => (0, 0, 0),
        }
    }

    pub fn swatch(self, mode: ThemeMode) -> Color32 {
        if self == Self::Default {
            Palette::for_mode(mode).brand
        } else {
            hex(self.triplet(mode.is_dark()).0)
        }
    }
}

/// Vertical density of controls and lists.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Density {
    Compact,
    #[default]
    Comfortable,
    Spacious,
}

impl Density {
    pub const ALL: [Self; 3] = [Self::Compact, Self::Comfortable, Self::Spacious];

    pub fn label(self) -> &'static str {
        match self {
            Self::Compact => "Compact",
            Self::Comfortable => "Comfortable",
            Self::Spacious => "Spacious",
        }
    }

    fn metrics(self) -> (f32, f32, f32, f32) {
        match self {
            Self::Compact => (6.0, 5.0, 8.0, 4.0),
            Self::Comfortable => (8.0, 7.0, 11.0, 7.0),
            Self::Spacious => (10.0, 9.0, 14.0, 9.0),
        }
    }
}

fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let lerp = |x: u8, y: u8| {
        (f32::from(x) + (f32::from(y) - f32::from(x)) * t)
            .round()
            .clamp(0.0, 255.0) as u8
    };
    Color32::from_rgb(lerp(a.r(), b.r()), lerp(a.g(), b.g()), lerp(a.b(), b.b()))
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
                canvas: hex(0xF3F5F8),
                panel: hex(0xFFFFFF),
                sidebar: hex(0xF7F8FA),
                sidebar_hover: hex(0xE9EEF3),
                sidebar_text: hex(0x16242D),
                sidebar_muted: hex(0x697B87),
                brand: hex(0x1F8AA6),
                brand_strong: hex(0x136C84),
                brand_soft: hex(0xDFF0F5),
                text: hex(0x17252E),
                muted: hex(0x647682),
                border: hex(0xE2E8ED),
                field_bg: hex(0xF2F5F7),
                gold: hex(0xC8871F),
                gold_soft: hex(0xFAEFD8),
                success: hex(0x278063),
                success_soft: hex(0xDFF2EA),
                warning: hex(0xB96A2E),
                danger: hex(0xC24B4C),
                danger_soft: hex(0xF9E4E5),
                on_brand: hex(0xFFFFFF),
            },
            ThemeMode::Dark => Self {
                canvas: hex(0x11161C),
                panel: hex(0x1A2028),
                sidebar: hex(0x151B22),
                sidebar_hover: hex(0x232D38),
                sidebar_text: hex(0xE8EEF3),
                sidebar_muted: hex(0x8898A5),
                brand: hex(0x4CA8C4),
                brand_strong: hex(0x76C6DF),
                brand_soft: hex(0x1D3541),
                text: hex(0xE9F0F5),
                muted: hex(0x95A5B1),
                border: hex(0x293540),
                field_bg: hex(0x131920),
                gold: hex(0xE9B64D),
                gold_soft: hex(0x3A311E),
                success: hex(0x5DC596),
                success_soft: hex(0x1B3A30),
                warning: hex(0xE8A05E),
                danger: hex(0xF08A88),
                danger_soft: hex(0x402428),
                on_brand: hex(0x07161C),
            },
            ThemeMode::Midnight => Self {
                canvas: hex(0x07070B),
                panel: hex(0x111118),
                sidebar: hex(0x0A0A10),
                sidebar_hover: hex(0x1D1D2A),
                sidebar_text: hex(0xF0EFF7),
                sidebar_muted: hex(0x8A88A2),
                brand: hex(0x8B7CF6),
                brand_strong: hex(0xB0A4FF),
                brand_soft: hex(0x27214B),
                text: hex(0xF2F0FA),
                muted: hex(0x9795B0),
                border: hex(0x252538),
                field_bg: hex(0x14141E),
                gold: hex(0xF0C15B),
                gold_soft: hex(0x3B311C),
                success: hex(0x62D2A2),
                success_soft: hex(0x153A2D),
                warning: hex(0xF0A25F),
                danger: hex(0xF68088),
                danger_soft: hex(0x402027),
                on_brand: hex(0x0B0817),
            },
            ThemeMode::Nord => Self {
                canvas: hex(0x242933),
                panel: hex(0x2E3440),
                sidebar: hex(0x292F3A),
                sidebar_hover: hex(0x3B4252),
                sidebar_text: hex(0xECEFF4),
                sidebar_muted: hex(0x9BA7BA),
                brand: hex(0x88C0D0),
                brand_strong: hex(0xA3D4E1),
                brand_soft: hex(0x364553),
                text: hex(0xECEFF4),
                muted: hex(0xA9B4C5),
                border: hex(0x3B4252),
                field_bg: hex(0x272C36),
                gold: hex(0xEBCB8B),
                gold_soft: hex(0x4A4231),
                success: hex(0xA3BE8C),
                success_soft: hex(0x34402F),
                warning: hex(0xD99A78),
                danger: hex(0xE07A83),
                danger_soft: hex(0x472D33),
                on_brand: hex(0x1C2530),
            },
            ThemeMode::Orchid => Self {
                canvas: hex(0x14111B),
                panel: hex(0x1E1928),
                sidebar: hex(0x181420),
                sidebar_hover: hex(0x2B2439),
                sidebar_text: hex(0xF1ECFA),
                sidebar_muted: hex(0xA79EB9),
                brand: hex(0xB17CFF),
                brand_strong: hex(0xD0AEFF),
                brand_soft: hex(0x35274F),
                text: hex(0xF3EFFB),
                muted: hex(0xA79EB9),
                border: hex(0x342B44),
                field_bg: hex(0x231E2E),
                gold: hex(0xF3C56E),
                gold_soft: hex(0x443522),
                success: hex(0x7CD6A9),
                success_soft: hex(0x1D3A30),
                warning: hex(0xF2A86C),
                danger: hex(0xF38B9D),
                danger_soft: hex(0x442431),
                on_brand: hex(0x180F26),
            },
        }
    }

    /// Override the accent trio while keeping surfaces and status colors.
    pub fn apply_accent(&mut self, mode: ThemeMode, accent: Accent) {
        if accent == Accent::Default {
            return;
        }
        let (brand, strong, soft) = accent.triplet(mode.is_dark());
        self.brand = hex(brand);
        self.brand_strong = hex(strong);
        self.brand_soft = hex(soft);
        self.on_brand = if mode.is_dark() {
            hex(0x07161C)
        } else {
            hex(0xFFFFFF)
        };
    }

    /// Paint the sidebar with a custom background and keep legible contrast.
    pub fn apply_sidebar_rgb(&mut self, rgb: [u8; 3]) {
        let sidebar = Color32::from_rgb(rgb[0], rgb[1], rgb[2]);
        let luminance =
            (0.2126 * f32::from(rgb[0]) + 0.7152 * f32::from(rgb[1]) + 0.0722 * f32::from(rgb[2]))
                / 255.0;
        let (text, muted) = if luminance > 0.58 {
            (hex(0x16242D), hex(0x556672))
        } else {
            (hex(0xE8EEF3), hex(0x93A3B0))
        };
        self.sidebar = sidebar;
        self.sidebar_hover = mix(sidebar, text, 0.12);
        self.sidebar_text = text;
        self.sidebar_muted = muted;
    }

    /// Deterministic accent color for a programming language bar segment.
    /// Every returned color comes from the active palette.
    pub fn language_color(&self, language: &str) -> Color32 {
        let colors = [
            self.brand,
            self.gold,
            self.success,
            self.warning,
            self.danger,
            self.brand_strong,
            self.muted,
        ];
        let hash = language.bytes().fold(2166136261_u32, |hash, byte| {
            (hash ^ u32::from(byte)).wrapping_mul(16777619)
        });
        colors[hash as usize % colors.len()]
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
pub fn install(
    ctx: &egui::Context,
    mode: ThemeMode,
    accent: Accent,
    font_scale: f32,
    density: Density,
) {
    for egui_theme in [egui::Theme::Light, egui::Theme::Dark] {
        let theme = if egui_theme == mode.egui_theme() {
            mode
        } else if egui_theme == egui::Theme::Dark {
            ThemeMode::Dark
        } else {
            ThemeMode::Light
        };
        let mut p = Palette::for_mode(theme);
        p.apply_accent(theme, accent);
        let font_scale = font_scale.clamp(0.8, 1.3);
        let (item_x, item_y, button_x, button_y) = density.metrics();
        let mut visuals = match egui_theme {
            egui::Theme::Dark => Visuals::dark(),
            egui::Theme::Light => Visuals::light(),
        };

        visuals.window_fill = p.canvas;
        visuals.panel_fill = p.canvas;
        visuals.window_stroke = Stroke::new(1.0, p.border);
        visuals.window_corner_radius = CornerRadius::same(12);
        visuals.menu_corner_radius = CornerRadius::same(10);
        visuals.extreme_bg_color = p.field_bg;
        visuals.text_edit_bg_color = Some(p.field_bg);
        visuals.faint_bg_color = p.canvas;
        visuals.code.bg_color = p.brand_soft;
        visuals.hyperlink_color = p.brand;
        visuals.warn_fg_color = p.warning;
        visuals.error_fg_color = p.danger;
        visuals.dark_mode = egui_theme == egui::Theme::Dark;
        visuals.override_text_color = Some(p.text);
        visuals.selection = Selection {
            bg_fill: p.brand_soft,
            stroke: Stroke::new(1.0, p.text),
        };

        let inactive = WidgetVisuals {
            bg_fill: p.field_bg,
            weak_bg_fill: p.field_bg,
            bg_stroke: Stroke::new(1.0, p.border),
            corner_radius: CornerRadius::same(8),
            fg_stroke: Stroke::new(1.0, p.text),
            expansion: 0.0,
        };
        let hovered = WidgetVisuals {
            bg_fill: p.brand_soft,
            weak_bg_fill: p.brand_soft,
            bg_stroke: Stroke::new(1.0, p.brand),
            corner_radius: CornerRadius::same(8),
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
            corner_radius: CornerRadius::same(8),
            fg_stroke: Stroke::new(1.0, p.muted),
            expansion: 0.0,
        };
        visuals.widgets.inactive = inactive;
        visuals.widgets.hovered = hovered;
        visuals.widgets.active = active;
        visuals.widgets.open = hovered;

        let style = Style {
            spacing: egui::Spacing {
                item_spacing: egui::vec2(item_x, item_y),
                window_margin: egui::Margin::same(0),
                button_padding: egui::vec2(button_x, button_y),
                ..Default::default()
            },
            override_font_id: Some(FontId::new(13.0 * font_scale, FontFamily::Proportional)),
            text_styles: text_styles(font_scale),
            visuals,
            ..ctx.style_of(egui_theme).as_ref().clone()
        };
        ctx.set_style_of(egui_theme, style);
    }
    ctx.set_theme(mode.egui_theme());
}

fn text_styles(scale: f32) -> BTreeMap<TextStyle, FontId> {
    let prop = || FontFamily::Proportional;
    let size = |base: f32| base * scale;
    [
        (TextStyle::Heading, FontId::new(size(21.0), prop())),
        (TextStyle::Body, FontId::new(size(13.0), prop())),
        (TextStyle::Button, FontId::new(size(13.0), prop())),
        (TextStyle::Small, FontId::new(size(11.5), prop())),
        (
            TextStyle::Monospace,
            FontId::new(size(12.0), FontFamily::Monospace),
        ),
    ]
    .into_iter()
    .collect()
}

/// A rounded, flat card frame matching the Cinny-inspired Fjord geometry.
pub fn card_frame(p: &Palette) -> egui::Frame {
    egui::Frame::default()
        .fill(p.panel)
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(egui::Margin::symmetric(18, 16))
}

/// Accent button with guaranteed contrast in all themes.
pub fn primary_button(p: &Palette, text: impl Into<egui::WidgetText>) -> egui::Button<'_> {
    let text = text.into().color(p.on_brand);
    egui::Button::new(text)
        .fill(p.brand)
        .stroke(Stroke::new(1.0, p.brand))
        .corner_radius(8.0)
}

pub fn subtle_button(p: &Palette, text: impl Into<egui::WidgetText>) -> egui::Button<'_> {
    egui::Button::new(text)
        .fill(p.field_bg)
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(8.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn palettes_are_distinct_and_forges_have_distinct_dots() {
        for (index, theme) in ThemeMode::ALL.iter().enumerate() {
            let palette = Palette::for_mode(*theme);
            for other in ThemeMode::ALL.iter().skip(index + 1) {
                let other_palette = Palette::for_mode(*other);
                assert_ne!(palette.canvas, other_palette.canvas);
                assert_ne!(palette.brand, other_palette.brand);
                assert_ne!(palette.sidebar, other_palette.sidebar);
            }
            assert_ne!(palette.text, palette.muted);
            assert_ne!(palette.panel, palette.canvas);
        }
        let light = Palette::for_mode(ThemeMode::Light);
        let dark = Palette::for_mode(ThemeMode::Dark);
        assert_ne!(light.canvas, dark.canvas);
        assert_ne!(
            light.forge_dot(&ForgeKind::GITHUB.into()),
            light.forge_dot(&ForgeKind::CODEBERG.into())
        );
        assert_ne!(light.brand, hex(0x2185D0)); // not Codeberg's exact blue
    }

    #[test]
    fn theme_toggle_cycles_through_every_theme() {
        let mut theme = ThemeMode::Dark;
        for _ in 0..ThemeMode::ALL.len() {
            let next = theme.toggle();
            assert_ne!(theme, next);
            theme = next;
        }
        assert_eq!(theme, ThemeMode::Dark);
        assert!(!ThemeMode::Light.is_dark());
        assert!(ThemeMode::Orchid.is_dark());
    }

    #[test]
    fn every_theme_roundtrips_through_json() {
        for theme in ThemeMode::ALL {
            let json = serde_json::to_string(&theme).unwrap();
            assert_eq!(serde_json::from_str::<ThemeMode>(&json).unwrap(), theme);
        }
        assert_eq!(
            serde_json::from_str::<ThemeMode>(r#""Light""#).unwrap(),
            ThemeMode::Light
        );
    }

    #[test]
    fn accent_and_sidebar_overrides_preserve_surfaces() {
        let base = Palette::for_mode(ThemeMode::Dark);
        let mut accent = Palette::for_mode(ThemeMode::Dark);
        accent.apply_accent(ThemeMode::Dark, Accent::Rose);
        assert_ne!(accent.brand, base.brand);
        assert_eq!(accent.canvas, base.canvas);
        assert_eq!(accent.sidebar, base.sidebar);

        let mut light_sidebar = Palette::for_mode(ThemeMode::Dark);
        light_sidebar.apply_sidebar_rgb([245, 245, 245]);
        assert_eq!(light_sidebar.sidebar.r(), 245);
        assert_eq!(light_sidebar.sidebar_text, hex(0x16242D));
        assert_ne!(light_sidebar.sidebar_hover, light_sidebar.sidebar);

        for theme in ThemeMode::ALL {
            for accent in Accent::ALL {
                let mut palette = Palette::for_mode(theme);
                palette.apply_accent(theme, accent);
                assert_ne!(palette.brand, palette.canvas);
            }
        }
    }
}
