//! Color adjustments: Hue / Saturation / Lightness, Brightness / Contrast,
//! and Invert. Respects selections, layer locks, tilemap/text layers, and
//! sprite color modes.

use super::document::CanvasDocument;
use super::draw::{hsl_to_rgb, rgb_to_hsl};
use super::palette::RgbaColor;
use super::selection::Selection;
use super::StudioState;

/// Parameters for a color adjustment pass.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ColorAdjust {
    /// Hue rotation in degrees (`-180.0..=180.0`).
    pub hue: f64,
    /// Additive saturation shift in percent (`-100.0..=100.0`).
    pub saturation: f64,
    /// Additive lightness shift in percent (`-100.0..=100.0`).
    pub lightness: f64,
    /// Brightness offset in percent (`-100.0..=100.0`).
    pub brightness: f64,
    /// Contrast adjustment in percent (`-100.0..=100.0`).
    pub contrast: f64,
    /// Invert RGB channels (alpha preserved).
    pub invert: bool,
}

impl ColorAdjust {
    pub fn invert_only() -> Self {
        Self { invert: true, ..Self::default() }
    }

    pub fn is_identity(&self) -> bool {
        self.hue.abs() < 1e-6
            && self.saturation.abs() < 1e-6
            && self.lightness.abs() < 1e-6
            && self.brightness.abs() < 1e-6
            && self.contrast.abs() < 1e-6
            && !self.invert
    }

    pub fn clamped(self) -> Self {
        Self {
            hue: self.hue.clamp(-180.0, 180.0),
            saturation: self.saturation.clamp(-100.0, 100.0),
            lightness: self.lightness.clamp(-100.0, 100.0),
            brightness: self.brightness.clamp(-100.0, 100.0),
            contrast: self.contrast.clamp(-100.0, 100.0),
            invert: self.invert,
        }
    }
}

/// Apply `adj` to a single pixel. Fully transparent pixels stay unchanged.
pub fn adjust_pixel(c: RgbaColor, adj: &ColorAdjust) -> RgbaColor {
    if c.a == 0 || adj.is_identity() {
        return c;
    }

    let mut out = c;

    // 1. Hue / Saturation / Lightness
    if adj.hue.abs() >= 1e-6 || adj.saturation.abs() >= 1e-6 || adj.lightness.abs() >= 1e-6 {
        let (mut h, mut s, mut l) = rgb_to_hsl(out);
        h = (h + adj.hue).rem_euclid(360.0);
        if adj.saturation > 0.0 && s > 0.0 {
            // Scale toward 1.0 proportionally when boosting, drop linearly when reducing.
            s = (s + (1.0 - s) * (adj.saturation / 100.0)).clamp(0.0, 1.0);
        } else if adj.saturation < 0.0 {
            s = (s * (1.0 + adj.saturation / 100.0)).clamp(0.0, 1.0);
        }
        l = (l + adj.lightness / 100.0).clamp(0.0, 1.0);
        out = hsl_to_rgb(h, s, l, out.a);
    }

    // 2. Brightness / Contrast
    if adj.brightness.abs() >= 1e-6 || adj.contrast.abs() >= 1e-6 {
        let b_shift = adj.brightness / 100.0;
        // Standard contrast factor: -100 -> 0 (flat gray), 0 -> 1, +100 -> high contrast.
        let c_val = adj.contrast.clamp(-100.0, 100.0) * 2.55;
        let factor = (259.0 * (c_val + 255.0)) / (255.0 * (259.0 - c_val).max(1.0));
        let apply = |ch: u8| -> u8 {
            let v = (ch as f64 / 255.0 + b_shift).clamp(0.0, 1.0) * 255.0;
            let cv = factor * (v - 128.0) + 128.0;
            cv.round().clamp(0.0, 255.0) as u8
        };
        out = RgbaColor::new(apply(out.r), apply(out.g), apply(out.b), out.a);
    }

    // 3. Invert
    if adj.invert {
        out = RgbaColor::new(255 - out.r, 255 - out.g, 255 - out.b, out.a);
    }

    out
}

/// Apply `adj` across the active (or all) frames and layers, respecting the
/// optional selection. Skips locked, tilemap, and editable text layers.
/// Returns the number of pixels changed.
pub fn adjust_colors(
    doc: &mut CanvasDocument,
    selection: Option<&Selection>,
    adj: &ColorAdjust,
    all_layers: bool,
    all_frames: bool,
) -> Result<usize, String> {
    let adj = adj.clamped();
    if adj.is_identity() {
        return Ok(0);
    }

    let w = doc.width as usize;
    let h = doc.height as usize;
    let frames: Vec<usize> = if all_frames {
        (0..doc.frames.len()).collect()
    } else {
        vec![doc.active_frame]
    };
    let layer_count = doc.frames[0].layers.len();
    let layers: Vec<usize> = if all_layers {
        (0..layer_count).collect()
    } else {
        vec![doc.active_layer]
    };

    let color_mode = doc.color_mode;
    let palette = doc.palette.colors.clone();
    let constrain = |c: RgbaColor| -> RgbaColor {
        match color_mode {
            super::document::ColorMode::Rgba => c,
            super::document::ColorMode::Grayscale => {
                if c.a == 0 {
                    c
                } else {
                    let y = ((c.r as u32 * 299 + c.g as u32 * 587 + c.b as u32 * 114 + 500) / 1000) as u8;
                    RgbaColor::new(y, y, y, c.a)
                }
            }
            super::document::ColorMode::Indexed => {
                if c.a == 0 || palette.is_empty() {
                    c
                } else {
                    let mut best = palette[0];
                    let mut best_d = u32::MAX;
                    for &p in &palette {
                        if p.a == 0 {
                            continue;
                        }
                        let dr = c.r as i32 - p.r as i32;
                        let dg = c.g as i32 - p.g as i32;
                        let db = c.b as i32 - p.b as i32;
                        let d = (2 * dr * dr + 4 * dg * dg + 3 * db * db) as u32;
                        if d < best_d {
                            best_d = d;
                            best = p;
                        }
                    }
                    RgbaColor::new(best.r, best.g, best.b, c.a)
                }
            }
        }
    };

    let mut changed = 0usize;
    for fi in frames {
        for &li in &layers {
            let layer = &mut doc.frames[fi].layers[li];
            if layer.locked || layer.tiles.is_some() || layer.text.is_some() {
                continue;
            }
            for y in 0..h {
                let row = y * w;
                for x in 0..w {
                    if let Some(sel) = selection {
                        if !sel.contains(x as i32, y as i32) {
                            continue;
                        }
                    }
                    let c = layer.pixels[row + x];
                    if c.a == 0 {
                        continue;
                    }
                    let next = constrain(adjust_pixel(c, &adj));
                    if next != c {
                        layer.pixels[row + x] = next;
                        changed += 1;
                    }
                }
            }
        }
    }
    Ok(changed)
}

impl StudioState {
    /// Apply a color adjustment as one undo step. No-op when nothing changes.
    pub fn apply_color_adjust(
        &mut self,
        adj: &ColorAdjust,
        all_layers: bool,
        all_frames: bool,
    ) -> Result<usize, String> {
        let snapshot = self.doc.clone();
        let sel = self.selection.clone();
        let changed = adjust_colors(&mut self.doc, sel.as_ref(), adj, all_layers, all_frames)?;
        if changed > 0 {
            if !all_frames {
                if all_layers {
                    for li in 0..self.doc.frames[0].layers.len() {
                        self.doc.sync_linked_cel(self.doc.active_frame, li);
                    }
                } else {
                    self.sync_active_linked();
                }
            }
            self.history.push(snapshot);
            self.revision += 1;
        }
        Ok(changed)
    }

    /// Invert RGB channels (preserving alpha) as one undo step.
    pub fn apply_invert_colors(&mut self, all_layers: bool, all_frames: bool) -> Result<usize, String> {
        self.apply_color_adjust(&ColorAdjust::invert_only(), all_layers, all_frames)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identity_and_transparent_stay_unchanged() {
        let red = RgbaColor::new(200, 40, 40, 255);
        assert_eq!(adjust_pixel(red, &ColorAdjust::default()), red);
        assert_eq!(
            adjust_pixel(RgbaColor::TRANSPARENT, &ColorAdjust::invert_only()),
            RgbaColor::TRANSPARENT
        );
    }

    #[test]
    fn invert_preserves_alpha() {
        let c = RgbaColor::new(10, 100, 255, 180);
        assert_eq!(adjust_pixel(c, &ColorAdjust::invert_only()), RgbaColor::new(245, 155, 0, 180));
    }

    #[test]
    fn hue_shift_and_desaturate() {
        let red = RgbaColor::new(255, 0, 0, 255);
        let green = adjust_pixel(red, &ColorAdjust { hue: 120.0, ..Default::default() });
        assert!(green.g > 200 && green.r < 20 && green.b < 20);
        let gray = adjust_pixel(red, &ColorAdjust { saturation: -100.0, ..Default::default() });
        assert_eq!(gray.r, gray.g);
        assert_eq!(gray.g, gray.b);
    }

    #[test]
    fn brightness_and_contrast_shift() {
        let mid = RgbaColor::new(128, 128, 128, 255);
        let brighter = adjust_pixel(mid, &ColorAdjust { brightness: 20.0, ..Default::default() });
        assert!(brighter.r > mid.r);
        let darker = adjust_pixel(mid, &ColorAdjust { brightness: -20.0, ..Default::default() });
        assert!(darker.r < mid.r);
        let hi = RgbaColor::new(180, 180, 180, 255);
        let contrasted = adjust_pixel(hi, &ColorAdjust { contrast: 50.0, ..Default::default() });
        assert!(contrasted.r > hi.r);
    }

    #[test]
    fn respects_selection_and_locked_layer_and_undo() {
        let mut s = StudioState::default();
        s.doc = CanvasDocument::new_canvas(4, 1, RgbaColor::TRANSPARENT).unwrap();
        let c = RgbaColor::new(10, 20, 30, 255);
        for x in 0..4 {
            s.doc.set_pixel(x, 0, c);
        }
        s.doc.manage_layer("create", "Locked").unwrap();
        s.doc.set_pixel(0, 0, c);
        s.doc.manage_layer("lock", "Locked").unwrap();
        s.doc.manage_layer("select", "Layer 1").unwrap();
        s.selection = Some(Selection::rect(1, 0, 2, 1));

        let changed = s.apply_invert_colors(true, true).unwrap();
        assert_eq!(changed, 2);
        assert_eq!(s.doc.frames[0].layers[0].pixels[0], c);
        assert_eq!(s.doc.frames[0].layers[0].pixels[1], RgbaColor::new(245, 235, 225, 255));
        assert_eq!(s.doc.frames[0].layers[0].pixels[2], RgbaColor::new(245, 235, 225, 255));
        assert_eq!(s.doc.frames[0].layers[0].pixels[3], c);
        assert_eq!(s.doc.frames[0].layers[1].pixels[0], c);
        assert!(s.undo());
        assert_eq!(s.doc.frames[0].layers[0].pixels[1], c);
    }
}
