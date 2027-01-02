//! Colours as the original counts with them (`SLColorUtils`, `SLMathUtils`): the same roundings, so every spot of the picker
//! gives the same colour.

pub fn red(colour: u32) -> u32 {
    colour >> 16 & 0xFF
}

pub fn green(colour: u32) -> u32 {
    colour >> 8 & 0xFF
}

pub fn blue(colour: u32) -> u32 {
    colour & 0xFF
}

/// `argb` with full alpha.
pub fn opaque(red: u32, green: u32, blue: u32) -> u32 {
    0xFF00_0000 | (red & 0xFF) << 16 | (green & 0xFF) << 8 | blue & 0xFF
}

/// `lerp` between two opaque colours.
pub fn lerp(alpha: f32, from: u32, to: u32) -> u32 {
    let mix = |from: u32, to: u32| {
        (from as i32 + (alpha * (to as i32 - from as i32) as f32).floor() as i32) as u32
    };
    opaque(mix(red(from), red(to)), mix(green(from), green(to)), mix(blue(from), blue(to)))
}

/// `wrapHue`: into 0 to 1, 1 itself becoming 0.
fn wrap_hue(hue: f32) -> f32 {
    let mut hue = hue % 1.0;
    if hue < 0.0 {
        hue += 1.0;
    }
    if hue >= 1.0 { 0.0 } else { hue }
}

/// `hsvToRgb`, opaque. It cuts the fraction off, it doesn't round.
pub fn from_hsv(hue: f32, saturation: f32, value: f32) -> u32 {
    let channel = |part: f32| ((part * 255.0) as i32).clamp(0, 255) as u32;
    let saturation = saturation.clamp(0.0, 1.0);
    let value = value.clamp(0.0, 1.0);
    if saturation <= 0.0 {
        let grey = channel(value);
        return opaque(grey, grey, grey);
    }
    let scaled = wrap_hue(hue) * 6.0;
    let sector = (scaled as i32).clamp(0, 5);
    let fraction = scaled - sector as f32;
    let base = value * (1.0 - saturation);
    let down = value * (1.0 - saturation * fraction);
    let up = value * (1.0 - saturation * (1.0 - fraction));
    let [red, green, blue] = match sector {
        0 => [value, up, base],
        1 => [down, value, base],
        2 => [base, value, up],
        3 => [base, down, value],
        4 => [up, base, value],
        _ => [value, base, down],
    };
    opaque(channel(red), channel(green), channel(blue))
}

/// `rgbToHsv`: hue, saturation and value.
pub fn to_hsv(rgb: u32) -> [f32; 3] {
    let [red, green, blue] = [red(rgb), green(rgb), blue(rgb)].map(|part| part as f32 / 255.0);
    let value = red.max(green.max(blue));
    let delta = value - red.min(green.min(blue));
    let mut hue = if delta == 0.0 {
        0.0
    } else if value == red {
        ((green - blue) / delta) % 6.0
    } else if value == green {
        (blue - red) / delta + 2.0
    } else {
        (red - green) / delta + 4.0
    };
    hue /= 6.0;
    if hue < 0.0 {
        hue += 1.0;
    }
    let saturation = if value == 0.0 { 0.0 } else { delta / value };
    [wrap_hue(hue), saturation.clamp(0.0, 1.0), value.clamp(0.0, 1.0)]
}

/// `rgbToHex`: `#RRGGBB`.
pub fn hex(rgb: u32) -> String {
    format!("#{:06X}", rgb & 0xFF_FFFF)
}

/// Where the digits 0 to 9 of other scripts begin, as Java's `Character.digit` knows them within its 16 bits.
const ZEROS: [u32; 36] = [
    0x0660, 0x06F0, 0x07C0, 0x0966, 0x09E6, 0x0A66, 0x0AE6, 0x0B66, 0x0BE6, 0x0C66, 0x0CE6, 0x0D66, 0x0DE6, 0x0E50, 0x0ED0,
    0x0F20, 0x1040, 0x1090, 0x17E0, 0x1810, 0x1946, 0x19D0, 0x1A80, 0x1A90, 0x1B50, 0x1BB0, 0x1C40, 0x1C50, 0xA620, 0xA8D0,
    0xA900, 0xA9D0, 0xA9F0, 0xAA50, 0xABF0, 0xFF10,
];

/// `Character.digit(c, 16)`: Java also counts wide letters and the digits of other scripts.
pub fn digit(c: char) -> Option<u32> {
    let code = c as u32;
    c.to_digit(16)
        .or_else(|| ZEROS.iter().find(|zero| (**zero..**zero + 10).contains(&code)).map(|zero| code - zero))
        .or_else(|| (0xFF21..=0xFF26).contains(&code).then(|| code - 0xFF21 + 10))
        .or_else(|| (0xFF41..=0xFF46).contains(&code).then(|| code - 0xFF41 + 10))
}

/// `sanitizeHex`: the first six digits in it, in capitals.
fn digits(text: &str) -> String {
    text.chars()
        .filter(|c| digit(*c).is_some())
        .take(6)
        .map(|c| match c as u32 {
            // A wide small letter becomes a wide capital.
            code @ 0xFF41..=0xFF46 => char::from_u32(code - 0x20).unwrap_or(c),
            _ => c.to_ascii_uppercase(),
        })
        .collect()
}

/// `sanitizeHexValue`: the same with `#` in front, or nothing at all.
pub fn tidy(text: &str) -> String {
    let digits = digits(text);
    if digits.is_empty() { digits } else { format!("#{digits}") }
}

/// `tryPraseToHex`: the colour when there are six digits.
pub fn parse(text: &str) -> Option<u32> {
    let digits = digits(text);
    (digits.chars().count() == 6).then(|| digits.chars().filter_map(digit).fold(0, |rgb, digit| rgb << 4 | digit))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hue_cuts_fractions_off() {
        assert_eq!(from_hsv(0.0, 1.0, 1.0), 0xFFFF_0000);
        assert_eq!(from_hsv(1.0, 1.0, 1.0), 0xFFFF_0000);
        assert_eq!(from_hsv(1.0 / 3.0, 1.0, 1.0), 0xFF00_FF00);
        assert_eq!(from_hsv(0.5, 1.0, 0.5), 0xFF00_7F7F);
        assert_eq!(from_hsv(0.3, 0.0, 0.999), 0xFFFE_FEFE);
    }

    #[test]
    fn a_colour_splits_into_hue_saturation_and_value() {
        assert_eq!(to_hsv(0xFF_FFFF), [0.0, 0.0, 1.0]);
        assert_eq!(to_hsv(0), [0.0, 0.0, 0.0]);
        assert_eq!(to_hsv(0x00_00FF), [4.0 / 6.0, 1.0, 1.0]);
        assert_eq!(to_hsv(0xFF_00FF)[0], (-1.0_f32 / 6.0) + 1.0);
    }

    #[test]
    fn text_becomes_a_colour_as_java_reads_it() {
        assert_eq!(tidy("  x#1a2b3c4d "), "#1A2B3C");
        assert_eq!(tidy("ghi"), "");
        assert_eq!(parse("#12345"), None);
        assert_eq!(parse("#A0b1C2"), Some(0xA0_B1C2));
        // Arabic digits and wide letters count too.
        assert_eq!(parse("\u{0661}\u{0662}\u{FF21}\u{FF42}00"), Some(0x12_AB00));
        assert_eq!(hex(0x0100_0A0B), "#000A0B");
    }

    #[test]
    fn a_mix_rounds_down() {
        assert_eq!(lerp(0.5, 0xFF00_0000, 0xFFFF_FFFF), 0xFF7F_7F7F);
        assert_eq!(lerp(0.5, 0xFFFF_FFFF, 0xFF00_0000), 0xFF7F_7F7F);
        assert_eq!(lerp(1.0, 0xFFFF_FFFF, 0xFFFF_0000), 0xFFFF_0000);
    }
}
