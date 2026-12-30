//! Image decoding shared by the worker thread (avatar/Markdown images and
//! repository file previews) so the GUI thread never rasterizes images.

use std::io::Cursor;

/// Maximum number of pixels decoded for a single image.
pub const MAX_IMAGE_PIXELS: u64 = 16_000_000;

/// Decoded RGBA8 image ready to be uploaded as an egui texture.
#[derive(Clone, Debug)]
pub struct DecodedImage {
    pub width: usize,
    pub height: usize,
    pub rgba: Vec<u8>,
}

impl DecodedImage {
    pub fn byte_len(&self) -> usize {
        self.rgba.len()
    }
}

/// Decode a raster image (PNG/JPEG/GIF/WebP/BMP/ICO/AVIF when supported) or
/// rasterize an SVG. Returns `None` for invalid or oversized inputs.
pub fn decode_image(bytes: &[u8]) -> Option<DecodedImage> {
    if let Some(decoded) = decode_raster(bytes) {
        return Some(decoded);
    }
    decode_svg(bytes)
}

fn decode_raster(bytes: &[u8]) -> Option<DecodedImage> {
    let reader = image::ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let (width, height) = reader.into_dimensions().ok()?;
    if width == 0
        || height == 0
        || u64::from(width).saturating_mul(u64::from(height)) > MAX_IMAGE_PIXELS
    {
        return None;
    }
    let image = image::load_from_memory(bytes).ok()?.to_rgba8();
    Some(DecodedImage {
        width: image.width() as usize,
        height: image.height() as usize,
        rgba: image.into_raw(),
    })
}

fn decode_svg(bytes: &[u8]) -> Option<DecodedImage> {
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
    if u64::from(width).saturating_mul(u64::from(height)) > MAX_IMAGE_PIXELS {
        return None;
    }
    let mut pixmap = resvg::tiny_skia::Pixmap::new(width, height)?;
    let transform = resvg::tiny_skia::Transform::from_scale(scale, scale);
    resvg::render(&tree, transform, &mut pixmap.as_mut());
    Some(DecodedImage {
        width: width as usize,
        height: height as usize,
        rgba: pixmap.take(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_svg_badges() {
        let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="20"><rect width="40" height="20" fill="#2a869c"/><text x="4" y="14" font-size="10">ok</text></svg>"##;
        let image = decode_image(svg).expect("SVG should rasterize");
        assert!(image.width >= 40 && image.height >= 20);
        assert_eq!(image.rgba.len(), image.width * image.height * 4);
        assert!(image.rgba.chunks(4).any(|pixel| pixel[3] > 0));
    }

    #[test]
    fn rejects_garbage_and_oversized_dimensions() {
        assert!(decode_image(b"not an image").is_none());
        // A tiny PNG header claiming absurd dimensions should not allocate.
        let mut png = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
        png.extend_from_slice(&[0, 0, 0, 13]);
        png.extend_from_slice(b"IHDR");
        png.extend_from_slice(&[0x00, 0x01, 0x00, 0x00]); // width 65536
        png.extend_from_slice(&[0x00, 0x01, 0x00, 0x00]); // height 65536
        png.extend_from_slice(&[8, 6, 0, 0, 0]);
        png.extend_from_slice(&[0, 0, 0, 0]); // bad CRC is fine; dimensions guard runs first
        assert!(decode_image(&png).is_none());
    }
}
