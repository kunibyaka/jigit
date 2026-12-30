//! Avatar image cache loaded asynchronously through the worker thread.

use super::JigitApp;
use crate::model::ForgeKind;
use crate::theme::Palette;
use crate::worker::Command;
use egui::{ColorImage, CornerRadius, TextureHandle, TextureOptions};
use std::collections::HashMap;

enum AvatarEntry {
    Loading,
    Ready(TextureHandle),
    Failed,
}

/// Shared cache for avatars and Markdown images, keyed by absolute URL.
#[derive(Default)]
pub struct AvatarCache {
    entries: HashMap<String, AvatarEntry>,
}

impl JigitApp {
    /// Request any remote image (avatar or Markdown image) once.
    pub fn ensure_image(&mut self, url: Option<&str>) {
        self.ensure_avatar(url);
    }

    pub fn image_texture(&self, url: Option<&str>) -> Option<TextureHandle> {
        self.avatar_texture(url)
    }

    pub fn image_loading(&self, url: &str) -> bool {
        matches!(
            self.avatars.entries.get(url.trim()),
            Some(AvatarEntry::Loading)
        )
    }
}

impl JigitApp {
    /// Request an avatar once; failures stay cached so we do not loop.
    pub fn ensure_avatar(&mut self, url: Option<&str>) {
        let Some(url) = url.map(str::trim).filter(|url| !url.is_empty()) else {
            return;
        };
        if self.avatars.entries.contains_key(url) {
            return;
        }
        self.avatars
            .entries
            .insert(url.to_owned(), AvatarEntry::Loading);
        self.worker.send(Command::LoadAvatar {
            url: url.to_owned(),
        });
    }

    pub fn avatar_texture(&self, url: Option<&str>) -> Option<TextureHandle> {
        let url = url?.trim();
        match self.avatars.entries.get(url) {
            Some(AvatarEntry::Ready(texture)) => Some(texture.clone()),
            _ => None,
        }
    }

    pub fn apply_avatar_loaded(
        &mut self,
        ctx: &egui::Context,
        url: String,
        result: Result<Vec<u8>, String>,
    ) {
        let entry = match result {
            Ok(bytes) => match image::load_from_memory(&bytes) {
                Ok(image) => {
                    let rgba = image.to_rgba8();
                    let size = [rgba.width() as usize, rgba.height() as usize];
                    let color_image = ColorImage::from_rgba_unmultiplied(size, rgba.as_raw());
                    let texture = ctx.load_texture(
                        format!("avatar:{url}"),
                        color_image,
                        TextureOptions::LINEAR,
                    );
                    AvatarEntry::Ready(texture)
                }
                Err(_) => AvatarEntry::Failed,
            },
            Err(_) => AvatarEntry::Failed,
        };
        self.avatars.entries.insert(url, entry);
    }
}

/// Paint an avatar image clipped to a rounded rectangle, or initials fallback.
#[allow(clippy::too_many_arguments)]
pub fn paint_avatar(
    ui: &mut egui::Ui,
    rect: egui::Rect,
    p: &Palette,
    initials: &str,
    forge: &ForgeKind,
    texture: Option<&TextureHandle>,
    corner: f32,
    font_size: f32,
) {
    if let Some(texture) = texture {
        let shape = egui::epaint::RectShape::new(
            rect,
            CornerRadius::same(corner as u8),
            egui::Color32::WHITE,
            egui::Stroke::NONE,
            egui::StrokeKind::Inside,
        )
        .with_texture(
            texture.id(),
            egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
        );
        ui.painter().add(shape);
    } else {
        let painter = ui.painter();
        painter.rect_filled(rect, corner, p.forge_dot(forge));
        let color = if forge.as_str() == ForgeKind::GITHUB {
            p.sidebar_text
        } else {
            p.on_brand
        };
        painter.text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            initials,
            egui::FontId::proportional(font_size),
            color,
        );
    }
}
