use serde::{Deserialize, Serialize};

use super::blend::BlendMode;
use super::palette::RgbaColor;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Layer {
    pub name: String,
    pub visible: bool,
    pub pixels: Vec<RgbaColor>,
    /// 0..=255, applied when compositing.
    #[serde(default = "full_opacity")]
    pub opacity: u8,
    /// Locked layers ignore the drawing tools.
    #[serde(default)]
    pub locked: bool,
    /// How the layer mixes with the layers under it (missing = Normal).
    #[serde(default, skip_serializing_if = "BlendMode::is_normal")]
    pub blend: BlendMode,
    /// Set on tilemap layers: which tile sits in each cell. `pixels` is
    /// then rendered from these cells.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tiles: Option<super::tilemap::TileGrid>,
}

fn full_opacity() -> u8 {
    255
}

/// Scale a color's alpha by a layer opacity.
pub fn with_opacity(c: RgbaColor, opacity: u8) -> RgbaColor {
    if opacity == 255 {
        return c;
    }
    RgbaColor { a: ((c.a as u32 * opacity as u32 + 127) / 255) as u8, ..c }
}

impl Layer {
    pub fn new(name: impl Into<String>, width: u32, height: u32, fill: RgbaColor) -> Self {
        let len = (width as usize).saturating_mul(height as usize);
        Self {
            name: name.into(),
            visible: true,
            pixels: vec![fill; len],
            opacity: 255,
            locked: false,
            blend: BlendMode::Normal,
            tiles: None,
        }
    }

    pub fn resize(
        &mut self,
        old_width: u32,
        old_height: u32,
        new_width: u32,
        new_height: u32,
        fill: RgbaColor,
    ) {
        let new_len = (new_width as usize).saturating_mul(new_height as usize);
        let mut next = vec![fill; new_len];
        let copy_w = old_width.min(new_width) as usize;
        let copy_h = old_height.min(new_height) as usize;

        for y in 0..copy_h {
            let src_row = y * old_width as usize;
            let dst_row = y * new_width as usize;
            next[dst_row..dst_row + copy_w]
                .copy_from_slice(&self.pixels[src_row..src_row + copy_w]);
        }

        self.pixels = next;
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Frame {
    pub layers: Vec<Layer>,
    /// Overrides 1/FPS for this frame, in milliseconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_ms: Option<u32>,
}

// Porter-Duff source-over compositing for straight RGBA colors.
pub fn blend_over(dst: RgbaColor, src: RgbaColor) -> RgbaColor {
    if src.a == 0 {
        return dst;
    }
    if src.a == 255 || dst.a == 0 {
        return src;
    }

    let sa = src.a as f32 / 255.0;
    let da = dst.a as f32 / 255.0;
    let inv_sa = 1.0 - sa;
    let out_a = sa + da * inv_sa;

    if out_a <= 0.0 {
        return RgbaColor::TRANSPARENT;
    }

    let r = (src.r as f32 * sa + dst.r as f32 * da * inv_sa) / out_a;
    let g = (src.g as f32 * sa + dst.g as f32 * da * inv_sa) / out_a;
    let b = (src.b as f32 * sa + dst.b as f32 * da * inv_sa) / out_a;

    RgbaColor {
        r: r.round().clamp(0.0, 255.0) as u8,
        g: g.round().clamp(0.0, 255.0) as u8,
        b: b.round().clamp(0.0, 255.0) as u8,
        a: (out_a * 255.0).round().clamp(0.0, 255.0) as u8,
    }
}
