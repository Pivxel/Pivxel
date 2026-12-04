//! A locked reference image shown under the canvas (GUI + previews).
//! It is never part of exports, layers or undo history.

use std::path::Path;

use super::layer::blend_over;
use super::palette::RgbaColor;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReferenceImage {
    pub path: String,
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<RgbaColor>,
    /// Canvas position of the reference's top-left pixel.
    pub x: i32,
    pub y: i32,
    /// 0..=255 multiplier applied when drawn under the canvas.
    pub opacity: u8,
    pub visible: bool,
}

pub fn load_png_pixels(path: &Path) -> Result<(u32, u32, Vec<RgbaColor>), String> {
    let img = image::open(path)
        .map_err(|e| format!("Failed to read image '{}': {}", path.display(), e))?
        .to_rgba8();
    let (w, h) = img.dimensions();
    let pixels = img
        .pixels()
        .map(|p| RgbaColor::new(p.0[0], p.0[1], p.0[2], p.0[3]))
        .collect();
    Ok((w, h, pixels))
}

impl ReferenceImage {
    pub fn load(path: &Path, x: i32, y: i32, opacity: u8) -> Result<Self, String> {
        let (width, height, pixels) = load_png_pixels(path)?;
        Ok(Self {
            path: path.display().to_string(),
            width,
            height,
            pixels,
            x,
            y,
            opacity,
            visible: true,
        })
    }

    /// Shrink (never enlarge) to fit inside a `w` x `h` canvas, keeping the aspect
    /// ratio, and center it. Downscaling averages pixels so detail stays readable.
    pub fn fit_to_canvas(&mut self, w: u32, h: u32) {
        if self.width > w || self.height > h {
            let s = (w as f64 / self.width as f64).min(h as f64 / self.height as f64);
            let nw = ((self.width as f64 * s).round() as u32).clamp(1, w);
            let nh = ((self.height as f64 * s).round() as u32).clamp(1, h);
            let raw: Vec<u8> = self.pixels.iter().flat_map(|c| [c.r, c.g, c.b, c.a]).collect();
            if let Some(img) = image::RgbaImage::from_raw(self.width, self.height, raw) {
                let small = image::imageops::resize(&img, nw, nh, image::imageops::FilterType::Triangle);
                self.pixels = small.pixels().map(|p| RgbaColor::new(p.0[0], p.0[1], p.0[2], p.0[3])).collect();
                self.width = nw;
                self.height = nh;
            }
        }
        self.x = (w as i32 - self.width as i32) / 2;
        self.y = (h as i32 - self.height as i32) / 2;
    }

    pub fn pixel(&self, x: u32, y: u32) -> RgbaColor {
        self.pixels[(y * self.width + x) as usize]
    }

    /// Reference pixels aligned to a canvas of `w` x `h`, opacity applied.
    pub fn aligned(&self, w: u32, h: u32) -> Vec<RgbaColor> {
        let mut out = vec![RgbaColor::TRANSPARENT; (w as usize) * (h as usize)];
        for cy in 0..h as i32 {
            let ry = cy - self.y;
            if ry < 0 || ry >= self.height as i32 {
                continue;
            }
            for cx in 0..w as i32 {
                let rx = cx - self.x;
                if rx < 0 || rx >= self.width as i32 {
                    continue;
                }
                let mut c = self.pixel(rx as u32, ry as u32);
                c.a = ((c.a as u32 * self.opacity as u32) / 255) as u8;
                out[(cy as usize) * (w as usize) + cx as usize] = c;
            }
        }
        out
    }
}

/// Composite `canvas` over an aligned reference (reference sits underneath).
pub fn under(canvas: &[RgbaColor], reference: &[RgbaColor]) -> Vec<RgbaColor> {
    canvas
        .iter()
        .zip(reference)
        .map(|(&top, &bottom)| blend_over(bottom, top))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn big_reference_shrinks_to_fit_and_centers() {
        let mut r = ReferenceImage {
            path: "x".into(),
            width: 200,
            height: 100,
            pixels: vec![RgbaColor::rgb(10, 20, 30); 200 * 100],
            x: 0,
            y: 0,
            opacity: 255,
            visible: true,
        };
        r.fit_to_canvas(32, 32);
        assert_eq!((r.width, r.height), (32, 16));
        assert_eq!((r.x, r.y), (0, 8));
        assert_eq!(r.pixels.len(), 32 * 16);
        let a = r.aligned(32, 32);
        assert_eq!(a[0], RgbaColor::TRANSPARENT);
        assert_eq!(a[8 * 32 + 5], RgbaColor::rgb(10, 20, 30));
    }
}
