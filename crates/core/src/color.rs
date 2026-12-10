use glam::Vec3;

/// sRGB components of `0xrrggbb`.
pub fn from_hex(color: u32) -> [f64; 3] {
    [16, 8, 0].map(|shift| f64::from((color >> shift) & 255) / 255.0)
}

/// sRGB components of `"#rrggbb"` or `"#rgb"`.
pub fn parse_hex(text: &str) -> Option<[f64; 3]> {
    let digits = text.strip_prefix('#')?;
    if !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let value = u32::from_str_radix(digits, 16).ok()?;
    match digits.len() {
        6 => Some(from_hex(value)),
        // Each digit stands for two.
        3 => Some([8, 4, 0].map(|shift| f64::from(((value >> shift) & 15) * 17) / 255.0)),
        _ => None,
    }
}

/// A CSS color as painting takes it, sRGB with alpha in `0..=1`: `#rgb`,
/// `#rgba`, `#rrggbb`, `#rrggbbaa`, `rgb()`, `rgba()`, `hsl()`, `hsla()` or
/// `transparent`. CSS names are not known.
pub fn parse_css(text: &str) -> Option<[f32; 4]> {
    let text = text.trim().to_ascii_lowercase();
    if text == "transparent" {
        return Some([0.0; 4]);
    }
    if let Some(digits) = text.strip_prefix('#') {
        if !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let wide = match digits.len() {
            3 | 4 => digits.chars().flat_map(|c| [c, c]).collect(),
            6 | 8 => digits.to_string(),
            _ => return None,
        };
        let mut channels = [1.0; 4];
        for (i, channel) in channels.iter_mut().enumerate().take(wide.len() / 2) {
            *channel = f32::from(u8::from_str_radix(&wide[2 * i..2 * i + 2], 16).ok()?) / 255.0;
        }
        return Some(channels);
    }
    let (name, rest) = text.split_once('(')?;
    let parts: Vec<&str> = rest
        .strip_suffix(')')?
        .split([',', ' ', '/'])
        .filter(|part| !part.is_empty())
        .collect();
    if !(3..=4).contains(&parts.len()) {
        return None;
    }
    // A number, or a percentage of `whole`.
    let number = |part: &str, whole: f32| -> Option<f32> {
        let value = match part.strip_suffix('%') {
            Some(percent) => percent.parse::<f32>().ok()? / 100.0 * whole,
            None => part.parse::<f32>().ok()?,
        };
        value.is_finite().then_some(value)
    };
    let alpha = match parts.get(3) {
        Some(part) => number(part, 1.0)?.clamp(0.0, 1.0),
        None => 1.0,
    };
    let [r, g, b] = match name {
        "rgb" | "rgba" => {
            let mut rgb = [0.0; 3];
            for (channel, part) in rgb.iter_mut().zip(&parts) {
                *channel = (number(part, 255.0)? / 255.0).clamp(0.0, 1.0);
            }
            rgb
        }
        "hsl" | "hsla" => {
            let hue = number(parts[0].trim_end_matches("deg"), 360.0)?.rem_euclid(360.0);
            let saturation = number(parts[1], 1.0)?.clamp(0.0, 1.0);
            let light = number(parts[2], 1.0)?.clamp(0.0, 1.0);
            let spread = saturation * light.min(1.0 - light);
            // The CSS definition: each channel is the same wave, shifted.
            [0.0, 8.0, 4.0].map(|shift| {
                let k = (shift + hue / 30.0) % 12.0;
                light - spread * (k - 3.0).min(9.0 - k).clamp(-1.0, 1.0)
            })
        }
        _ => return None,
    };
    Some([r, g, b, alpha])
}

/// Converts one sRGB channel to linear light.
pub fn srgb_to_linear(c: f32) -> f32 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

/// Converts one linear light channel to sRGB.
pub fn linear_to_srgb(c: f32) -> f32 {
    if c <= 0.0031308 {
        c * 12.92
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    }
}

/// Public APIs take sRGB colors (what CSS and color pickers use); lighting is
/// computed in linear space.
pub fn linear_from_srgb(r: f32, g: f32, b: f32) -> Vec3 {
    Vec3::new(srgb_to_linear(r), srgb_to_linear(g), srgb_to_linear(b))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_colors_are_read() {
        assert_eq!(parse_hex("#ff8000"), Some([1.0, 128.0 / 255.0, 0.0]));
        assert_eq!(parse_hex("#FfF"), Some([1.0; 3]));
        assert_eq!(parse_hex("#3a7"), Some(from_hex(0x33aa77)));
        for bad in [
            "red", "ff8000", "#ff80", "#gg0000", "#+f8000", "#", "#ff80001",
        ] {
            assert_eq!(parse_hex(bad), None, "{bad}");
        }
    }
}
