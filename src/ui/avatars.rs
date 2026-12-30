//! Avatar image cache loaded asynchronously through the worker thread.

use super::JigitApp;
use crate::model::ForgeKind;
use crate::theme::Palette;
use crate::worker::Command;
use egui::{ColorImage, CornerRadius, TextureHandle, TextureOptions};
use std::collections::{HashMap, VecDeque};

const MAX_IMAGE_ENTRIES: usize = 64;
const MAX_IMAGE_BYTES: usize = 32 * 1024 * 1024;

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
}

impl Default for AvatarCache {
    fn default() -> Self {
        Self {
            entries: HashMap::new(),
            order: VecDeque::new(),
            total_bytes: 0,
            frame: 1,
        }
    }
}

impl AvatarCache {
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
        while self.entries.len() > MAX_IMAGE_ENTRIES || self.total_bytes > MAX_IMAGE_BYTES {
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
        result: Result<Vec<u8>, String>,
    ) {
        let entry = match result {
            Ok(bytes) => match decode_image(&bytes) {
                Some(rgba) => {
                    let size = [rgba.width() as usize, rgba.height() as usize];
                    let color_image = ColorImage::from_rgba_unmultiplied(size, rgba.as_raw());
                    let texture = ctx.load_texture(
                        format!("image:{url}"),
                        color_image,
                        TextureOptions::LINEAR,
                    );
                    let bytes = texture.byte_size();
                    ImageEntry::Ready { texture, bytes }
                }
                None => ImageEntry::Failed,
            },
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

pub fn decode_image(bytes: &[u8]) -> Option<image::RgbaImage> {
    if let Ok(image) = image::load_from_memory(bytes) {
        return Some(image.to_rgba8());
    }
    decode_svg(bytes)
}

fn decode_svg(bytes: &[u8]) -> Option<image::RgbaImage> {
    static FONTS: std::sync::OnceLock<resvg::usvg::FontdbResolver> = std::sync::OnceLock::new();
    let font_resolver = FONTS.get_or_init(|| {
        resvg::usvg::FontdbResolver::new(|| {
            let mut db = resvg::usvg::fontdb::Database::new();
            db.load_font_data(epaint_default_fonts::UBUNTU_LIGHT.to_vec());
            db.load_font_data(epaint_default_fonts::HACK_REGULAR.to_vec());
            db.set_sans_serif_family("Ubuntu");
            db.set_serif_family("Ubuntu");
            db.set_monospace_family("Hack");
            db.set_cursive_family("Ubuntu");
            db.set_fantasy_family("Ubuntu");
            db
        })
    });
    let options = resvg::usvg::Options {
        font_family: "Ubuntu".to_owned(),
        ..Default::default()
    };
    let resolvers = resvg::usvg::Resolvers {
        font: font_resolver,
        ..Default::default()
    };
    let tree = resvg::usvg::Tree::from_data(bytes, &options, &resolvers).ok()?;
    let size = tree.size();
    let natural_width = size.width().max(1.0);
    let natural_height = size.height().max(1.0);
    let scale = (1024.0 / natural_width)
        .min(1024.0 / natural_height)
        .min(2.0);
    let width = (natural_width * scale).ceil().max(1.0) as u32;
    let height = (natural_height * scale).ceil().max(1.0) as u32;
    let mut pixmap = resvg::tiny_skia::Pixmap::new(width, height)?;
    let transform = resvg::tiny_skia::Transform::from_scale(scale, scale);
    resvg::render(&tree, transform, &mut pixmap.as_mut());
    image::RgbaImage::from_raw(width, height, pixmap.take())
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

    #[test]
    fn evicts_completed_images_before_inflight_requests() {
        let mut cache = AvatarCache::default();
        let initial_frame = cache.frame;
        for index in 0..MAX_IMAGE_ENTRIES {
            let url = format!("https://example.test/{index}.png");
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
        assert_eq!(cache.entries.len(), MAX_IMAGE_ENTRIES);
    }

    #[test]
    fn decodes_svg_badges_without_panicking() {
        let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="20"><rect width="40" height="20" fill="#2a869c"/><text x="4" y="14" font-size="10">ok</text></svg>"##;
        let image = decode_image(svg).expect("SVG should rasterize");
        assert!(image.width() >= 40 && image.height() >= 20);
        assert!(image.pixels().any(|pixel| pixel.0[3] > 0));
    }
}
