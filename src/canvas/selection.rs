//! Pixel selection (a box plus an optional per-pixel mask) and the
//! copy/paste clipboard.

use super::document::CanvasDocument;
use super::palette::RgbaColor;

/// Selected pixels in canvas coordinates: a bounding box, and inside it a
/// mask of which pixels are selected (`None` = the whole box). The box may
/// hang partly off the canvas while it is being moved; `clamped` gives the
/// part that overlaps the sprite.
///
/// Built through the constructors, which keep it normalized: a mask that
/// covers its whole box is stored as `None`, so two selections of the same
/// pixels compare equal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Selection {
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
    mask: Option<Vec<bool>>,
}

/// How a new selection combines with the current one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SelectOp {
    #[default]
    Replace,
    Add,
    Subtract,
}

impl SelectOp {
    /// Selection tools: Shift adds, Ctrl subtracts (Alt is the eyedropper).
    pub fn from_modifiers(shift: bool, ctrl: bool) -> Self {
        if ctrl {
            SelectOp::Subtract
        } else if shift {
            SelectOp::Add
        } else {
            SelectOp::Replace
        }
    }

    pub fn parse(s: &str) -> Result<Self, String> {
        match s {
            "replace" => Ok(SelectOp::Replace),
            "add" => Ok(SelectOp::Add),
            "subtract" => Ok(SelectOp::Subtract),
            other => Err(format!("Unknown selection op '{}' (replace, add, subtract)", other)),
        }
    }
}

impl Selection {
    /// A plain rectangle.
    pub fn rect(x: i32, y: i32, w: u32, h: u32) -> Self {
        Self { x, y, w, h, mask: None }
    }

    /// Box spanning two corner pixels (inclusive), in any order.
    pub fn from_corners(a: (i32, i32), b: (i32, i32)) -> Self {
        let (x0, x1) = (a.0.min(b.0), a.0.max(b.0));
        let (y0, y1) = (a.1.min(b.1), a.1.max(b.1));
        Self::rect(x0, y0, (x1 - x0 + 1) as u32, (y1 - y0 + 1) as u32)
    }

    pub fn all(doc: &CanvasDocument) -> Self {
        Self::rect(0, 0, doc.width, doc.height)
    }

    /// Selection from a `w` x `h` mask (row-major) placed at (x, y). Trimmed
    /// to the selected pixels; None when nothing is selected.
    pub fn from_mask(x: i32, y: i32, w: u32, h: u32, mask: Vec<bool>) -> Option<Self> {
        if mask.len() != (w as usize) * (h as usize) {
            return None;
        }
        let (mut x0, mut y0, mut x1, mut y1) = (u32::MAX, u32::MAX, 0u32, 0u32);
        for (i, _) in mask.iter().enumerate().filter(|(_, m)| **m) {
            let (mx, my) = (i as u32 % w, i as u32 / w);
            x0 = x0.min(mx);
            y0 = y0.min(my);
            x1 = x1.max(mx);
            y1 = y1.max(my);
        }
        if x0 == u32::MAX {
            return None;
        }
        let (nw, nh) = (x1 - x0 + 1, y1 - y0 + 1);
        let mut trimmed = Vec::with_capacity((nw * nh) as usize);
        for my in y0..=y1 {
            let row = (my * w) as usize;
            trimmed.extend_from_slice(&mask[row + x0 as usize..=row + x1 as usize]);
        }
        let full = trimmed.iter().all(|m| *m);
        Some(Self {
            x: x + x0 as i32,
            y: y + y0 as i32,
            w: nw,
            h: nh,
            mask: if full { None } else { Some(trimmed) },
        })
    }

    /// True when every pixel in the box is selected.
    pub fn is_rect(&self) -> bool {
        self.mask.is_none()
    }

    pub fn contains(&self, px: i32, py: i32) -> bool {
        if px < self.x || py < self.y || px >= self.x + self.w as i32 || py >= self.y + self.h as i32 {
            return false;
        }
        match &self.mask {
            None => true,
            Some(m) => m[((py - self.y) as u32 * self.w + (px - self.x) as u32) as usize],
        }
    }

    /// Number of selected pixels.
    pub fn count(&self) -> usize {
        match &self.mask {
            None => (self.w as usize) * (self.h as usize),
            Some(m) => m.iter().filter(|b| **b).count(),
        }
    }

    pub fn offset(&self, dx: i32, dy: i32) -> Self {
        Self { x: self.x + dx, y: self.y + dy, ..self.clone() }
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
        let (cw, ch) = ((x1 - x0) as u32, (y1 - y0) as u32);
        if self.mask.is_none() {
            return Some(Self::rect(x0, y0, cw, ch));
        }
        let mut mask = Vec::with_capacity((cw * ch) as usize);
        for py in y0..y1 {
            for px in x0..x1 {
                mask.push(self.contains(px, py));
            }
        }
        Self::from_mask(x0, y0, cw, ch, mask)
    }

    /// Combine `next` into `current`: replace it, add to it, or cut it away.
    pub fn combine(current: Option<&Selection>, next: Option<Selection>, op: SelectOp) -> Option<Selection> {
        let cur = match (op, current) {
            (SelectOp::Replace, _) | (SelectOp::Add, None) => return next,
            (SelectOp::Subtract, None) => return None,
            (_, Some(cur)) => cur,
        };
        let Some(next) = next else { return Some(cur.clone()) };
        let add = op == SelectOp::Add;
        let (x0, y0) = if add { (cur.x.min(next.x), cur.y.min(next.y)) } else { (cur.x, cur.y) };
        let (x1, y1) = if add {
            ((cur.x + cur.w as i32).max(next.x + next.w as i32), (cur.y + cur.h as i32).max(next.y + next.h as i32))
        } else {
            (cur.x + cur.w as i32, cur.y + cur.h as i32)
        };
        let (w, h) = ((x1 - x0) as u32, (y1 - y0) as u32);
        let mut mask = Vec::with_capacity((w * h) as usize);
        for py in y0..y1 {
            for px in x0..x1 {
                let (a, b) = (cur.contains(px, py), next.contains(px, py));
                mask.push(if add { a || b } else { a && !b });
            }
        }
        Selection::from_mask(x0, y0, w, h, mask)
    }

    /// The mask as a clip (opaque white = selected), so transforms can turn
    /// it the same way they turn the pixels.
    pub fn mask_clip(&self) -> Clip {
        let mut pixels = Vec::with_capacity((self.w * self.h) as usize);
        for py in self.y..self.y + self.h as i32 {
            for px in self.x..self.x + self.w as i32 {
                pixels.push(if self.contains(px, py) { RgbaColor::WHITE } else { RgbaColor::TRANSPARENT });
            }
        }
        Clip { w: self.w, h: self.h, pixels }
    }

    /// Selection of a clip's opaque pixels with its top-left at (x, y).
    pub fn from_clip_alpha(clip: &Clip, x: i32, y: i32) -> Option<Self> {
        Self::from_mask(x, y, clip.w, clip.h, clip.pixels.iter().map(|p| p.a > 0).collect())
    }
}

/// Ellipse inscribed in the box [x, x+w) x [y, y+h), clipped to the canvas.
/// Matches the filled shape the ellipse tool draws in the same box.
pub fn ellipse(x: i32, y: i32, w: i32, h: i32, doc_w: u32, doc_h: u32) -> Option<Selection> {
    if w <= 0 || h <= 0 {
        return None;
    }
    let x0 = x.max(0);
    let y0 = y.max(0);
    let x1 = (x as i64 + w as i64).min(doc_w as i64) as i32;
    let y1 = (y as i64 + h as i64).min(doc_h as i64) as i32;
    if x0 >= x1 || y0 >= y1 {
        return None;
    }
    let mut mask = Vec::with_capacity(((x1 - x0) * (y1 - y0)) as usize);
    for py in y0..y1 {
        for px in x0..x1 {
            mask.push(super::draw::in_ellipse(px, py, x, y, w, h));
        }
    }
    Selection::from_mask(x0, y0, (x1 - x0) as u32, (y1 - y0) as u32, mask)
}

/// Two colors count as the same for selecting when equal, or both fully transparent.
fn same_color(a: RgbaColor, b: RgbaColor) -> bool {
    a == b || (a.a == 0 && b.a == 0)
}

/// Magic wand on the active layer: the pixels connected to (x, y) (4-way)
/// that share its color, or every pixel of that color when `contiguous` is off.
pub fn magic_wand(doc: &CanvasDocument, x: i32, y: i32, contiguous: bool) -> Option<Selection> {
    let target = doc.get_pixel(x, y)?;
    let (w, h) = (doc.width as usize, doc.height as usize);
    let layer = &doc.active_layer_ref().pixels;
    let mut mask = vec![false; w * h];
    if !contiguous {
        for (m, p) in mask.iter_mut().zip(layer) {
            *m = same_color(*p, target);
        }
    } else {
        let mut stack = vec![(x as usize, y as usize)];
        mask[y as usize * w + x as usize] = true;
        while let Some((cx, cy)) = stack.pop() {
            let mut visit = |nx: usize, ny: usize| {
                let i = ny * w + nx;
                if !mask[i] && same_color(layer[i], target) {
                    mask[i] = true;
                    stack.push((nx, ny));
                }
            };
            if cx > 0 {
                visit(cx - 1, cy);
            }
            if cx + 1 < w {
                visit(cx + 1, cy);
            }
            if cy > 0 {
                visit(cx, cy - 1);
            }
            if cy + 1 < h {
                visit(cx, cy + 1);
            }
        }
    }
    Selection::from_mask(0, 0, doc.width, doc.height, mask)
}

/// Every pixel of the active layer with this color.
pub fn select_color(doc: &CanvasDocument, color: RgbaColor) -> Option<Selection> {
    let mask = doc.active_layer_ref().pixels.iter().map(|p| same_color(*p, color)).collect();
    Selection::from_mask(0, 0, doc.width, doc.height, mask)
}

/// Even-odd test: is (px, py) inside the polygon?
pub fn point_in_polygon(px: f32, py: f32, poly: &[(f32, f32)]) -> bool {
    let mut inside = false;
    let n = poly.len();
    if n < 3 {
        return false;
    }
    let mut j = n - 1;
    for i in 0..n {
        let (xi, yi) = poly[i];
        let (xj, yj) = poly[j];
        if (yi > py) != (yj > py) && px < (xj - xi) * (py - yi) / (yj - yi) + xi {
            inside = !inside;
        }
        j = i;
    }
    inside
}

/// Pixels of a `w` x `h` canvas whose centers lie inside the polygon.
/// Vertices are in canvas units: (0, 0) is the top-left corner of pixel (0, 0).
pub fn polygon(points: &[(f32, f32)], w: u32, h: u32) -> Option<Selection> {
    if points.len() < 3 {
        return None;
    }
    let mut mask = vec![false; (w as usize) * (h as usize)];
    for y in 0..h {
        for x in 0..w {
            mask[(y * w + x) as usize] = point_in_polygon(x as f32 + 0.5, y as f32 + 0.5, points);
        }
    }
    Selection::from_mask(0, 0, w, h, mask)
}

/// Lasso: the pixels inside the path drawn through these pixels, plus the
/// pixels the path itself crosses.
pub fn lasso(path: &[(i32, i32)], w: u32, h: u32) -> Option<Selection> {
    let poly: Vec<(f32, f32)> = path.iter().map(|&(x, y)| (x as f32 + 0.5, y as f32 + 0.5)).collect();
    let mut mask = vec![false; (w as usize) * (h as usize)];
    if poly.len() >= 3 {
        for y in 0..h {
            for x in 0..w {
                mask[(y * w + x) as usize] = point_in_polygon(x as f32 + 0.5, y as f32 + 0.5, &poly);
            }
        }
    }
    let mut closed = path.to_vec();
    if let Some(&first) = path.first() {
        closed.push(first);
    }
    for seg in closed.windows(2) {
        for (x, y) in super::tools::bresenham_line(seg[0].0, seg[0].1, seg[1].0, seg[1].1) {
            if x >= 0 && y >= 0 && (x as u32) < w && (y as u32) < h {
                mask[(y as u32 * w + x as u32) as usize] = true;
            }
        }
    }
    Selection::from_mask(0, 0, w, h, mask)
}

/// Pixels copied from one layer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Clip {
    pub w: u32,
    pub h: u32,
    pub pixels: Vec<RgbaColor>,
}

/// Copy the active layer's pixels inside `sel` (clamped to the canvas).
/// Unselected pixels inside the box come out transparent.
pub fn copy_region(doc: &CanvasDocument, sel: &Selection) -> Option<Clip> {
    let s = sel.clamped(doc.width, doc.height)?;
    let layer = &doc.active_layer_ref().pixels;
    let mut pixels = Vec::with_capacity((s.w * s.h) as usize);
    for y in s.y..s.y + s.h as i32 {
        for x in s.x..s.x + s.w as i32 {
            pixels.push(if s.contains(x, y) {
                layer[(y as u32 * doc.width + x as u32) as usize]
            } else {
                RgbaColor::TRANSPARENT
            });
        }
    }
    Some(Clip { w: s.w, h: s.h, pixels })
}

/// Clear the selected pixels of the active layer. Returns how many changed.
pub fn clear_region(doc: &mut CanvasDocument, sel: &Selection) -> u32 {
    let Some(s) = sel.clamped(doc.width, doc.height) else { return 0 };
    let w = doc.width;
    let layer = &mut doc.active_layer_mut().pixels;
    let mut n = 0;
    for y in s.y..s.y + s.h as i32 {
        for x in s.x..s.x + s.w as i32 {
            let p = &mut layer[(y as u32 * w + x as u32) as usize];
            if p.a != 0 && s.contains(x, y) {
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
        assert_eq!(s, Selection::rect(2, 1, 4, 3));
        assert!(s.contains(5, 3) && !s.contains(6, 3));
        assert_eq!(Selection::rect(-2, 6, 4, 4).clamped(8, 8), Some(Selection::rect(0, 6, 2, 2)));
        assert_eq!(Selection::rect(9, 0, 2, 2).clamped(8, 8), None);

        let mut doc = CanvasDocument::new_canvas(4, 4, RgbaColor::TRANSPARENT).unwrap();
        let red = RgbaColor::rgb(255, 0, 0);
        doc.set_pixel(1, 1, red);
        let clip = copy_region(&doc, &Selection::from_corners((1, 1), (2, 2))).unwrap();
        assert_eq!((clip.w, clip.h), (2, 2));
        assert_eq!(clip.pixels[0], red);
        let all = Selection::all(&doc);
        assert_eq!(clear_region(&mut doc, &all), 1);
        assert_eq!(stamp(&mut doc, &clip, -1, -1), 0, "the red pixel lands off-canvas");
        assert_eq!(stamp(&mut doc, &clip, 2, 2), 1);
        assert_eq!(doc.get_pixel(2, 2), Some(red));
    }

    #[test]
    fn mask_normalizes_and_combines() {
        // A mask covering its whole box is a plain rectangle; empty is nothing.
        assert_eq!(Selection::from_mask(1, 1, 2, 2, vec![true; 4]), Some(Selection::rect(1, 1, 2, 2)));
        assert_eq!(Selection::from_mask(0, 0, 2, 2, vec![false; 4]), None);
        // Trimmed to the selected pixels.
        let diag = Selection::from_mask(0, 0, 3, 3, vec![false, false, false, false, true, false, false, false, true]).unwrap();
        assert_eq!((diag.x, diag.y, diag.w, diag.h), (1, 1, 2, 2));
        assert!(!diag.is_rect() && diag.contains(2, 2) && !diag.contains(2, 1));
        assert_eq!(diag.count(), 2);

        let a = Selection::rect(0, 0, 2, 2);
        let b = Selection::rect(1, 1, 2, 2);
        let union = Selection::combine(Some(&a), Some(b.clone()), SelectOp::Add).unwrap();
        assert_eq!((union.x, union.y, union.w, union.h, union.count()), (0, 0, 3, 3, 7));
        assert!(!union.contains(2, 0));
        let cut = Selection::combine(Some(&a), Some(b.clone()), SelectOp::Subtract).unwrap();
        assert_eq!(cut.count(), 3);
        assert!(!cut.contains(1, 1) && cut.contains(0, 1));
        assert_eq!(Selection::combine(Some(&a), Some(a.clone()), SelectOp::Subtract), None);
        assert_eq!(Selection::combine(None, Some(b.clone()), SelectOp::Subtract), None);
        assert_eq!(Selection::combine(Some(&a), Some(b.clone()), SelectOp::Replace), Some(b.clone()));
        assert_eq!(Selection::combine(Some(&a), None, SelectOp::Add), Some(a.clone()));

        // Clamping crops the mask; the mask survives a clip round trip.
        let off = union.offset(-1, -1).clamped(8, 8).unwrap();
        assert_eq!(off, Selection::rect(0, 0, 2, 2));
        assert_eq!(Selection::from_clip_alpha(&union.mask_clip(), 0, 0), Some(union.clone()));

        // Masked copy and clear only touch selected pixels.
        let mut doc = CanvasDocument::new_canvas(3, 3, RgbaColor::WHITE).unwrap();
        let clip = copy_region(&doc, &diag).unwrap();
        assert_eq!(clip.pixels.iter().filter(|p| p.a > 0).count(), 2);
        assert_eq!(clear_region(&mut doc, &diag), 2);
        assert_eq!(doc.get_pixel(2, 1), Some(RgbaColor::WHITE));
    }

    #[test]
    fn magic_wand_and_select_by_color() {
        let mut doc = CanvasDocument::new_canvas(5, 3, RgbaColor::TRANSPARENT).unwrap();
        let red = RgbaColor::rgb(255, 0, 0);
        // Two red blobs split by a blue wall at x = 2.
        for y in 0..3 {
            doc.set_pixel(0, y, red);
            doc.set_pixel(1, y, red);
            doc.set_pixel(2, y, RgbaColor::rgb(0, 0, 255));
            doc.set_pixel(4, y, red);
        }
        let near = magic_wand(&doc, 0, 0, true).unwrap();
        assert_eq!(near, Selection::rect(0, 0, 2, 3));
        let all_red = magic_wand(&doc, 0, 0, false).unwrap();
        assert_eq!(all_red.count(), 9);
        assert!(all_red.contains(4, 1) && !all_red.contains(2, 1) && !all_red.contains(3, 1));
        assert_eq!(select_color(&doc, red), Some(all_red));
        assert_eq!(magic_wand(&doc, 3, 0, true), Some(Selection::rect(3, 0, 1, 3)), "transparent column");
        assert_eq!(magic_wand(&doc, 9, 9, true), None);
    }

    #[test]
    fn polygon_and_lasso_select_pixel_centers() {
        let tri = [(0.0, 0.0), (4.0, 0.0), (0.0, 4.0)];
        assert!(point_in_polygon(0.5, 0.5, &tri));
        assert!(!point_in_polygon(3.5, 3.5, &tri));
        assert!(!point_in_polygon(1.0, 1.0, &tri[..2]), "two points are no polygon");
        let sq = polygon(&[(1.0, 1.0), (3.0, 1.0), (3.0, 3.0), (1.0, 3.0)], 8, 8).unwrap();
        assert_eq!(sq, Selection::rect(1, 1, 2, 2));
        let t = polygon(&tri, 8, 8).unwrap();
        assert_eq!(t.count(), 6, "only centers strictly inside the diagonal");
        assert_eq!(polygon(&[(0.0, 0.0), (1.0, 1.0)], 8, 8), None);

        // A lasso around a 3x3 box includes its own path.
        let path = [(1, 1), (3, 1), (3, 3), (1, 3)];
        assert_eq!(lasso(&path, 8, 8), Some(Selection::rect(1, 1, 3, 3)));
        // A single click selects just that pixel.
        assert_eq!(lasso(&[(2, 2)], 8, 8), Some(Selection::rect(2, 2, 1, 1)));
    }
}
