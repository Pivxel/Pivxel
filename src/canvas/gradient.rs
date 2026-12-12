//! Gradient fills the pixel-art way: by default no in-between colors are
//! invented. "Dither" mixes the two colors with an ordered 4x4 Bayer pattern,
//! "Palette steps" bands along the palette colors between them, and "Smooth"
//! is a true RGBA blend for when you do want new colors.

use std::collections::VecDeque;

use super::document::CanvasDocument;
use super::palette::RgbaColor;
use super::selection::Selection;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GradientMode {
    /// Ordered Bayer 4x4 dithering between the two colors.
    #[default]
    Dither,
    /// Bands of the palette colors between the two (or evenly blended bands).
    PaletteSteps,
    /// True RGBA interpolation.
    Smooth,
}

impl GradientMode {
    pub fn parse(s: &str) -> Result<Self, String> {
        match s.trim().to_ascii_lowercase().replace(['-', ' '], "_").as_str() {
            "dither" | "dithered" | "bayer" => Ok(Self::Dither),
            "palette" | "palette_steps" | "steps" | "banded" => Ok(Self::PaletteSteps),
            "smooth" | "linear" | "rgba" => Ok(Self::Smooth),
            other => Err(format!("Unknown gradient mode '{}' (dither, palette_steps, smooth)", other)),
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Dither => "Dither",
            Self::PaletteSteps => "Steps",
            Self::Smooth => "Smooth",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::Dither => Self::PaletteSteps,
            Self::PaletteSteps => Self::Smooth,
            Self::Smooth => Self::Dither,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GradientShape {
    /// Bands perpendicular to the dragged line.
    #[default]
    Linear,
    /// Rings around the start point; the dragged length is the radius.
    Radial,
}

impl GradientShape {
    pub fn parse(s: &str) -> Result<Self, String> {
        match s.trim().to_ascii_lowercase().as_str() {
            "linear" => Ok(Self::Linear),
            "radial" | "circle" | "circular" => Ok(Self::Radial),
            other => Err(format!("Unknown gradient shape '{}' (linear, radial)", other)),
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Linear => "Linear",
            Self::Radial => "Radial",
        }
    }
}

/// Classic 4x4 ordered-dither threshold map (values 0..16).
const BAYER4: [[u8; 4]; 4] = [[0, 8, 2, 10], [12, 4, 14, 6], [3, 11, 1, 9], [15, 7, 13, 5]];

/// Evenly blended bands when the two colors aren't both in the palette.
const FALLBACK_BANDS: usize = 5;

#[derive(Clone, Debug)]
pub struct Gradient {
    pub from: RgbaColor,
    pub to: RgbaColor,
    pub mode: GradientMode,
    pub shape: GradientShape,
    pub start: (i32, i32),
    pub end: (i32, i32),
    /// Colors from `from` to `to` used by PaletteSteps.
    ramp: Vec<RgbaColor>,
}

impl Gradient {
    pub fn new(
        from: RgbaColor,
        to: RgbaColor,
        mode: GradientMode,
        shape: GradientShape,
        start: (i32, i32),
        end: (i32, i32),
        palette: &[RgbaColor],
    ) -> Self {
        Self { from, to, mode, shape, start, end, ramp: palette_ramp(from, to, palette) }
    }

    /// 0.0 at the start point, 1.0 at (and past) the end point.
    pub fn position(&self, x: i32, y: i32) -> f32 {
        let (dx, dy) = ((self.end.0 - self.start.0) as f32, (self.end.1 - self.start.1) as f32);
        let (px, py) = ((x - self.start.0) as f32, (y - self.start.1) as f32);
        let len2 = dx * dx + dy * dy;
        if len2 <= 0.0 {
            return 0.0;
        }
        let t = match self.shape {
            GradientShape::Linear => (px * dx + py * dy) / len2,
            GradientShape::Radial => ((px * px + py * py) / len2).sqrt(),
        };
        t.clamp(0.0, 1.0)
    }

    pub fn color_at(&self, x: i32, y: i32) -> RgbaColor {
        let t = self.position(x, y);
        match self.mode {
            GradientMode::Dither => {
                let threshold = (BAYER4[y.rem_euclid(4) as usize][x.rem_euclid(4) as usize] as f32 + 0.5) / 16.0;
                if t > threshold {
                    self.to
                } else {
                    self.from
                }
            }
            GradientMode::PaletteSteps => {
                let n = self.ramp.len().max(1);
                let i = ((t * n as f32).floor() as usize).min(n - 1);
                self.ramp.get(i).copied().unwrap_or(self.from)
            }
            GradientMode::Smooth => lerp(self.from, self.to, t),
        }
    }
}

/// Palette colors from `from` to `to` (inclusive, in that order) when both are
/// in the palette; otherwise a few evenly blended bands.
fn palette_ramp(from: RgbaColor, to: RgbaColor, palette: &[RgbaColor]) -> Vec<RgbaColor> {
    if from == to {
        return vec![from];
    }
    let ia = palette.iter().position(|c| *c == from);
    let ib = palette.iter().position(|c| *c == to);
    if let (Some(a), Some(b)) = (ia, ib) {
        return if a <= b { palette[a..=b].to_vec() } else { palette[b..=a].iter().rev().copied().collect() };
    }
    (0..FALLBACK_BANDS).map(|i| lerp(from, to, i as f32 / (FALLBACK_BANDS - 1) as f32)).collect()
}

/// Straight RGBA blend; a transparent end keeps the other end's RGB so fades
/// don't go through black.
fn lerp(a: RgbaColor, b: RgbaColor, t: f32) -> RgbaColor {
    let (a_rgb, b_rgb) = match (a.a, b.a) {
        (0, _) => (b, b),
        (_, 0) => (a, a),
        _ => (a, b),
    };
    let mix = |p: u8, q: u8| (p as f32 + (q as f32 - p as f32) * t).round().clamp(0.0, 255.0) as u8;
    RgbaColor::new(mix(a_rgb.r, b_rgb.r), mix(a_rgb.g, b_rgb.g), mix(a_rgb.b, b_rgb.b), mix(a.a, b.a))
}

/// Pixels a gradient may paint on the active layer: the selection when there
/// is one, otherwise the 4-connected same-color region under `(x, y)`.
pub fn region_mask(doc: &CanvasDocument, selection: Option<Selection>, x: i32, y: i32) -> Vec<bool> {
    let (w, h) = (doc.width as i32, doc.height as i32);
    let mut mask = vec![false; (w * h) as usize];
    if let Some(sel) = selection {
        for py in 0..h {
            for px in 0..w {
                mask[(py * w + px) as usize] = sel.contains(px, py);
            }
        }
        return mask;
    }
    let Some(target) = doc.get_pixel(x, y) else { return mask };
    let pixels = &doc.active_layer_ref().pixels;
    let mut queue = VecDeque::from([(x, y)]);
    mask[(y * w + x) as usize] = true;
    while let Some((cx, cy)) = queue.pop_front() {
        for (nx, ny) in [(cx - 1, cy), (cx + 1, cy), (cx, cy - 1), (cx, cy + 1)] {
            if nx < 0 || ny < 0 || nx >= w || ny >= h {
                continue;
            }
            let i = (ny * w + nx) as usize;
            if !mask[i] && pixels[i] == target {
                mask[i] = true;
                queue.push_back((nx, ny));
            }
        }
    }
    mask
}

/// A mask covering a rectangle (clipped to the canvas).
pub fn rect_mask(doc: &CanvasDocument, rect: Selection) -> Vec<bool> {
    region_mask(doc, Some(rect), 0, 0)
}

/// Paint the gradient over every masked pixel of the active layer. With
/// `alpha_lock`, transparent pixels stay transparent. Returns pixels changed.
pub fn fill(doc: &mut CanvasDocument, mask: &[bool], g: &Gradient, alpha_lock: bool) -> u32 {
    if doc.is_tile_layer() {
        return 0;
    }
    let w = doc.width as usize;
    let writes: Vec<(usize, RgbaColor)> = doc
        .active_layer_ref()
        .pixels
        .iter()
        .enumerate()
        .filter(|(i, p)| mask.get(*i).copied().unwrap_or(false) && !(alpha_lock && p.a == 0))
        .filter_map(|(i, p)| {
            let c = doc.constrain(g.color_at((i % w) as i32, (i / w) as i32));
            (c != *p).then_some((i, c))
        })
        .collect();
    let pixels = &mut doc.active_layer_mut().pixels;
    for &(i, c) in &writes {
        pixels[i] = c;
    }
    writes.len() as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    const RED: RgbaColor = RgbaColor::new(255, 0, 0, 255);
    const BLUE: RgbaColor = RgbaColor::new(0, 0, 255, 255);

    fn colors(doc: &CanvasDocument) -> std::collections::HashSet<RgbaColor> {
        doc.active_layer_ref().pixels.iter().copied().collect()
    }

    #[test]
    fn dither_uses_only_the_two_colors_and_hits_the_endpoints() {
        let mut doc = CanvasDocument::new_canvas(16, 4, RgbaColor::TRANSPARENT).unwrap();
        let g = Gradient::new(RED, BLUE, GradientMode::Dither, GradientShape::Linear, (0, 0), (15, 0), &[]);
        let mask = region_mask(&doc, None, 0, 0);
        assert_eq!(fill(&mut doc, &mask, &g, false), 64);
        let used = colors(&doc);
        assert_eq!(used.len(), 2);
        assert!(used.contains(&RED) && used.contains(&BLUE));
        for y in 0..4 {
            assert_eq!(doc.get_pixel(0, y), Some(RED), "start column is the first color");
            assert_eq!(doc.get_pixel(15, y), Some(BLUE), "end column is the second color");
        }
        // More of the second color further along.
        let blues = |x: i32| (0..4).filter(|&y| doc.get_pixel(x, y) == Some(BLUE)).count();
        assert!(blues(3) <= blues(8) && blues(8) <= blues(12));
    }

    #[test]
    fn palette_steps_follow_the_palette_ramp_and_smooth_blends() {
        let mid = RgbaColor::rgb(128, 0, 128);
        let palette = vec![RgbaColor::WHITE, BLUE, mid, RED];
        let mut doc = CanvasDocument::new_canvas(9, 1, RgbaColor::TRANSPARENT).unwrap();
        let g = Gradient::new(RED, BLUE, GradientMode::PaletteSteps, GradientShape::Linear, (0, 0), (8, 0), &palette);
        fill(&mut doc, &[true; 9], &g, false);
        assert_eq!(doc.get_pixel(0, 0), Some(RED));
        assert_eq!(doc.get_pixel(4, 0), Some(mid));
        assert_eq!(doc.get_pixel(8, 0), Some(BLUE));
        assert_eq!(colors(&doc).len(), 3, "no colors outside the ramp");

        let g = Gradient::new(RED, BLUE, GradientMode::Smooth, GradientShape::Linear, (0, 0), (8, 0), &[]);
        fill(&mut doc, &[true; 9], &g, false);
        assert_eq!(doc.get_pixel(0, 0), Some(RED));
        assert_eq!(doc.get_pixel(8, 0), Some(BLUE));
        assert_eq!(colors(&doc).len(), 9);
    }

    #[test]
    fn radial_region_and_alpha_lock() {
        let g = Gradient::new(RED, BLUE, GradientMode::Dither, GradientShape::Radial, (5, 5), (5, 9), &[]);
        assert_eq!(g.position(5, 5), 0.0);
        assert_eq!(g.position(9, 5), 1.0);
        assert_eq!(g.position(0, 0), 1.0);

        // Contiguous region stops at other colors; alpha lock keeps holes.
        let mut doc = CanvasDocument::new_canvas(6, 1, RgbaColor::WHITE).unwrap();
        doc.set_pixel(3, 0, RgbaColor::BLACK);
        let mask = region_mask(&doc, None, 0, 0);
        assert_eq!(mask, vec![true, true, true, false, false, false]);
        doc.set_pixel(1, 0, RgbaColor::TRANSPARENT);
        let g = Gradient::new(RED, RED, GradientMode::Dither, GradientShape::Linear, (0, 0), (5, 0), &[]);
        fill(&mut doc, &[true; 6], &g, true);
        assert_eq!(doc.get_pixel(1, 0), Some(RgbaColor::TRANSPARENT));
        assert_eq!(doc.get_pixel(5, 0), Some(RED));
        assert_eq!(GradientMode::parse("palette-steps"), Ok(GradientMode::PaletteSteps));
    }
}
