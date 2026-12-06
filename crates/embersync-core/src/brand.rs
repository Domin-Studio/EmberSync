//! Procedural EmberSync mark (used for the tray icon, window icon and generated `.ico`), so no
//! binary art or resource compiler is needed. A gradient ring (cyan → purple → magenta) around an
//! ember dot on a dark rounded tile.

use crate::Rgb;
use crate::color::sample_palette;

/// RGBA pixels (row-major, top-down) of the EmberSync mark at `size`×`size`.
pub fn icon_rgba(size: u32) -> Vec<u8> {
    let mut out = Vec::with_capacity((size * size * 4) as usize);
    let s = size as f32;
    let palette = [
        Rgb::EMBER_CYAN,
        Rgb::EMBER_PURPLE,
        Rgb::EMBER_MAGENTA,
        Rgb::EMBER_CYAN,
    ];
    for y in 0..size {
        for x in 0..size {
            // Supersample 4x4 for smooth edges.
            let (mut r, mut g, mut b, mut a) = (0f32, 0f32, 0f32, 0f32);
            for sy in 0..4 {
                for sx in 0..4 {
                    let px = (x as f32 + (sx as f32 + 0.5) / 4.0) / s;
                    let py = (y as f32 + (sy as f32 + 0.5) / 4.0) / s;
                    let (c, alpha) = shade(px, py, &palette);
                    r += c.r as f32 * alpha;
                    g += c.g as f32 * alpha;
                    b += c.b as f32 * alpha;
                    a += alpha;
                }
            }
            let n = 16.0;
            let (r, g, b) = if a > 0.0 {
                (r / a, g / a, b / a)
            } else {
                (0.0, 0.0, 0.0)
            };
            out.extend_from_slice(&[r as u8, g as u8, b as u8, (a / n * 255.0) as u8]);
        }
    }
    out
}

fn shade(x: f32, y: f32, palette: &[Rgb]) -> (Rgb, f32) {
    // Rounded square tile.
    let (dx, dy) = ((x - 0.5).abs(), (y - 0.5).abs());
    let r = 0.22;
    let qx = (dx - (0.5 - r)).max(0.0);
    let qy = (dy - (0.5 - r)).max(0.0);
    if (qx * qx + qy * qy).sqrt() > r {
        return (Rgb::BLACK, 0.0);
    }
    let tile = Rgb::new(0x10, 0x0E, 0x1A);
    let (cx, cy) = (x - 0.5, y - 0.5);
    let d = (cx * cx + cy * cy).sqrt();
    let angle = cy.atan2(cx) / std::f32::consts::TAU + 0.5;
    if (0.24..=0.36).contains(&d) {
        return (sample_palette(palette, angle, false), 1.0);
    }
    if d < 0.13 {
        return (Rgb::new(0xFF, 0x8A, 0x3D).lerp(Rgb::EMBER_MAGENTA, d / 0.13), 1.0);
    }
    (tile, 1.0)
}

/// Encode a multi-size `.ico` (PNG-less, 32-bit BMP entries) from the procedural mark.
pub fn ico_file(sizes: &[u32]) -> Vec<u8> {
    let mut dir = Vec::new();
    let mut data = Vec::new();
    let header = 6 + 16 * sizes.len();
    dir.extend_from_slice(&[0, 0, 1, 0]);
    dir.extend_from_slice(&(sizes.len() as u16).to_le_bytes());
    for &s in sizes {
        let rgba = icon_rgba(s);
        let mut bmp = Vec::new();
        // BITMAPINFOHEADER: height is doubled (XOR + AND masks).
        bmp.extend_from_slice(&40u32.to_le_bytes());
        bmp.extend_from_slice(&(s as i32).to_le_bytes());
        bmp.extend_from_slice(&((s * 2) as i32).to_le_bytes());
        bmp.extend_from_slice(&1u16.to_le_bytes());
        bmp.extend_from_slice(&32u16.to_le_bytes());
        bmp.extend_from_slice(&[0u8; 24]);
        for y in (0..s).rev() {
            for x in 0..s {
                let i = ((y * s + x) * 4) as usize;
                bmp.extend_from_slice(&[rgba[i + 2], rgba[i + 1], rgba[i], rgba[i + 3]]);
            }
        }
        let mask_row = s.div_ceil(32) * 4;
        bmp.extend(std::iter::repeat_n(0u8, (mask_row * s) as usize));
        let offset = header + data.len();
        dir.push(if s >= 256 { 0 } else { s as u8 });
        dir.push(if s >= 256 { 0 } else { s as u8 });
        dir.extend_from_slice(&[0, 0, 1, 0, 32, 0]);
        dir.extend_from_slice(&(bmp.len() as u32).to_le_bytes());
        dir.extend_from_slice(&(offset as u32).to_le_bytes());
        data.extend_from_slice(&bmp);
    }
    dir.extend_from_slice(&data);
    dir
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icon_has_transparent_corners_and_opaque_centre() {
        let px = icon_rgba(32);
        assert_eq!(px.len(), 32 * 32 * 4);
        assert_eq!(px[3], 0, "corner transparent");
        let c = ((16 * 32 + 16) * 4) as usize;
        assert_eq!(px[c + 3], 255, "centre opaque");
    }

    #[test]
    fn ico_header() {
        let ico = ico_file(&[16, 32]);
        assert_eq!(&ico[..6], &[0, 0, 1, 0, 2, 0]);
        assert_eq!(ico[6], 16);
    }
}
