//! Layer blend modes: the separable and non-separable modes of the W3C
//! Compositing and Blending spec, plus Addition, Subtract and Divide
//! (as in Aseprite).
//!
//! A layer's color is first mixed with what is under it,
//! `Cs' = (1 - ab) * Cs + ab * B(Cb, Cs)`, then composited source-over.

use serde::{Deserialize, Serialize};

use super::layer::blend_over;
use super::palette::RgbaColor;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BlendMode {
    #[default]
    Normal,
    Multiply,
    Screen,
    Overlay,
    Darken,
    Lighten,
    ColorDodge,
    ColorBurn,
    HardLight,
    SoftLight,
    Difference,
    Exclusion,
    Hue,
    Saturation,
    Color,
    Luminosity,
    Addition,
    Subtract,
    Divide,
}

impl BlendMode {
    pub const ALL: [BlendMode; 19] = [
        BlendMode::Normal,
        BlendMode::Multiply,
        BlendMode::Screen,
        BlendMode::Overlay,
        BlendMode::Darken,
        BlendMode::Lighten,
        BlendMode::ColorDodge,
        BlendMode::ColorBurn,
        BlendMode::HardLight,
        BlendMode::SoftLight,
        BlendMode::Difference,
        BlendMode::Exclusion,
        BlendMode::Hue,
        BlendMode::Saturation,
        BlendMode::Color,
        BlendMode::Luminosity,
        BlendMode::Addition,
        BlendMode::Subtract,
        BlendMode::Divide,
    ];

    pub fn is_normal(&self) -> bool {
        *self == BlendMode::Normal
    }

    /// Display name, e.g. "Color Dodge".
    pub fn label(self) -> &'static str {
        match self {
            BlendMode::Normal => "Normal",
            BlendMode::Multiply => "Multiply",
            BlendMode::Screen => "Screen",
            BlendMode::Overlay => "Overlay",
            BlendMode::Darken => "Darken",
            BlendMode::Lighten => "Lighten",
            BlendMode::ColorDodge => "Color Dodge",
            BlendMode::ColorBurn => "Color Burn",
            BlendMode::HardLight => "Hard Light",
            BlendMode::SoftLight => "Soft Light",
            BlendMode::Difference => "Difference",
            BlendMode::Exclusion => "Exclusion",
            BlendMode::Hue => "Hue",
            BlendMode::Saturation => "Saturation",
            BlendMode::Color => "Color",
            BlendMode::Luminosity => "Luminosity",
            BlendMode::Addition => "Addition",
            BlendMode::Subtract => "Subtract",
            BlendMode::Divide => "Divide",
        }
    }

    /// Short tag for narrow UI, e.g. "Mul".
    pub fn short(self) -> &'static str {
        match self {
            BlendMode::Normal => "Nrm",
            BlendMode::Multiply => "Mul",
            BlendMode::Screen => "Scr",
            BlendMode::Overlay => "Ovr",
            BlendMode::Darken => "Drk",
            BlendMode::Lighten => "Lgt",
            BlendMode::ColorDodge => "Ddg",
            BlendMode::ColorBurn => "Brn",
            BlendMode::HardLight => "HdL",
            BlendMode::SoftLight => "SfL",
            BlendMode::Difference => "Dif",
            BlendMode::Exclusion => "Exc",
            BlendMode::Hue => "Hue",
            BlendMode::Saturation => "Sat",
            BlendMode::Color => "Clr",
            BlendMode::Luminosity => "Lum",
            BlendMode::Addition => "Add",
            BlendMode::Subtract => "Sub",
            BlendMode::Divide => "Div",
        }
    }

    /// snake_case id used in project files and MCP, e.g. "color_dodge".
    pub fn id(self) -> &'static str {
        match self {
            BlendMode::Normal => "normal",
            BlendMode::Multiply => "multiply",
            BlendMode::Screen => "screen",
            BlendMode::Overlay => "overlay",
            BlendMode::Darken => "darken",
            BlendMode::Lighten => "lighten",
            BlendMode::ColorDodge => "color_dodge",
            BlendMode::ColorBurn => "color_burn",
            BlendMode::HardLight => "hard_light",
            BlendMode::SoftLight => "soft_light",
            BlendMode::Difference => "difference",
            BlendMode::Exclusion => "exclusion",
            BlendMode::Hue => "hue",
            BlendMode::Saturation => "saturation",
            BlendMode::Color => "color",
            BlendMode::Luminosity => "luminosity",
            BlendMode::Addition => "addition",
            BlendMode::Subtract => "subtract",
            BlendMode::Divide => "divide",
        }
    }

    /// Accepts ids ("color_dodge"), labels ("Color Dodge") and common shorthands.
    pub fn parse(s: &str) -> Option<Self> {
        let key: String = s
            .trim()
            .chars()
            .filter(|c| !matches!(c, ' ' | '_' | '-'))
            .map(|c| c.to_ascii_lowercase())
            .collect();
        match key.as_str() {
            "add" => return Some(BlendMode::Addition),
            "sub" | "subtraction" => return Some(BlendMode::Subtract),
            "div" => return Some(BlendMode::Divide),
            "sat" => return Some(BlendMode::Saturation),
            "lum" => return Some(BlendMode::Luminosity),
            _ => {}
        }
        Self::ALL.into_iter().find(|m| m.id().replace('_', "") == key)
    }

    /// Aseprite layer blend mode id; None for unknown/future ids.
    pub fn from_aseprite(id: u16) -> Option<Self> {
        Some(match id {
            0 => BlendMode::Normal,
            1 => BlendMode::Multiply,
            2 => BlendMode::Screen,
            3 => BlendMode::Overlay,
            4 => BlendMode::Darken,
            5 => BlendMode::Lighten,
            6 => BlendMode::ColorDodge,
            7 => BlendMode::ColorBurn,
            8 => BlendMode::HardLight,
            9 => BlendMode::SoftLight,
            10 => BlendMode::Difference,
            11 => BlendMode::Exclusion,
            12 => BlendMode::Hue,
            13 => BlendMode::Saturation,
            14 => BlendMode::Color,
            15 => BlendMode::Luminosity,
            16 => BlendMode::Addition,
            17 => BlendMode::Subtract,
            18 => BlendMode::Divide,
            _ => return None,
        })
    }

    /// Pixelorama layer blend mode id (format 4 and later); None for modes Pivxel lacks.
    pub fn from_pixelorama(id: i64) -> Option<Self> {
        Some(match id {
            0 => BlendMode::Normal,
            2 => BlendMode::Darken,
            3 => BlendMode::Multiply,
            4 => BlendMode::ColorBurn,
            6 => BlendMode::Lighten,
            7 => BlendMode::Screen,
            8 => BlendMode::ColorDodge,
            9 => BlendMode::Addition,
            10 => BlendMode::Overlay,
            11 => BlendMode::SoftLight,
            12 => BlendMode::HardLight,
            13 => BlendMode::Difference,
            14 => BlendMode::Exclusion,
            15 => BlendMode::Subtract,
            16 => BlendMode::Divide,
            17 => BlendMode::Hue,
            18 => BlendMode::Saturation,
            19 => BlendMode::Color,
            20 => BlendMode::Luminosity,
            _ => return None,
        })
    }

    /// Next mode in the list (wraps), or the previous one when `back`.
    pub fn cycle(self, back: bool) -> Self {
        let n = Self::ALL.len();
        let i = Self::ALL.iter().position(|m| *m == self).unwrap_or(0);
        Self::ALL[if back { (i + n - 1) % n } else { (i + 1) % n }]
    }
}

impl super::StudioState {
    /// Set a layer's opacity on every frame as one undo step. No-op if unchanged.
    pub fn apply_set_layer_opacity(&mut self, idx: usize, opacity: u8) -> Result<(), String> {
        let unchanged = self.doc.frames.iter().all(|frame| {
            frame.layers.get(idx).is_some_and(|layer| layer.opacity == opacity)
        });
        if unchanged {
            return Ok(());
        }
        let snapshot = self.doc.clone();
        self.doc.set_layer_opacity(idx, opacity)?;
        self.history.push(snapshot);
        self.revision += 1;
        Ok(())
    }

    /// Set a layer's blend mode as one undo step. No-op if unchanged.
    pub fn apply_set_layer_blend(&mut self, idx: usize, mode: BlendMode) -> Result<(), String> {
        let current = self.doc.frames[0].layers.get(idx).map(|l| l.blend);
        if current == Some(mode) {
            return Ok(());
        }
        let snapshot = self.doc.clone();
        self.doc.set_layer_blend(idx, mode)?;
        self.history.push(snapshot);
        self.revision += 1;
        Ok(())
    }
}

/// B(cb, cs) for one channel, both in 0..=1.
pub fn blend_channel(mode: BlendMode, cb: f32, cs: f32) -> f32 {
    fn hard_light(cb: f32, cs: f32) -> f32 {
        if cs <= 0.5 {
            cb * 2.0 * cs
        } else {
            let s = 2.0 * cs - 1.0;
            cb + s - cb * s
        }
    }
    match mode {
        BlendMode::Normal => cs,
        BlendMode::Multiply => cb * cs,
        BlendMode::Screen => cb + cs - cb * cs,
        BlendMode::Overlay => hard_light(cs, cb),
        BlendMode::Darken => cb.min(cs),
        BlendMode::Lighten => cb.max(cs),
        BlendMode::ColorDodge => {
            if cb <= 0.0 {
                0.0
            } else if cs >= 1.0 {
                1.0
            } else {
                (cb / (1.0 - cs)).min(1.0)
            }
        }
        BlendMode::ColorBurn => {
            if cb >= 1.0 {
                1.0
            } else if cs <= 0.0 {
                0.0
            } else {
                1.0 - ((1.0 - cb) / cs).min(1.0)
            }
        }
        BlendMode::HardLight => hard_light(cb, cs),
        BlendMode::SoftLight => {
            if cs <= 0.5 {
                cb - (1.0 - 2.0 * cs) * cb * (1.0 - cb)
            } else {
                let d = if cb <= 0.25 { ((16.0 * cb - 12.0) * cb + 4.0) * cb } else { cb.sqrt() };
                cb + (2.0 * cs - 1.0) * (d - cb)
            }
        }
        BlendMode::Difference => (cb - cs).abs(),
        BlendMode::Exclusion => cb + cs - 2.0 * cb * cs,
        BlendMode::Addition => (cb + cs).min(1.0),
        BlendMode::Subtract => (cb - cs).max(0.0),
        BlendMode::Divide => {
            if cb <= 0.0 {
                0.0
            } else if cs <= 0.0 || cb >= cs {
                1.0
            } else {
                (cb / cs).clamp(0.0, 1.0)
            }
        }
        // Non-separable modes operate on all three channels in `blend_rgb`.
        BlendMode::Hue | BlendMode::Saturation | BlendMode::Color | BlendMode::Luminosity => cs,
    }
}

fn lum(c: [f32; 3]) -> f32 {
    0.3 * c[0] + 0.59 * c[1] + 0.11 * c[2]
}

fn sat(c: [f32; 3]) -> f32 {
    c[0].max(c[1]).max(c[2]) - c[0].min(c[1]).min(c[2])
}

fn clip_color(mut c: [f32; 3]) -> [f32; 3] {
    let l = lum(c);
    let n = c[0].min(c[1]).min(c[2]);
    let x = c[0].max(c[1]).max(c[2]);
    if n < 0.0 && (l - n).abs() > 1e-6 {
        for ch in &mut c {
            *ch = l + ((*ch - l) * l) / (l - n);
        }
    }
    if x > 1.0 && (x - l).abs() > 1e-6 {
        for ch in &mut c {
            *ch = l + ((*ch - l) * (1.0 - l)) / (x - l);
        }
    }
    c
}

fn set_lum(c: [f32; 3], l: f32) -> [f32; 3] {
    let d = l - lum(c);
    clip_color([c[0] + d, c[1] + d, c[2] + d])
}

fn set_sat(mut c: [f32; 3], s: f32) -> [f32; 3] {
    let mut order = [0usize, 1, 2];
    order.sort_by(|&a, &b| c[a].total_cmp(&c[b]));
    let (cmin, cmid, cmax) = (order[0], order[1], order[2]);
    if c[cmax] > c[cmin] {
        c[cmid] = ((c[cmid] - c[cmin]) * s) / (c[cmax] - c[cmin]);
        c[cmax] = s;
    } else {
        c[cmid] = 0.0;
        c[cmax] = 0.0;
    }
    c[cmin] = 0.0;
    c
}

/// B(cb, cs) for an RGB triplet with each channel in 0..=1.
pub fn blend_rgb(mode: BlendMode, cb: [f32; 3], cs: [f32; 3]) -> [f32; 3] {
    match mode {
        BlendMode::Hue => set_lum(set_sat(cs, sat(cb)), lum(cb)),
        BlendMode::Saturation => set_lum(set_sat(cb, sat(cs)), lum(cb)),
        BlendMode::Color => set_lum(cs, lum(cb)),
        BlendMode::Luminosity => set_lum(cb, lum(cs)),
        _ => [
            blend_channel(mode, cb[0], cs[0]),
            blend_channel(mode, cb[1], cs[1]),
            blend_channel(mode, cb[2], cs[2]),
        ],
    }
}

/// Composite `src` onto `dst` (straight RGBA) with a blend mode. Normal is
/// plain source-over; the other modes only affect where `dst` has alpha.
pub fn blend_pixel(dst: RgbaColor, src: RgbaColor, mode: BlendMode) -> RgbaColor {
    if mode == BlendMode::Normal || src.a == 0 || dst.a == 0 {
        return blend_over(dst, src);
    }
    let ab = dst.a as f32 / 255.0;
    let cb = [dst.r as f32 / 255.0, dst.g as f32 / 255.0, dst.b as f32 / 255.0];
    let cs = [src.r as f32 / 255.0, src.g as f32 / 255.0, src.b as f32 / 255.0];
    let b = blend_rgb(mode, cb, cs);
    let mix = |s: f32, bv: f32| -> u8 {
        let v = (1.0 - ab) * s + ab * bv;
        (v * 255.0).round().clamp(0.0, 255.0) as u8
    };
    let mixed = RgbaColor {
        r: mix(cs[0], b[0]),
        g: mix(cs[1], b[1]),
        b: mix(cs[2], b[2]),
        a: src.a,
    };
    blend_over(dst, mixed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ch(mode: BlendMode, cb: u8, cs: u8) -> u8 {
        blend_pixel(RgbaColor::new(cb, cb, cb, 255), RgbaColor::new(cs, cs, cs, 255), mode).r
    }

    #[test]
    fn separable_formulas_match_known_values() {
        use BlendMode::*;
        assert_eq!(ch(Normal, 10, 200), 200);
        assert_eq!(ch(Multiply, 255, 128), 128);
        assert_eq!(ch(Multiply, 128, 128), 64);
        assert_eq!(ch(Screen, 128, 128), 192);
        assert_eq!(ch(Screen, 0, 77), 77);
        assert_eq!(ch(Darken, 100, 50), 50);
        assert_eq!(ch(Lighten, 100, 50), 100);
        assert_eq!(ch(Difference, 50, 200), 150);
        assert_eq!(ch(Exclusion, 255, 255), 0);
        assert_eq!(ch(Exclusion, 0, 90), 90);
        assert_eq!(ch(Addition, 200, 100), 255);
        assert_eq!(ch(Addition, 100, 50), 150);
        assert_eq!(ch(Subtract, 200, 50), 150);
        assert_eq!(ch(Subtract, 50, 200), 0);
        // Overlay = hard light with layers swapped: dark backdrop stays dark.
        assert_eq!(ch(Overlay, 64, 255), 128);
        assert_eq!(ch(Overlay, 0, 255), 0);
        assert_eq!(ch(HardLight, 255, 64), 128);
        assert_eq!(ch(HardLight, 100, 127), 100);
        assert_eq!(ch(ColorDodge, 128, 128), 255);
        assert_eq!(ch(ColorDodge, 0, 255), 0);
        assert_eq!(ch(ColorDodge, 51, 102), 85);
        assert_eq!(ch(ColorBurn, 255, 0), 255);
        assert_eq!(ch(ColorBurn, 128, 0), 0);
        assert_eq!(ch(ColorBurn, 204, 153), 170);
        // Soft light: neutral at 50% gray, lightens/darkens gently.
        assert_eq!(ch(SoftLight, 100, 128), 100);
        assert!((blend_channel(SoftLight, 0.25, 1.0) - 0.5).abs() < 1e-6);
        assert!((blend_channel(SoftLight, 0.5, 0.0) - 0.25).abs() < 1e-6);
    }

    #[test]
    fn modes_only_mix_where_backdrop_exists() {
        let src = RgbaColor::new(10, 20, 30, 255);
        for m in BlendMode::ALL {
            assert_eq!(blend_pixel(RgbaColor::TRANSPARENT, src, m), src, "{:?}", m);
            let dst = RgbaColor::new(1, 2, 3, 255);
            assert_eq!(blend_pixel(dst, RgbaColor::TRANSPARENT, m), dst, "{:?}", m);
        }
        // Half-transparent multiply layer over white: halfway to the multiplied color.
        let out = blend_pixel(RgbaColor::WHITE, RgbaColor::new(0, 0, 0, 128), BlendMode::Multiply);
        assert_eq!((out.r, out.a), (127, 255));
    }

    #[test]
    fn names_ids_and_aseprite_ids() {
        for m in BlendMode::ALL {
            assert_eq!(BlendMode::parse(m.id()), Some(m));
            assert_eq!(BlendMode::parse(m.label()), Some(m));
            assert_eq!(m.cycle(false).cycle(true), m);
        }
        assert_eq!(BlendMode::parse("Color-Burn"), Some(BlendMode::ColorBurn));
        assert_eq!(BlendMode::parse("hue"), Some(BlendMode::Hue));
        assert_eq!(BlendMode::parse("divide"), Some(BlendMode::Divide));
        assert_eq!(BlendMode::parse("lum"), Some(BlendMode::Luminosity));
        assert_eq!(BlendMode::from_aseprite(6), Some(BlendMode::ColorDodge));
        assert_eq!(BlendMode::from_aseprite(12), Some(BlendMode::Hue));
        assert_eq!(BlendMode::from_aseprite(13), Some(BlendMode::Saturation));
        assert_eq!(BlendMode::from_aseprite(14), Some(BlendMode::Color));
        assert_eq!(BlendMode::from_aseprite(15), Some(BlendMode::Luminosity));
        assert_eq!(BlendMode::from_aseprite(17), Some(BlendMode::Subtract));
        assert_eq!(BlendMode::from_aseprite(18), Some(BlendMode::Divide));
        assert_eq!(BlendMode::from_aseprite(19), None);
        assert_eq!(BlendMode::Divide.cycle(false), BlendMode::Normal);
    }

    #[test]
    fn pixelorama_ids() {
        use BlendMode::*;
        let ids = [0, 2, 3, 4, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20];
        let modes = [
            Normal, Darken, Multiply, ColorBurn, Lighten, Screen, ColorDodge, Addition, Overlay, SoftLight,
            HardLight, Difference, Exclusion, Subtract, Divide, Hue, Saturation, Color, Luminosity,
        ];
        assert_eq!(ids.map(BlendMode::from_pixelorama), modes.map(Some));
        for id in [-2, -1, 1, 5, 21, 22, 23] {
            assert_eq!(BlendMode::from_pixelorama(id), None, "{}", id);
        }
    }

    #[test]
    fn non_separable_and_divide_formulas() {
        use BlendMode::*;
        assert_eq!(ch(Divide, 128, 128), 255);
        assert_eq!(ch(Divide, 64, 128), 128);
        assert_eq!(ch(Divide, 0, 128), 0);
        // Color mode: keeps source hue/sat with backdrop luminance.
        let gray = RgbaColor::new(128, 128, 128, 255);
        let red = RgbaColor::new(255, 0, 0, 255);
        let tinted = blend_pixel(gray, red, Color);
        assert!(tinted.r > tinted.g && tinted.g == tinted.b);
        // Luminosity mode: keeps backdrop hue/sat with source luminance.
        let lum_out = blend_pixel(red, gray, Luminosity);
        assert!(lum_out.r > lum_out.g && lum_out.g == lum_out.b);
        // Saturation mode: desaturating red with gray produces gray.
        let desat = blend_pixel(red, gray, Saturation);
        assert_eq!(desat.r, desat.g);
        assert_eq!(desat.g, desat.b);
        // Hue mode: gray backdrop stays gray (sat = 0).
        let hue_gray = blend_pixel(gray, red, Hue);
        assert_eq!(hue_gray.r, hue_gray.g);
        assert_eq!(hue_gray.g, hue_gray.b);
        // Hue mode: shifting red backdrop toward blue source changes dominant channel.
        let blue = RgbaColor::new(0, 0, 255, 255);
        let hue_shift = blend_pixel(red, blue, Hue);
        assert!(hue_shift.b > hue_shift.r);
    }
}
