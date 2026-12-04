//! Rectangular selection and the copy/paste clipboard.

use super::document::CanvasDocument;
use super::palette::RgbaColor;

/// A rectangle in canvas pixels. It may hang partly off the canvas while it is
/// being moved; `clamped` gives the part that overlaps the sprite.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Selection {
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
}

impl Selection {
    /// Box spanning two corner pixels (inclusive), in any order.
    pub fn from_corners(a: (i32, i32), b: (i32, i32)) -> Self {
        let (x0, x1) = (a.0.min(b.0), a.0.max(b.0));
        let (y0, y1) = (a.1.min(b.1), a.1.max(b.1));
        Self { x: x0, y: y0, w: (x1 - x0 + 1) as u32, h: (y1 - y0 + 1) as u32 }
    }

    pub fn all(doc: &CanvasDocument) -> Self {
        Self { x: 0, y: 0, w: doc.width, h: doc.height }
    }

    pub fn contains(&self, px: i32, py: i32) -> bool {
        px >= self.x && py >= self.y && px < self.x + self.w as i32 && py < self.y + self.h as i32
    }

    pub fn offset(&self, dx: i32, dy: i32) -> Self {
        Self { x: self.x + dx, y: self.y + dy, ..*self }
    }

    /// Overlap with a `w` x `h` canvas, or None when there is none.
    pub fn clamped(&self, w: u32, h: u32) -> Option<Self> {
        let x0 = self.x.max(0);
        let y0 = self.y.max(0);
        let x1 = (self.x + self.w as i32).min(w as i32);
        let y1 = (self.y + self.h as i32).min(h as i32);
        if x1 <= x0 || y1 <= y0 {
            return None;
        }
        Some(Self { x: x0, y: y0, w: (x1 - x0) as u32, h: (y1 - y0) as u32 })
    }
}

/// Pixels copied from one layer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Clip {
    pub w: u32,
    pub h: u32,
    pub pixels: Vec<RgbaColor>,
}

/// Copy the active layer's pixels inside `sel` (clamped to the canvas).
pub fn copy_region(doc: &CanvasDocument, sel: Selection) -> Option<Clip> {
    let s = sel.clamped(doc.width, doc.height)?;
    let layer = &doc.active_layer_ref().pixels;
    let mut pixels = Vec::with_capacity((s.w * s.h) as usize);
    for y in s.y..s.y + s.h as i32 {
        for x in s.x..s.x + s.w as i32 {
            pixels.push(layer[(y as u32 * doc.width + x as u32) as usize]);
        }
    }
    Some(Clip { w: s.w, h: s.h, pixels })
}

/// Clear the active layer inside `sel`. Returns how many pixels changed.
pub fn clear_region(doc: &mut CanvasDocument, sel: Selection) -> u32 {
    let Some(s) = sel.clamped(doc.width, doc.height) else { return 0 };
    let w = doc.width;
    let layer = &mut doc.active_layer_mut().pixels;
    let mut n = 0;
    for y in s.y..s.y + s.h as i32 {
        for x in s.x..s.x + s.w as i32 {
            let p = &mut layer[(y as u32 * w + x as u32) as usize];
            if p.a != 0 {
                *p = RgbaColor::TRANSPARENT;
                n += 1;
            }
        }
    }
    n
}

/// Stamp `clip` onto the active layer with its top-left at (x, y). Transparent
/// clip pixels leave the layer alone. Returns how many pixels changed.
pub fn stamp(doc: &mut CanvasDocument, clip: &Clip, x: i32, y: i32) -> u32 {
    let (w, h) = (doc.width as i32, doc.height as i32);
    let mut n = 0;
    for cy in 0..clip.h as i32 {
        for cx in 0..clip.w as i32 {
            let c = clip.pixels[(cy as u32 * clip.w + cx as u32) as usize];
            let (px, py) = (x + cx, y + cy);
            if c.a == 0 || px < 0 || py < 0 || px >= w || py >= h {
                continue;
            }
            let c = doc.constrain(c);
            let idx = (py * w + px) as usize;
            let layer = &mut doc.active_layer_mut().pixels;
            if layer[idx] != c {
                layer[idx] = c;
                n += 1;
            }
        }
    }
    n
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn corners_clamp_copy_clear_and_stamp() {
        let s = Selection::from_corners((5, 1), (2, 3));
        assert_eq!(s, Selection { x: 2, y: 1, w: 4, h: 3 });
        assert!(s.contains(5, 3) && !s.contains(6, 3));
        assert_eq!(Selection { x: -2, y: 6, w: 4, h: 4 }.clamped(8, 8), Some(Selection { x: 0, y: 6, w: 2, h: 2 }));
        assert_eq!(Selection { x: 9, y: 0, w: 2, h: 2 }.clamped(8, 8), None);

        let mut doc = CanvasDocument::new_canvas(4, 4, RgbaColor::TRANSPARENT).unwrap();
        let red = RgbaColor::rgb(255, 0, 0);
        doc.set_pixel(1, 1, red);
        let clip = copy_region(&doc, Selection::from_corners((1, 1), (2, 2))).unwrap();
        assert_eq!((clip.w, clip.h), (2, 2));
        assert_eq!(clip.pixels[0], red);
        let all = Selection::all(&doc);
        assert_eq!(clear_region(&mut doc, all), 1);
        assert_eq!(stamp(&mut doc, &clip, -1, -1), 0, "the red pixel lands off-canvas");
        assert_eq!(stamp(&mut doc, &clip, 2, 2), 1);
        assert_eq!(doc.get_pixel(2, 2), Some(red));
    }
}
