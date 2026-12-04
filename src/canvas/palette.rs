use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct RgbaColor {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl RgbaColor {
    pub const TRANSPARENT: Self = Self {
        r: 0,
        g: 0,
        b: 0,
        a: 0,
    };
    pub const BLACK: Self = Self {
        r: 0,
        g: 0,
        b: 0,
        a: 255,
    };
    pub const WHITE: Self = Self {
        r: 255,
        g: 255,
        b: 255,
        a: 255,
    };

    pub const fn new(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b, a: 255 }
    }

    pub fn to_hex(&self) -> String {
        if self.a == 255 {
            format!("#{:02X}{:02X}{:02X}", self.r, self.g, self.b)
        } else {
            format!("#{:02X}{:02X}{:02X}{:02X}", self.r, self.g, self.b, self.a)
        }
    }
}

pub fn parse_hex_color(input: &str) -> Result<RgbaColor, String> {
    let trimmed = input.trim();
    if trimmed.eq_ignore_ascii_case("transparent") {
        return Ok(RgbaColor::TRANSPARENT);
    }

    let hex = trimmed.strip_prefix('#').unwrap_or(trimmed);
    if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(format!("Invalid hex color: '{}'", input));
    }

    match hex.len() {
        6 => {
            let r = u8::from_str_radix(&hex[0..2], 16)
                .map_err(|_| format!("Invalid hex color: '{}'", input))?;
            let g = u8::from_str_radix(&hex[2..4], 16)
                .map_err(|_| format!("Invalid hex color: '{}'", input))?;
            let b = u8::from_str_radix(&hex[4..6], 16)
                .map_err(|_| format!("Invalid hex color: '{}'", input))?;
            Ok(RgbaColor::new(r, g, b, 255))
        }
        8 => {
            let r = u8::from_str_radix(&hex[0..2], 16)
                .map_err(|_| format!("Invalid hex color: '{}'", input))?;
            let g = u8::from_str_radix(&hex[2..4], 16)
                .map_err(|_| format!("Invalid hex color: '{}'", input))?;
            let b = u8::from_str_radix(&hex[4..6], 16)
                .map_err(|_| format!("Invalid hex color: '{}'", input))?;
            let a = u8::from_str_radix(&hex[6..8], 16)
                .map_err(|_| format!("Invalid hex color: '{}'", input))?;
            Ok(RgbaColor::new(r, g, b, a))
        }
        3 => {
            let r = u8::from_str_radix(&hex[0..1], 16)
                .map_err(|_| format!("Invalid hex color: '{}'", input))?;
            let g = u8::from_str_radix(&hex[1..2], 16)
                .map_err(|_| format!("Invalid hex color: '{}'", input))?;
            let b = u8::from_str_radix(&hex[2..3], 16)
                .map_err(|_| format!("Invalid hex color: '{}'", input))?;
            Ok(RgbaColor::new(r * 17, g * 17, b * 17, 255))
        }
        4 => {
            let r = u8::from_str_radix(&hex[0..1], 16)
                .map_err(|_| format!("Invalid hex color: '{}'", input))?;
            let g = u8::from_str_radix(&hex[1..2], 16)
                .map_err(|_| format!("Invalid hex color: '{}'", input))?;
            let b = u8::from_str_radix(&hex[2..3], 16)
                .map_err(|_| format!("Invalid hex color: '{}'", input))?;
            let a = u8::from_str_radix(&hex[3..4], 16)
                .map_err(|_| format!("Invalid hex color: '{}'", input))?;
            Ok(RgbaColor::new(r * 17, g * 17, b * 17, a * 17))
        }
        _ => Err(format!("Invalid hex color: '{}'", input)),
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Palette {
    pub colors: Vec<RgbaColor>,
}

impl Default for Palette {
    fn default() -> Self {
        Self {
            colors: vec![
                RgbaColor::rgb(0x00, 0x00, 0x00),
                RgbaColor::rgb(0x2B, 0x2D, 0x42),
                RgbaColor::rgb(0x5F, 0x57, 0x4F),
                RgbaColor::rgb(0xC2, 0xC3, 0xC7),
                RgbaColor::rgb(0xFF, 0xFF, 0xFF),
                RgbaColor::rgb(0xFF, 0x00, 0x4D),
                RgbaColor::rgb(0xAB, 0x52, 0x36),
                RgbaColor::rgb(0xFF, 0xA3, 0x00),
                RgbaColor::rgb(0xFF, 0xEC, 0x27),
                RgbaColor::rgb(0x00, 0xE4, 0x36),
                RgbaColor::rgb(0x00, 0x87, 0x51),
                RgbaColor::rgb(0x29, 0xAD, 0xFF),
                RgbaColor::rgb(0x1D, 0x2B, 0x53),
                RgbaColor::rgb(0x7E, 0x25, 0x53),
                RgbaColor::rgb(0x83, 0x76, 0x9C),
                RgbaColor::rgb(0xFF, 0x77, 0xA8),
            ],
        }
    }
}

impl Palette {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_palette(&mut self, colors: Vec<RgbaColor>) -> Result<(), String> {
        if colors.is_empty() {
            return Err("Palette cannot be empty".to_string());
        }
        self.colors = colors;
        Ok(())
    }

    pub fn add_color(&mut self, color: RgbaColor) {
        if !self.colors.contains(&color) {
            self.colors.push(color);
        }
    }

    pub fn remove_color(&mut self, idx: usize) -> Result<(), String> {
        if self.colors.len() <= 1 {
            return Err("Palette cannot be empty".to_string());
        }
        if idx >= self.colors.len() {
            return Err(format!("Palette index {} out of range", idx));
        }
        self.colors.remove(idx);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_parsing_and_formatting() {
        assert_eq!(parse_hex_color("transparent").unwrap(), RgbaColor::TRANSPARENT);
        assert_eq!(parse_hex_color(" Transparent ").unwrap(), RgbaColor::TRANSPARENT);
        assert_eq!(parse_hex_color("#ff004d").unwrap(), RgbaColor::rgb(255, 0, 77));
        assert_eq!(parse_hex_color("00ff0080").unwrap(), RgbaColor::new(0, 255, 0, 128));
        assert_eq!(parse_hex_color("#abc").unwrap(), RgbaColor::rgb(0xAA, 0xBB, 0xCC));
        assert_eq!(parse_hex_color("#1234").unwrap(), RgbaColor::new(0x11, 0x22, 0x33, 0x44));
        assert!(parse_hex_color("#12345").is_err());
        assert!(parse_hex_color("#GGGGGG").is_err());

        assert_eq!(RgbaColor::rgb(255, 0, 77).to_hex(), "#FF004D");
        assert_eq!(RgbaColor::new(0, 255, 0, 128).to_hex(), "#00FF0080");
    }

    #[test]
    fn palette_rejects_empty() {
        let mut p = Palette::default();
        assert_eq!(p.colors.len(), 16);
        assert!(p.set_palette(vec![]).is_err());
        p.set_palette(vec![RgbaColor::BLACK]).unwrap();
        assert!(p.remove_color(0).is_err());
    }
}
