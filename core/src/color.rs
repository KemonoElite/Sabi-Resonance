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
        Self { r, g, b, a: u8::MAX }
    }

    /// Packed as Android's `0xAARRGGBB` colour int.
    pub const fn to_argb(self) -> i32 {
        i32::from_be_bytes([self.a, self.r, self.g, self.b])
    }

    /// Relative luminance, same formula as `ColorUtils.calculateLuminance`.
    pub fn luminance(self) -> f64 {
        fn linear(channel: u8) -> f64 {
            let c = f64::from(channel) / 255.0;
            if c <= 0.04045 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        }
        0.2126 * linear(self.r) + 0.7152 * linear(self.g) + 0.0722 * linear(self.b)
    }

    /// Light backgrounds need dark status-bar icons.
    pub fn is_light(self) -> bool {
        self.luminance() > 0.5
    }
}

/// Parses `#rgb`, `#rrggbb`, `#rrggbbaa`, `rgb(…)` and `rgba(…)`.
pub fn parse(input: &str) -> Option<Rgba> {
    let s = input.trim().to_ascii_lowercase();
    match s.strip_prefix('#') {
        Some(hex) => parse_hex(hex),
        None => parse_rgb_function(&s),
    }
}

fn parse_hex(hex: &str) -> Option<Rgba> {
    let digits = |i: usize, len: usize| u8::from_str_radix(hex.get(i..i + len)?, 16).ok();
    let nibble = |i| digits(i, 1).map(|n| n * 17);
    let byte = |i| digits(i, 2);
    match hex.len() {
        3 => Some(Rgba::opaque(nibble(0)?, nibble(1)?, nibble(2)?)),
        6 => Some(Rgba::opaque(byte(0)?, byte(2)?, byte(4)?)),
        8 => Some(Rgba { r: byte(0)?, g: byte(2)?, b: byte(4)?, a: byte(6)? }),
        _ => None,
    }
}

fn parse_rgb_function(css: &str) -> Option<Rgba> {
    let inner = css.strip_prefix("rgba(").or_else(|| css.strip_prefix("rgb("))?.strip_suffix(')')?;
    let parts: Vec<&str> = inner.split([',', '/', ' ']).filter(|p| !p.is_empty()).collect();
    match parts.as_slice() {
        [r, g, b] => Some(Rgba::opaque(channel(r)?, channel(g)?, channel(b)?)),
        [r, g, b, a] => Some(Rgba { r: channel(r)?, g: channel(g)?, b: channel(b)?, a: alpha(a)? }),
        _ => None,
    }
}

fn channel(p: &str) -> Option<u8> {
    p.parse().ok().map(|v: f64| to_u8(v.clamp(0.0, 255.0)))
}

/// `0.5` or `50%`.
fn alpha(p: &str) -> Option<u8> {
    let v: f64 = match p.strip_suffix('%') {
        Some(pct) => pct.parse::<f64>().ok()? / 100.0,
        None => p.parse().ok()?,
    };
    Some(to_u8(v.clamp(0.0, 1.0) * 255.0))
}

#[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "callers clamp to 0..=255 first")]
fn to_u8(v: f64) -> u8 {
    v.round() as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_css_colours() {
        assert_eq!(parse("#FFFFFF"), Some(Rgba::opaque(255, 255, 255)));
        assert_eq!(parse("#242526"), Some(Rgba::opaque(0x24, 0x25, 0x26)));
        assert_eq!(parse("#fff"), parse("#ffffff"));
        assert_eq!(parse("#11223344"), Some(Rgba { r: 0x11, g: 0x22, b: 0x33, a: 0x44 }));
        assert_eq!(parse("rgb(24, 119, 242)"), Some(Rgba::opaque(24, 119, 242)));
        assert_eq!(parse("rgba(0,0,0,0.5)").unwrap().a, 128);
        assert_eq!(parse("rgb(0 0 0 / 50%)").unwrap().a, 128);
        assert_eq!(parse("rgb(300, -5, 0)"), Some(Rgba::opaque(255, 0, 0)));
    }

    #[test]
    fn rejects_non_colours() {
        assert_eq!(parse("null"), None);
        assert_eq!(parse("#12345"), None);
        assert_eq!(parse("#ggg"), None);
        assert_eq!(parse("rgb(1, 2)"), None);
    }

    #[test]
    fn argb_and_lightness() {
        assert_eq!(parse("#1877f2").unwrap().to_argb(), i32::from_be_bytes([0xFF, 0x18, 0x77, 0xF2]));
        assert!(parse("#ffffff").unwrap().is_light());
        assert!(!parse("#242526").unwrap().is_light());
    }
}
