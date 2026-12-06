//! Colour types and maths. All operations are allocation-free.

use serde::{Deserialize, Serialize};
use std::fmt;
use std::str::FromStr;

/// An 8-bit-per-channel RGB colour. Serialised as `"#rrggbb"`.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Default)]
#[repr(C)]
pub struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Rgb {
    pub const BLACK: Rgb = Rgb::new(0, 0, 0);
    pub const WHITE: Rgb = Rgb::new(255, 255, 255);
    /// EmberSync brand colours.
    pub const EMBER_CYAN: Rgb = Rgb::new(0x00, 0xE5, 0xFF);
    pub const EMBER_PURPLE: Rgb = Rgb::new(0x8B, 0x5C, 0xFF);
    pub const EMBER_MAGENTA: Rgb = Rgb::new(0xFF, 0x2D, 0xA6);

    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }

    /// Scale by `f` in `0.0..=1.0`.
    #[inline]
    pub fn scale(self, f: f32) -> Self {
        let f = f.clamp(0.0, 1.0);
        Self::new(
            (self.r as f32 * f + 0.5) as u8,
            (self.g as f32 * f + 0.5) as u8,
            (self.b as f32 * f + 0.5) as u8,
        )
    }

    /// Integer brightness scaling (0..=255), used on the hot path of the engine.
    #[inline]
    pub fn scale_u8(self, f: u8) -> Self {
        let m = |c: u8| ((c as u16 * f as u16 + 127) / 255) as u8;
        Self::new(m(self.r), m(self.g), m(self.b))
    }

    /// Linear interpolation between two colours, `t` in `0.0..=1.0`.
    #[inline]
    pub fn lerp(self, other: Rgb, t: f32) -> Self {
        let t = t.clamp(0.0, 1.0);
        let l = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * t + 0.5) as u8;
        Self::new(l(self.r, other.r), l(self.g, other.g), l(self.b, other.b))
    }

    /// Additive blend, saturating.
    #[inline]
    pub fn saturating_add(self, o: Rgb) -> Self {
        Self::new(
            self.r.saturating_add(o.r),
            self.g.saturating_add(o.g),
            self.b.saturating_add(o.b),
        )
    }

    /// HSV to RGB. `h` in degrees (any value, wrapped), `s`/`v` in `0.0..=1.0`.
    #[inline]
    pub fn from_hsv(h: f32, s: f32, v: f32) -> Self {
        let h = h.rem_euclid(360.0) / 60.0;
        let s = s.clamp(0.0, 1.0);
        let v = v.clamp(0.0, 1.0);
        let i = h as u32; // 0..=5
        let f = h - i as f32;
        let p = v * (1.0 - s);
        let q = v * (1.0 - s * f);
        let t = v * (1.0 - s * (1.0 - f));
        let (r, g, b) = match i {
            0 => (v, t, p),
            1 => (q, v, p),
            2 => (p, v, t),
            3 => (p, q, v),
            4 => (t, p, v),
            _ => (v, p, q),
        };
        Self::new(
            (r * 255.0 + 0.5) as u8,
            (g * 255.0 + 0.5) as u8,
            (b * 255.0 + 0.5) as u8,
        )
    }

    /// RGB to HSV (h in degrees, s/v in 0..=1).
    pub fn to_hsv(self) -> (f32, f32, f32) {
        let r = self.r as f32 / 255.0;
        let g = self.g as f32 / 255.0;
        let b = self.b as f32 / 255.0;
        let max = r.max(g).max(b);
        let min = r.min(g).min(b);
        let d = max - min;
        let h = if d == 0.0 {
            0.0
        } else if max == r {
            60.0 * ((g - b) / d).rem_euclid(6.0)
        } else if max == g {
            60.0 * ((b - r) / d + 2.0)
        } else {
            60.0 * ((r - g) / d + 4.0)
        };
        let s = if max == 0.0 { 0.0 } else { d / max };
        (h, s, max)
    }

    pub fn to_hex(self) -> String {
        format!("#{:02x}{:02x}{:02x}", self.r, self.g, self.b)
    }

    /// Relative luminance (sRGB, WCAG 2.x definition), used by the theme validator.
    pub fn luminance(self) -> f32 {
        let c = |v: u8| {
            let v = v as f32 / 255.0;
            if v <= 0.03928 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * c(self.r) + 0.7152 * c(self.g) + 0.0722 * c(self.b)
    }

    /// WCAG contrast ratio between two colours (1.0 ..= 21.0).
    pub fn contrast_ratio(self, other: Rgb) -> f32 {
        let (a, b) = (self.luminance(), other.luminance());
        let (hi, lo) = if a > b { (a, b) } else { (b, a) };
        (hi + 0.05) / (lo + 0.05)
    }
}

impl fmt::Debug for Rgb {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "#{:02x}{:02x}{:02x}", self.r, self.g, self.b)
    }
}

impl fmt::Display for Rgb {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(self, f)
    }
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
#[error("invalid colour '{0}': expected #rrggbb")]
pub struct ParseColorError(pub String);

impl FromStr for Rgb {
    type Err = ParseColorError;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let err = || ParseColorError(s.chars().take(16).collect());
        let hex = s.strip_prefix('#').ok_or_else(err)?;
        if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(err());
        }
        let p = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).map_err(|_| err());
        Ok(Rgb::new(p(0)?, p(2)?, p(4)?))
    }
}

impl Serialize for Rgb {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.to_hex())
    }
}

impl<'de> Deserialize<'de> for Rgb {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = <std::borrow::Cow<'de, str>>::deserialize(d)?;
        s.parse().map_err(serde::de::Error::custom)
    }
}

/// Sample a multi-stop palette at `t` (wrapping when `cyclic`).
pub fn sample_palette(stops: &[Rgb], t: f32, cyclic: bool) -> Rgb {
    match stops.len() {
        0 => Rgb::BLACK,
        1 => stops[0],
        n => {
            let segs = if cyclic { n } else { n - 1 };
            let t = if cyclic {
                t.rem_euclid(1.0)
            } else {
                t.clamp(0.0, 1.0)
            };
            let x = t * segs as f32;
            let i = (x as usize).min(segs - 1);
            let a = stops[i];
            let b = stops[(i + 1) % n];
            a.lerp(b, x - i as f32)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_roundtrip() {
        let c: Rgb = "#00e5ff".parse().unwrap();
        assert_eq!(c, Rgb::EMBER_CYAN);
        assert_eq!(c.to_hex(), "#00e5ff");
        assert!("00e5ff".parse::<Rgb>().is_err());
        assert!("#00e5f".parse::<Rgb>().is_err());
        assert!("#zze5ff".parse::<Rgb>().is_err());
    }

    #[test]
    fn hsv_primary_colours() {
        assert_eq!(Rgb::from_hsv(0.0, 1.0, 1.0), Rgb::new(255, 0, 0));
        assert_eq!(Rgb::from_hsv(120.0, 1.0, 1.0), Rgb::new(0, 255, 0));
        assert_eq!(Rgb::from_hsv(240.0, 1.0, 1.0), Rgb::new(0, 0, 255));
        assert_eq!(Rgb::from_hsv(360.0, 1.0, 1.0), Rgb::new(255, 0, 0));
        assert_eq!(Rgb::from_hsv(-120.0, 1.0, 1.0), Rgb::new(0, 0, 255));
    }

    #[test]
    fn hsv_roundtrip() {
        for c in [
            Rgb::EMBER_CYAN,
            Rgb::EMBER_PURPLE,
            Rgb::EMBER_MAGENTA,
            Rgb::new(12, 200, 99),
        ] {
            let (h, s, v) = c.to_hsv();
            let back = Rgb::from_hsv(h, s, v);
            assert!((back.r as i16 - c.r as i16).abs() <= 1, "{c:?} -> {back:?}");
            assert!((back.g as i16 - c.g as i16).abs() <= 1);
            assert!((back.b as i16 - c.b as i16).abs() <= 1);
        }
    }

    #[test]
    fn scale_and_lerp() {
        assert_eq!(Rgb::WHITE.scale(0.0), Rgb::BLACK);
        assert_eq!(Rgb::WHITE.scale_u8(255), Rgb::WHITE);
        assert_eq!(Rgb::WHITE.scale_u8(0), Rgb::BLACK);
        assert_eq!(Rgb::BLACK.lerp(Rgb::WHITE, 0.5), Rgb::new(128, 128, 128));
    }

    #[test]
    fn contrast() {
        assert!((Rgb::BLACK.contrast_ratio(Rgb::WHITE) - 21.0).abs() < 0.01);
        assert!((Rgb::WHITE.contrast_ratio(Rgb::WHITE) - 1.0).abs() < 0.01);
    }

    #[test]
    fn palette_sampling() {
        let p = [Rgb::new(255, 0, 0), Rgb::new(0, 0, 255)];
        assert_eq!(sample_palette(&p, 0.0, false), p[0]);
        assert_eq!(sample_palette(&p, 1.0, false), p[1]);
        assert_eq!(sample_palette(&p, 0.0, true), p[0]);
        assert_eq!(sample_palette(&p, 0.5, true), p[1]);
        assert_eq!(sample_palette(&[], 0.3, true), Rgb::BLACK);
    }

    #[test]
    fn serde_as_hex() {
        let json = serde_json::to_string(&Rgb::EMBER_MAGENTA).unwrap();
        assert_eq!(json, "\"#ff2da6\"");
        let back: Rgb = serde_json::from_str(&json).unwrap();
        assert_eq!(back, Rgb::EMBER_MAGENTA);
    }
}
