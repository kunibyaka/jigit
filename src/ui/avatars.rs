//! Avatar image cache loaded asynchronously through the worker thread.

use super::JigitApp;
use crate::imaging::DecodedImage;
use crate::model::ForgeKind;
use crate::theme::Palette;
use crate::tr_fmt;
use crate::worker::Command;
use egui::{ColorImage, CornerRadius, TextureHandle, TextureOptions};
use std::collections::{HashMap, VecDeque};

/// Defaults keep avatar/Markdown image textures bounded while leaving room
/// for a full screen of large avatars (visible entries are never evicted).
pub const DEFAULT_MAX_IMAGE_ENTRIES: usize = 32;
pub const DEFAULT_MAX_IMAGE_BYTES: usize = 16 * 1024 * 1024;

enum ImageEntry {
    Loading,
    Ready {
        texture: TextureHandle,
        bytes: usize,
    },
    Failed,
}

struct CachedImage {
    entry: ImageEntry,
    last_used_frame: u64,
}

/// Shared LRU cache for avatars and Markdown images, keyed by absolute URL.
pub struct AvatarCache {
    entries: HashMap<String, CachedImage>,
    order: VecDeque<String>,
    total_bytes: usize,
    frame: u64,
    max_entries: usize,
    max_bytes: usize,
}

impl Default for AvatarCache {
    fn default() -> Self {
        Self::with_limits(DEFAULT_MAX_IMAGE_ENTRIES, DEFAULT_MAX_IMAGE_BYTES)
    }
}

impl AvatarCache {
    pub fn with_limits(max_entries: usize, max_bytes: usize) -> Self {
        Self {
            entries: HashMap::new(),
            order: VecDeque::new(),
            total_bytes: 0,
            frame: 1,
            max_entries: max_entries.max(8),
            max_bytes: max_bytes.max(1024 * 1024),
        }
    }

    /// Update cache limits at runtime; stale entries are evicted immediately,
    /// while entries visible in the current frame survive until the next frame.
    pub fn set_limits(&mut self, max_entries: usize, max_bytes: usize) {
        self.max_entries = max_entries.max(8);
        self.max_bytes = max_bytes.max(1024 * 1024);
        self.evict();
    }

    /// Advance the frame generation; images used in the current frame are
    /// protected from eviction so large visible lists do not enter a
    /// request/evict/flicker loop.
    pub fn begin_frame(&mut self) {
        self.frame = self.frame.wrapping_add(1);
    }

    fn touch(&mut self, url: &str) {
        if let Some(position) = self.order.iter().position(|entry| entry == url) {
            self.order.remove(position);
        }
        self.order.push_back(url.to_owned());
        if let Some(cached) = self.entries.get_mut(url) {
            cached.last_used_frame = self.frame;
        }
    }

    fn remove(&mut self, url: &str) {
        if let Some(cached) = self.entries.remove(url)
            && let ImageEntry::Ready { bytes, .. } = cached.entry
        {
            self.total_bytes = self.total_bytes.saturating_sub(bytes);
        }
    }

    fn evict(&mut self) {
        while self.entries.len() > self.max_entries || self.total_bytes > self.max_bytes {
            // Keep images used in the current frame and in-flight requests so
            // visible avatars do not blink when a large list is on screen.
            let frame = self.frame;
            let Some(index) = self.order.iter().position(|url| {
                self.entries.get(url).is_some_and(|cached| {
                    cached.last_used_frame < frame && !matches!(cached.entry, ImageEntry::Loading)
                })
            }) else {
                break;
            };
            let oldest = self.order.remove(index).expect("index came from order");
            self.remove(&oldest);
        }
    }
}

impl JigitApp {
    /// Request any remote image (avatar or Markdown image) once.
    pub fn ensure_image(&mut self, url: Option<&str>) {
        self.ensure_image_for(url, None);
    }

    /// Request a Markdown image, authenticating against `account_id` when the
    /// image belongs to a repository rendered by that account.
    pub fn ensure_image_for(&mut self, url: Option<&str>, account_id: Option<&str>) {
        let Some(url) = url.map(str::trim).filter(|url| !url.is_empty()) else {
            return;
        };
        if self.avatars.entries.contains_key(url) {
            self.avatars.touch(url);
            return;
        }
        let account = account_id.and_then(|id| {
            self.all_accounts()
                .into_iter()
                .find(|account| account.id == id && !self.is_demo(&account.id))
        });
        let frame = self.avatars.frame;
        self.avatars.entries.insert(
            url.to_owned(),
            CachedImage {
                entry: ImageEntry::Loading,
                last_used_frame: frame,
            },
        );
        self.avatars.order.push_back(url.to_owned());
        self.avatars.evict();
        self.worker.send(Command::LoadAvatar {
            url: url.to_owned(),
            account,
        });
    }

    pub fn image_texture(&mut self, url: Option<&str>) -> Option<TextureHandle> {
        self.avatar_texture(url)
    }

    pub fn image_loading(&self, url: &str) -> bool {
        self.avatars
            .entries
            .get(url.trim())
            .is_some_and(|cached| matches!(cached.entry, ImageEntry::Loading))
    }
}

impl JigitApp {
    /// Request an avatar once; failures stay cached so we do not loop.
    pub fn ensure_avatar(&mut self, url: Option<&str>) {
        let Some(url) = url.map(str::trim).filter(|url| !url.is_empty()) else {
            return;
        };
        if self.avatars.entries.contains_key(url) {
            self.avatars.touch(url);
            return;
        }
        let frame = self.avatars.frame;
        self.avatars.entries.insert(
            url.to_owned(),
            CachedImage {
                entry: ImageEntry::Loading,
                last_used_frame: frame,
            },
        );
        self.avatars.order.push_back(url.to_owned());
        self.avatars.evict();
        self.worker.send(Command::LoadAvatar {
            url: url.to_owned(),
            account: None,
        });
    }

    pub fn avatar_texture(&mut self, url: Option<&str>) -> Option<TextureHandle> {
        let url = url?.trim().to_owned();
        let texture = match self.avatars.entries.get(&url) {
            Some(CachedImage {
                entry: ImageEntry::Ready { texture, .. },
                ..
            }) => Some(texture.clone()),
            _ => None,
        };
        if texture.is_some() {
            self.avatars.touch(&url);
        }
        texture
    }

    pub fn apply_avatar_loaded(
        &mut self,
        ctx: &egui::Context,
        url: String,
        result: Result<DecodedImage, String>,
    ) {
        let entry = match result {
            Ok(decoded) => {
                let color_image = ColorImage::from_rgba_unmultiplied(
                    [decoded.width, decoded.height],
                    &decoded.rgba,
                );
                let texture = ctx.load_texture(
                    tr_fmt!("image:{}", url),
                    color_image,
                    TextureOptions::LINEAR,
                );
                let bytes = texture.byte_size();
                ImageEntry::Ready { texture, bytes }
            }
            Err(_) => ImageEntry::Failed,
        };
        self.avatars.remove(&url);
        if let ImageEntry::Ready { bytes, .. } = &entry {
            self.avatars.total_bytes += bytes;
        }
        let frame = self.avatars.frame;
        self.avatars.entries.insert(
            url.clone(),
            CachedImage {
                entry,
                last_used_frame: frame,
            },
        );
        self.avatars.touch(&url);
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
    paint_avatar_with_corners(
        ui,
        rect,
        p,
        initials,
        forge,
        texture,
        CornerRadius::same(corner as u8),
        font_size,
    );
}

/// Paint an avatar with independent corner radii (for edge-to-edge cover
/// images whose top corners match the card and bottom corners stay square).
#[allow(clippy::too_many_arguments)]
pub fn paint_avatar_with_corners(
    ui: &mut egui::Ui,
    rect: egui::Rect,
    p: &Palette,
    initials: &str,
    forge: &ForgeKind,
    texture: Option<&TextureHandle>,
    corner: CornerRadius,
    font_size: f32,
) {
    if let Some(texture) = texture {
        let shape = egui::epaint::RectShape::new(
            rect,
            corner,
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
        let panel_luma =
            0.299 * p.panel.r() as f32 + 0.587 * p.panel.g() as f32 + 0.114 * p.panel.b() as f32;
        let color = if forge.as_str() == ForgeKind::GITHUB {
            if panel_luma > 128.0 {
                p.on_brand
            } else {
                p.sidebar_text
            }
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::imaging::decode_image;

    #[test]
    fn evicts_completed_images_before_inflight_requests() {
        let mut cache = AvatarCache::default();
        let initial_frame = cache.frame;
        for index in 0..cache.max_entries {
            let url = tr_fmt!("https://example.test/{}.png", index);
            cache.entries.insert(
                url.clone(),
                CachedImage {
                    entry: ImageEntry::Loading,
                    last_used_frame: initial_frame,
                },
            );
            cache.order.push_back(url);
        }
        cache.begin_frame();
        let first = "https://example.test/0.png".to_owned();
        cache.entries.get_mut(&first).unwrap().entry = ImageEntry::Failed;
        let newest = "https://example.test/new.png".to_owned();
        let current_frame = cache.frame;
        cache.entries.insert(
            newest.clone(),
            CachedImage {
                entry: ImageEntry::Loading,
                last_used_frame: current_frame,
            },
        );
        cache.order.push_back(newest.clone());
        cache.evict();
        assert!(!cache.entries.contains_key(&first));
        assert!(cache.entries.contains_key(&newest));
        assert_eq!(cache.entries.len(), cache.max_entries);
    }

    #[test]
    fn runtime_limits_evict_stale_entries_but_keep_current_frame() {
        let mut cache = AvatarCache::with_limits(12, 1024 * 1024);
        for index in 0..12 {
            let url = tr_fmt!("https://example.test/{}.png", index);
            let frame = cache.frame;
            cache.entries.insert(
                url.clone(),
                CachedImage {
                    entry: ImageEntry::Failed,
                    last_used_frame: frame,
                },
            );
            cache.order.push_back(url);
        }
        cache.begin_frame();
        for index in 0..12 {
            cache.touch(&tr_fmt!("https://example.test/{}.png", index));
        }
        cache.set_limits(8, 1024 * 1024);
        // Entries used in the current frame survive lowering the cap until
        // the next frame, so visible avatars never flash.
        assert_eq!(cache.entries.len(), 12);
        cache.begin_frame();
        cache.set_limits(8, 1024 * 1024);
        assert_eq!(cache.entries.len(), 8);
    }

    #[test]
    fn decodes_svg_badges_without_panicking() {
        let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="20"><rect width="40" height="20" fill="#2a869c"/><text x="4" y="14" font-size="10">ok</text></svg>"##;
        let image = decode_image(svg).expect("SVG should rasterize");
        assert!(image.width >= 40 && image.height >= 20);
        assert!(image.rgba.chunks(4).any(|pixel| pixel[3] > 0));
    }
}
