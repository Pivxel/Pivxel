//! Remap a hue family around two anchor colors, preserving alpha and shade order.
use super::{
    draw::{hsl_to_rgb, rgb_to_hsl},
    CanvasDocument, ColorMode, Layer, RgbaColor,
};
use std::collections::{HashMap, HashSet};

pub const PRESETS: [(&str, RgbaColor); 4] = [
    ("Ice", RgbaColor::rgb(51, 165, 240)),
    ("Poison", RgbaColor::rgb(118, 205, 48)),
    ("Shadow", RgbaColor::rgb(135, 77, 210)),
    ("Gold", RgbaColor::rgb(240, 167, 25)),
];

#[derive(Clone, Copy)]
pub struct Ramp {
    source: (f64, f64, f64),
    target: (f64, f64, f64),
    width: f64,
    pub all_layers: bool,
}
fn remap(v: f64, from: f64, to: f64) -> f64 {
    // Piecewise linear on either side of the anchor. Keep both endpoints.
    if v == from {
        to
    } else if v < from {
        to * v / from
    } else {
        to + (1. - to) * (v - from) / (1. - from)
    }
}
impl Ramp {
    pub fn new(
        from: RgbaColor,
        to: RgbaColor,
        width: u32,
        all_layers: bool,
    ) -> Result<Self, String> {
        if from.a == 0 || to.a == 0 {
            return Err("Pick two visible colors".into());
        }
        if width > 180 {
            return Err("Hue range must be 0-180 degrees".into());
        }
        let source = rgb_to_hsl(from);
        if source.2 == 0. || source.2 == 1. {
            return Err("Pick a midtone instead of black or white".into());
        }
        Ok(Self {
            source,
            target: rgb_to_hsl(to),
            width: width as f64,
            all_layers,
        })
    }
    pub fn map(&self, c: RgbaColor) -> RgbaColor {
        if c.a == 0 || self.source == self.target {
            return c;
        }
        let (h, s, l) = rgb_to_hsl(c);
        let (fh, fs, fl) = self.source;
        let (th, ts, tl) = self.target;
        let delta = (h - fh + 180.).rem_euclid(360.) - 180.;
        let gray = fs < 0.1;
        if l == 0. || l == 1. || gray != (s < 0.1) || (!gray && delta.abs() > self.width + 1e-9) {
            return c;
        }
        let sat = if ts == 0. {
            0.
        } else if gray {
            (ts + s - fs).clamp(0., 1.)
        } else {
            (s * ts / fs).min(1.)
        };
        hsl_to_rgb(
            if gray { th } else { th + delta },
            sat,
            remap(l, fl, tl),
            c.a,
        )
    }
    pub fn sample_shade(&self, step: i32) -> RgbaColor {
        let (h, s, l) = self.source;
        let t = step as f64 / 5.0;
        hsl_to_rgb(h, s, l + t * if t < 0.0 { l } else { 1.0 - l }, 255)
    }
    pub fn includes(&self, l: &Layer, index: usize, active: usize) -> bool {
        (self.all_layers || index == active) && !l.locked && l.tiles.is_none() && l.text.is_none()
    }
    pub fn apply(&self, d: &mut CanvasDocument) -> Result<u32, String> {
        if d.color_mode == ColorMode::Grayscale {
            return Err("Switch to RGBA to recolor grayscale art".into());
        }
        let mut changed = 0u32;
        let mut cache = HashMap::new();
        let mut known: HashSet<_> = d.palette.colors.iter().copied().collect();
        for f in &mut d.frames {
            for (i, l) in f.layers.iter_mut().enumerate() {
                if !self.includes(l, i, d.active_layer) {
                    continue;
                }
                for p in &mut l.pixels {
                    if p.a == 0 {
                        continue;
                    }
                    if cache.len() >= 65536 {
                        cache.clear()
                    }
                    let next = *cache.entry(*p).or_insert_with(|| self.map(*p));
                    if *p != next {
                        *p = next;
                        changed = changed.saturating_add(1);
                        if d.color_mode == ColorMode::Indexed && known.insert(next) {
                            d.palette.colors.push(next)
                        }
                    }
                }
            }
        }
        Ok(changed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const RED: RgbaColor = RgbaColor::rgb(255, 0, 0);
    const BLUE: RgbaColor = RgbaColor::rgb(0, 0, 255);
    #[test]
    fn shades_wrap_and_preserve_alpha() {
        let r = Ramp::new(RED, BLUE, 20, false).unwrap();
        assert_eq!(r.map(RED), BLUE);
        assert_eq!(
            r.map(RgbaColor::new(96, 0, 0, 87)),
            RgbaColor::new(0, 0, 96, 87)
        );
        assert_eq!(
            r.map(RgbaColor::rgb(255, 180, 180)),
            RgbaColor::rgb(180, 180, 255)
        );
        for c in [
            RgbaColor::WHITE,
            RgbaColor::BLACK,
            RgbaColor::TRANSPARENT,
            RgbaColor::rgb(0, 255, 0),
            RgbaColor::rgb(120, 120, 120),
        ] {
            assert_eq!(r.map(c), c)
        }
        assert_ne!(
            r.map(RgbaColor::rgb(255, 0, 20)),
            RgbaColor::rgb(255, 0, 20)
        );
    }
    #[test]
    fn anchor_matches_and_lightness_is_ordered() {
        for (_, target) in PRESETS {
            let r = Ramp::new(RED, target, 30, false).unwrap();
            assert_eq!(r.map(RED), target);
            let mut prev = 0.;
            for step in 0..=510 {
                let k = (step - 255i32).max(0) as u8;
                let out = r.map(RgbaColor::rgb(step.min(255) as u8, k, k));
                let light = rgb_to_hsl(out).2;
                assert!(light >= prev);
                prev = light;
            }
        }
    }
    #[test]
    fn multiple_frames_and_undo() {
        let mut s = super::super::StudioState::default();
        s.doc = CanvasDocument::new_canvas(2, 2, RED).unwrap();
        s.doc.frames[0].layers.push(Layer::new("locked", 2, 2, RED));
        s.doc.frames[0].layers[1].locked = true;
        s.doc.duplicate_frame();
        s.doc.color_mode = ColorMode::Indexed;
        let before = s.doc.clone();
        let r = Ramp::new(RED, BLUE, 10, true).unwrap();
        assert_eq!(s.apply_edit(|d| r.apply(d)).unwrap(), 8);
        assert!(s.doc.palette.colors.contains(&BLUE));
        for f in &s.doc.frames {
            assert_eq!(f.layers[0].pixels[0], BLUE);
            assert_eq!(f.layers[1].pixels[0], RED)
        }
        assert!(s.undo());
        assert_eq!(s.doc, before);
    }
}
