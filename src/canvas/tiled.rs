//! Tiled mode: the canvas is shown repeated around itself to check that a
//! texture tiles seamlessly, and drawing on a copy paints the wrapped pixel.

use super::StudioState;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TiledMode {
    #[default]
    Off,
    /// 3x3 copies.
    Both,
    /// 3x1 copies (wraps left/right).
    X,
    /// 1x3 copies (wraps up/down).
    Y,
}

impl TiledMode {
    pub fn wraps_x(self) -> bool {
        matches!(self, TiledMode::Both | TiledMode::X)
    }

    pub fn wraps_y(self) -> bool {
        matches!(self, TiledMode::Both | TiledMode::Y)
    }

    pub fn is_on(self) -> bool {
        self != TiledMode::Off
    }

    /// Copies drawn on each side: (0 or 1, 0 or 1).
    pub fn copies(self) -> (i32, i32) {
        (self.wraps_x() as i32, self.wraps_y() as i32)
    }

    /// Wrap a point into a `w` x `h` canvas on the tiled axes.
    pub fn wrap(self, x: i32, y: i32, w: i32, h: i32) -> (i32, i32) {
        let x = if self.wraps_x() && w > 0 { x.rem_euclid(w) } else { x };
        let y = if self.wraps_y() && h > 0 { y.rem_euclid(h) } else { y };
        (x, y)
    }

    pub fn id(self) -> &'static str {
        match self {
            TiledMode::Off => "off",
            TiledMode::Both => "both",
            TiledMode::X => "x",
            TiledMode::Y => "y",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "off" | "none" | "false" => Some(TiledMode::Off),
            "both" | "xy" | "on" | "true" => Some(TiledMode::Both),
            "x" | "horizontal" => Some(TiledMode::X),
            "y" | "vertical" => Some(TiledMode::Y),
            _ => None,
        }
    }
}

impl StudioState {
    /// A canvas point wrapped into the canvas when tiled mode is on.
    pub fn wrap_point(&self, x: i32, y: i32) -> (i32, i32) {
        self.tiled.wrap(x, y, self.doc.width as i32, self.doc.height as i32)
    }
}

/// `pixels` (w x h) repeated `cx` times across and `cy` times down.
pub fn repeat_pixels<T: Copy>(pixels: &[T], w: u32, h: u32, cx: u32, cy: u32) -> Vec<T> {
    let (w, h) = (w as usize, h as usize);
    let mut out = Vec::with_capacity(pixels.len() * (cx * cy) as usize);
    for _ in 0..cy {
        for y in 0..h {
            let row = &pixels[y * w..(y + 1) * w];
            for _ in 0..cx {
                out.extend_from_slice(row);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::{RgbaColor, ToolController, ToolKind};

    #[test]
    fn wrap_coordinates_per_axis() {
        assert_eq!(TiledMode::Off.wrap(-1, 9, 8, 8), (-1, 9));
        assert_eq!(TiledMode::Both.wrap(-1, 9, 8, 8), (7, 1));
        assert_eq!(TiledMode::Both.wrap(-8, 16, 8, 8), (0, 0));
        assert_eq!(TiledMode::X.wrap(-1, 9, 8, 8), (7, 9));
        assert_eq!(TiledMode::Y.wrap(-1, -3, 8, 8), (-1, 5));
        assert_eq!(TiledMode::Both.copies(), (1, 1));
        assert_eq!(TiledMode::Y.copies(), (0, 1));
        assert_eq!(TiledMode::parse("X"), Some(TiledMode::X));
        assert_eq!(repeat_pixels(&[1, 2], 2, 1, 2, 2), vec![1, 2, 1, 2, 1, 2, 1, 2]);
    }

    #[test]
    fn strokes_past_the_edge_wrap_around() {
        let mut s = StudioState::new();
        s.apply_create_canvas(8, 8, RgbaColor::TRANSPARENT, false).unwrap();
        s.primary_color = RgbaColor::rgb(255, 0, 0);
        s.tiled = TiledMode::Both;
        let mut tc = ToolController::new();
        // Drag from inside the canvas out across the right edge into the copy.
        tc.begin_stroke(&mut s, ToolKind::Pencil, 6, 2);
        tc.continue_stroke(&mut s, ToolKind::Pencil, 9, 2);
        tc.end_stroke(&mut s);
        for x in [6, 7, 0, 1] {
            assert_eq!(s.doc.get_pixel(x, 2).unwrap().a, 255, "x={}", x);
        }
        assert_eq!(s.doc.get_pixel(2, 2).unwrap().a, 0);

        // A 3px brush at the corner paints all four corners.
        s.brush_size = 3;
        tc.begin_stroke(&mut s, ToolKind::Pencil, 0, 7);
        tc.end_stroke(&mut s);
        for (x, y) in [(7, 0), (0, 0), (1, 0), (7, 6), (1, 7)] {
            assert_eq!(s.doc.get_pixel(x, y).unwrap().a, 255, "({}, {})", x, y);
        }

        // Off: the same drag stops at the edge.
        s.tiled = TiledMode::Off;
        s.brush_size = 1;
        tc.begin_stroke(&mut s, ToolKind::Eraser, 6, 2);
        tc.continue_stroke(&mut s, ToolKind::Eraser, 9, 2);
        tc.end_stroke(&mut s);
        assert_eq!(s.doc.get_pixel(6, 2).unwrap().a, 0);
        assert_eq!(s.doc.get_pixel(0, 2).unwrap().a, 255);
    }

    #[test]
    fn bucket_fill_uses_wrapped_point() {
        let mut s = StudioState::new();
        s.apply_create_canvas(4, 4, RgbaColor::TRANSPARENT, false).unwrap();
        s.tiled = TiledMode::X;
        s.primary_color = RgbaColor::rgb(0, 0, 255);
        let mut tc = ToolController::new();
        tc.begin_stroke(&mut s, ToolKind::BucketFill, 5, 1);
        assert_eq!(s.doc.get_pixel(3, 3).unwrap(), RgbaColor::rgb(0, 0, 255));
    }
}
