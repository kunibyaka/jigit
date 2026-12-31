//! Shared Jigit application icon drawing (window icon and system tray).

/// Render the rounded mountain mark as RGBA8 pixels (`size × size × 4`).
pub fn rgba(size: usize) -> Vec<u8> {
    let mut rgba = vec![0u8; size * size * 4];
    let brand = [0x2A, 0x86, 0x9C];
    let snow = [0xD9, 0xEF, 0xF3];
    let gold = [0xF0, 0xC8, 0x6A];

    for y in 0..size {
        for x in 0..size {
            let fx = x as f32 / size as f32;
            let fy = y as f32 / size as f32;
            let mut color = brand;

            // Two mountain ridges.
            let ridge1 = 0.70 - (fx - 0.34).abs() * 1.25;
            let ridge2 = 0.70 - (fx - 0.70).abs() * 1.15;
            let ridge = ridge1.min(ridge2);
            if fy > ridge && fy < 0.78 {
                color = if fy < ridge + 0.09 { snow } else { brand };
            }
            // Waterline.
            if (0.78..0.84).contains(&fy) {
                color = gold;
            }
            // Rounded-square mask.
            let dx = (fx - 0.5).abs();
            let dy = (fy - 0.5).abs();
            let alpha = if dx > 0.44 && dy > 0.44 && (dx - 0.44).hypot(dy - 0.44) > 0.06 {
                0
            } else {
                255
            };

            let i = (y * size + x) * 4;
            rgba[i..i + 3].copy_from_slice(&color);
            rgba[i + 3] = alpha;
        }
    }
    rgba
}

/// Convert the RGBA icon to ARGB32 network byte order for StatusNotifierItem.
#[cfg(target_os = "linux")]
pub fn argb32(size: usize) -> Vec<u8> {
    let rgba = rgba(size);
    let mut out = Vec::with_capacity(rgba.len());
    for pixel in rgba.as_chunks::<4>().0 {
        out.extend_from_slice(&[pixel[3], pixel[0], pixel[1], pixel[2]]);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icon_has_rounded_corners_and_solid_center() {
        let pixels = rgba(32);
        assert_eq!(pixels.len(), 32 * 32 * 4);
        assert_eq!(pixels[3], 0, "top-left corner should be transparent");
        let center = (16 * 32 + 16) * 4;
        assert_eq!(pixels[center + 3], 255);
    }
}
