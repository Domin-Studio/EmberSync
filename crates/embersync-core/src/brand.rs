//! The EmberSync mark (window, tray and `.ico` icons, and the logo in the app). Drawn in
//! `assets/embersync-icon.svg` in the same style as the other Ember apps — a flame inside two
//! sync arrows in the ember gradient on a dark ember tile — and rendered to PNGs by
//! `cargo run -p embersync-core --example render_icon`.

const PNGS: [(u32, &[u8]); 7] = [
    (16, include_bytes!("../../../assets/icon/embersync-16.png")),
    (24, include_bytes!("../../../assets/icon/embersync-24.png")),
    (32, include_bytes!("../../../assets/icon/embersync-32.png")),
    (48, include_bytes!("../../../assets/icon/embersync-48.png")),
    (64, include_bytes!("../../../assets/icon/embersync-64.png")),
    (128, include_bytes!("../../../assets/icon/embersync-128.png")),
    (256, include_bytes!("../../../assets/icon/embersync-256.png")),
];

fn decode(bytes: &[u8]) -> Option<(u32, Vec<u8>)> {
    let mut dec = png::Decoder::new(std::io::Cursor::new(bytes));
    dec.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = dec.read_info().ok()?;
    let mut buf = vec![0; reader.output_buffer_size()];
    let info = reader.next_frame(&mut buf).ok()?;
    buf.truncate(info.buffer_size());
    let rgba = match info.color_type {
        png::ColorType::Rgba => buf,
        png::ColorType::Rgb => buf.chunks(3).flat_map(|p| [p[0], p[1], p[2], 255]).collect(),
        _ => return None,
    };
    Some((info.width, rgba))
}

/// RGBA pixels (row-major, top-down, straight alpha) of the EmberSync mark at `size`×`size`.
/// Uses the exact embedded size when there is one, otherwise box-downsamples the next larger.
pub fn icon_rgba(size: u32) -> Vec<u8> {
    let size = size.max(1);
    let (src_size, bytes) = PNGS
        .iter()
        .find(|(s, _)| *s >= size)
        .copied()
        .unwrap_or(PNGS[PNGS.len() - 1]);
    let Some((w, src)) = decode(bytes) else {
        return vec![0; (size * size * 4) as usize];
    };
    debug_assert_eq!(w, src_size);
    if w == size {
        return src;
    }
    // Area-average downsample (premultiplied, so transparent edges don't darken).
    let mut out = Vec::with_capacity((size * size * 4) as usize);
    let scale = w as f32 / size as f32;
    for y in 0..size {
        for x in 0..size {
            let (x0, x1) = (
                (x as f32 * scale) as u32,
                (((x + 1) as f32 * scale).ceil() as u32).min(w),
            );
            let (y0, y1) = (
                (y as f32 * scale) as u32,
                (((y + 1) as f32 * scale).ceil() as u32).min(w),
            );
            let (mut r, mut g, mut b, mut a, mut n) = (0f32, 0f32, 0f32, 0f32, 0f32);
            for sy in y0..y1 {
                for sx in x0..x1 {
                    let i = ((sy * w + sx) * 4) as usize;
                    let al = src[i + 3] as f32 / 255.0;
                    r += src[i] as f32 * al;
                    g += src[i + 1] as f32 * al;
                    b += src[i + 2] as f32 * al;
                    a += al;
                    n += 1.0;
                }
            }
            let (r, g, b) = if a > 0.0 {
                (r / a, g / a, b / a)
            } else {
                (0.0, 0.0, 0.0)
            };
            out.extend_from_slice(&[r as u8, g as u8, b as u8, (a / n.max(1.0) * 255.0).round() as u8]);
        }
    }
    out
}

/// Encode a multi-size `.ico` (32-bit BMP entries) from the mark.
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
    fn every_size_decodes_including_downsampled_ones() {
        for s in [16, 20, 32, 40, 64, 96, 256] {
            let px = icon_rgba(s);
            assert_eq!(px.len(), (s * s * 4) as usize, "{s}");
            let c = (((s / 2) * s + s / 2) * 4) as usize;
            assert!(px[c + 3] > 200, "centre opaque at {s}");
        }
    }

    #[test]
    fn ico_header() {
        let ico = ico_file(&[16, 32]);
        assert_eq!(&ico[..6], &[0, 0, 1, 0, 2, 0]);
        assert_eq!(ico[6], 16);
    }
}
