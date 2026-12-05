// Copyright 2026 KemonoElite
// SPDX-License-Identifier: GPL-3.0-only

//! Parsing the page's `<meta name="theme-color">` for the system bars.

/// An sRGB colour with alpha.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Rgba {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Rgba {
    pub const fn opaque(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b, a: 255 }
    }

    /// Packed as Android's `0xAARRGGBB` colour int.
    #[allow(clippy::cast_possible_wrap, reason = "Android colour ints are signed")]
    pub fn to_argb(self) -> i32 {
        u32::from_be_bytes([self.a, self.r, self.g, self.b]) as i32
    }

    /// Relative luminance, same formula as `ColorUtils.calculateLuminance`.
    pub fn luminance(self) -> f64 {
        fn lin(c: u8) -> f64 {
            let c = f64::from(c) / 255.0;
            if c <= 0.040_45 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        }
        0.2126 * lin(self.r) + 0.7152 * lin(self.g) + 0.0722 * lin(self.b)
    }

    /// Light backgrounds need dark status-bar icons.
    pub fn is_light(self) -> bool {
        self.luminance() > 0.5
    }
}

/// A value already clamped to `0.0..=255.0`, as a byte.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "clamped to 0..=255 first"
)]
fn to_byte(v: f64) -> u8 {
    v.clamp(0.0, 255.0).round() as u8
}

/// Parses `#rgb`, `#rrggbb`, `#rrggbbaa`, `rgb(…)` and `rgba(…)`.
pub fn parse(input: &str) -> Option<Rgba> {
    let css = input.trim().to_ascii_lowercase();
    if let Some(hex) = css.strip_prefix('#') {
        let nib = |i: usize| u8::from_str_radix(hex.get(i..=i)?, 16).ok();
        let byte = |i: usize| u8::from_str_radix(hex.get(i..i + 2)?, 16).ok();
        return match hex.len() {
            3 => Some(Rgba::opaque(nib(0)? * 17, nib(1)? * 17, nib(2)? * 17)),
            6 => Some(Rgba::opaque(byte(0)?, byte(2)?, byte(4)?)),
            8 => Some(Rgba {
                r: byte(0)?,
                g: byte(2)?,
                b: byte(4)?,
                a: byte(6)?,
            }),
            _ => None,
        };
    }
    let inner = css
        .strip_prefix("rgba(")
        .or_else(|| css.strip_prefix("rgb("))?
        .strip_suffix(')')?;
    let parts: Vec<&str> = inner
        .split([',', '/', ' '])
        .filter(|p| !p.is_empty())
        .collect();
    let chan = |p: &str| p.parse::<f64>().ok().map(to_byte);
    let alpha = |p: &str| {
        let v = match p.strip_suffix('%') {
            Some(pct) => pct.parse::<f64>().ok()? / 100.0,
            None => p.parse::<f64>().ok()?,
        };
        Some(to_byte(v.clamp(0.0, 1.0) * 255.0))
    };
    match parts.as_slice() {
        [r, g, b] => Some(Rgba::opaque(chan(r)?, chan(g)?, chan(b)?)),
        [r, g, b, a] => Some(Rgba {
            r: chan(r)?,
            g: chan(g)?,
            b: chan(b)?,
            a: alpha(a)?,
        }),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_css_colours() {
        assert_eq!(parse("#FFFFFF"), Some(Rgba::opaque(255, 255, 255)));
        assert_eq!(parse("#242526"), Some(Rgba::opaque(0x24, 0x25, 0x26)));
        assert_eq!(parse("#fff"), parse("#ffffff"));
        assert_eq!(parse("rgb(24, 119, 242)"), Some(Rgba::opaque(24, 119, 242)));
        assert_eq!(parse("rgba(0,0,0,0.5)").unwrap().a, 128);
        assert_eq!(parse("rgb(0 0 0 / 50%)").unwrap().a, 128);
        assert_eq!(parse("null"), None);
        assert_eq!(parse("#12345"), None);
    }

    #[test]
    #[allow(clippy::cast_sign_loss)]
    fn argb_and_lightness() {
        assert_eq!(parse("#1877f2").unwrap().to_argb() as u32, 0xFF18_77F2);
        assert!(parse("#ffffff").unwrap().is_light());
        assert!(!parse("#242526").unwrap().is_light());
    }
}
