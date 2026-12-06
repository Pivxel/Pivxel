//! Rotate, flip and scale a block of pixels (the selection) without
//! blurring: nearest-neighbor everywhere, and a RotSprite-style free rotation.

use super::palette::RgbaColor;
use super::selection::Clip;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Transform {
    Rotate90Cw,
    Rotate90Ccw,
    Rotate180,
    FlipH,
    FlipV,
    /// Rotate by this many degrees, clockwise. Grows the box to fit.
    Rotate(f32),
    /// Resize to exactly this size.
    ScaleTo(u32, u32),
}

/// Largest side either dimension may reach, so a bad scale can't eat memory.
pub const MAX_SIDE: u32 = 2048;

pub fn apply(clip: &Clip, op: Transform) -> Result<Clip, String> {
    match op {
        Transform::Rotate90Cw => Ok(rotate90(clip, true)),
        Transform::Rotate90Ccw => Ok(rotate90(clip, false)),
        Transform::Rotate180 => Ok(flip(&flip(clip, true), false)),
        Transform::FlipH => Ok(flip(clip, true)),
        Transform::FlipV => Ok(flip(clip, false)),
        Transform::Rotate(deg) => rotate_free(clip, deg),
        Transform::ScaleTo(w, h) => scale_to(clip, w, h),
    }
}

fn at(c: &Clip, x: u32, y: u32) -> RgbaColor {
    c.pixels[(y * c.w + x) as usize]
}

pub fn flip(c: &Clip, horizontal: bool) -> Clip {
    let mut pixels = Vec::with_capacity(c.pixels.len());
    for y in 0..c.h {
        for x in 0..c.w {
            let (sx, sy) = if horizontal { (c.w - 1 - x, y) } else { (x, c.h - 1 - y) };
            pixels.push(at(c, sx, sy));
        }
    }
    Clip { w: c.w, h: c.h, pixels }
}

pub fn rotate90(c: &Clip, clockwise: bool) -> Clip {
    let (nw, nh) = (c.h, c.w);
    let mut pixels = Vec::with_capacity(c.pixels.len());
    for y in 0..nh {
        for x in 0..nw {
            // Destination (x, y) came from this source pixel.
            let (sx, sy) = if clockwise { (y, c.h - 1 - x) } else { (c.w - 1 - y, x) };
            pixels.push(at(c, sx, sy));
        }
    }
    Clip { w: nw, h: nh, pixels }
}

/// Nearest-neighbor resize, sampling from the middle of each source block so
/// halving keeps the pixel you'd expect.
pub fn scale_to(c: &Clip, nw: u32, nh: u32) -> Result<Clip, String> {
    if nw == 0 || nh == 0 {
        return Err("Size must be at least 1x1".to_string());
    }
    if nw > MAX_SIDE || nh > MAX_SIDE {
        return Err(format!("Size can be at most {}x{}", MAX_SIDE, MAX_SIDE));
    }
    let mut pixels = Vec::with_capacity((nw * nh) as usize);
    for y in 0..nh {
        let sy = (((2 * y + 1) as u64 * c.h as u64) / (2 * nh as u64)) as u32;
        for x in 0..nw {
            let sx = (((2 * x + 1) as u64 * c.w as u64) / (2 * nw as u64)) as u32;
            pixels.push(at(c, sx.min(c.w - 1), sy.min(c.h - 1)));
        }
    }
    Ok(Clip { w: nw, h: nh, pixels })
}

/// Scale2x (EPX): doubles the image and keeps diagonal edges clean instead of
/// blocky. Out-of-range neighbors count as the pixel itself.
fn scale2x(c: &Clip) -> Clip {
    let (w, h) = (c.w as i64, c.h as i64);
    let get = |x: i64, y: i64, fallback: RgbaColor| -> RgbaColor {
        if x < 0 || y < 0 || x >= w || y >= h { fallback } else { c.pixels[(y * w + x) as usize] }
    };
    let mut pixels = vec![RgbaColor::TRANSPARENT; (c.w * 2 * c.h * 2) as usize];
    for y in 0..h {
        for x in 0..w {
            let p = get(x, y, RgbaColor::TRANSPARENT);
            let a = get(x, y - 1, p);
            let b = get(x + 1, y, p);
            let cc = get(x - 1, y, p);
            let d = get(x, y + 1, p);
            let (p1, p2, p3, p4) = if cc != b && a != d {
                (
                    if a == cc { a } else { p },
                    if a == b { b } else { p },
                    if d == cc { cc } else { p },
                    if d == b { d } else { p },
                )
            } else {
                (p, p, p, p)
            };
            let (ox, oy) = (x * 2, y * 2);
            let row = c.w as i64 * 2;
            pixels[(oy * row + ox) as usize] = p1;
            pixels[(oy * row + ox + 1) as usize] = p2;
            pixels[((oy + 1) * row + ox) as usize] = p3;
            pixels[((oy + 1) * row + ox + 1) as usize] = p4;
        }
    }
    Clip { w: c.w * 2, h: c.h * 2, pixels }
}

/// Rotate by any angle (clockwise degrees) the RotSprite way: enlarge with
/// Scale2x, rotate with nearest-neighbor, then shrink back. This keeps edges
/// crisp and avoids the broken lines a plain rotation leaves.
pub fn rotate_free(c: &Clip, degrees: f32) -> Result<Clip, String> {
    if !degrees.is_finite() {
        return Err("Angle must be a number".to_string());
    }
    let turns = degrees.rem_euclid(360.0);
    if turns.abs() < 1e-4 || (360.0 - turns).abs() < 1e-4 {
        return Ok(c.clone());
    }
    // Exact quarter turns stay lossless.
    for (target, op) in [(90.0, Transform::Rotate90Cw), (180.0, Transform::Rotate180), (270.0, Transform::Rotate90Ccw)] {
        if (turns - target).abs() < 1e-4 {
            return apply(c, op);
        }
    }

    // Enlarge by 2^k (k <= 3) while the work stays reasonable.
    let diag = ((c.w * c.w + c.h * c.h) as f32).sqrt();
    let mut big = c.clone();
    let mut factor = 1u32;
    while factor < 8 && ((diag * (factor * 2) as f32) as u64).pow(2) <= 16_000_000 {
        big = scale2x(&big);
        factor *= 2;
    }

    let rad = turns.to_radians();
    let (sin, cos) = rad.sin_cos();
    let (bw, bh) = (big.w as f32, big.h as f32);
    let out_w = (bw * cos.abs() + bh * sin.abs()).ceil() as u32;
    let out_h = (bw * sin.abs() + bh * cos.abs()).ceil() as u32;
    // Round the output up to a whole number of final pixels.
    let (out_w, out_h) = (out_w.div_ceil(factor) * factor, out_h.div_ceil(factor) * factor);
    if out_w / factor > MAX_SIDE || out_h / factor > MAX_SIDE {
        return Err("Rotated sprite would be too large".to_string());
    }

    let (cx_src, cy_src) = (bw / 2.0, bh / 2.0);
    let (cx_dst, cy_dst) = (out_w as f32 / 2.0, out_h as f32 / 2.0);
    let mut rotated = vec![RgbaColor::TRANSPARENT; (out_w * out_h) as usize];
    for y in 0..out_h {
        for x in 0..out_w {
            let (dx, dy) = (x as f32 + 0.5 - cx_dst, y as f32 + 0.5 - cy_dst);
            // Inverse of a clockwise rotation (screen y points down).
            let sx = dx * cos + dy * sin + cx_src;
            let sy = -dx * sin + dy * cos + cy_src;
            if sx >= 0.0 && sy >= 0.0 && sx < bw && sy < bh {
                rotated[(y * out_w + x) as usize] = big.pixels[(sy as u32 * big.w + sx as u32) as usize];
            }
        }
    }

    // Shrink: take the pixel in the middle of every factor x factor block.
    let (nw, nh) = (out_w / factor, out_h / factor);
    let mid = factor / 2;
    let mut pixels = Vec::with_capacity((nw * nh) as usize);
    for y in 0..nh {
        for x in 0..nw {
            pixels.push(rotated[((y * factor + mid) * out_w + x * factor + mid) as usize]);
        }
    }
    Ok(Clip { w: nw, h: nh, pixels })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clip(w: u32, h: u32, f: impl Fn(u32, u32) -> RgbaColor) -> Clip {
        let mut pixels = Vec::new();
        for y in 0..h {
            for x in 0..w {
                pixels.push(f(x, y));
            }
        }
        Clip { w, h, pixels }
    }

    #[test]
    fn quarter_turns_flips_and_scale() {
        let red = RgbaColor::rgb(255, 0, 0);
        // 3x2 with red at the top-left corner.
        let c = clip(3, 2, |x, y| if (x, y) == (0, 0) { red } else { RgbaColor::TRANSPARENT });
        let cw = rotate90(&c, true);
        assert_eq!((cw.w, cw.h), (2, 3));
        assert_eq!(at(&cw, 1, 0), red, "top-left goes to top-right when turning clockwise");
        let ccw = rotate90(&c, false);
        assert_eq!(at(&ccw, 0, 2), red, "top-left goes to bottom-left counter-clockwise");
        assert_eq!(rotate90(&cw, false), c);
        assert_eq!(at(&flip(&c, true), 2, 0), red);
        assert_eq!(at(&flip(&c, false), 0, 1), red);
        let up = scale_to(&c, 6, 4).unwrap();
        assert_eq!(at(&up, 1, 1), red);
        assert_eq!(at(&up, 2, 0), RgbaColor::TRANSPARENT);
        assert_eq!(scale_to(&up, 3, 2).unwrap(), c);
        assert!(scale_to(&c, 0, 3).is_err());
    }

    #[test]
    fn free_rotation_keeps_colors_exact() {
        let (a, b) = (RgbaColor::rgb(10, 20, 30), RgbaColor::rgb(200, 100, 50));
        let c = clip(6, 6, |x, _| if x < 3 { a } else { b });
        let r = rotate_free(&c, 30.0).unwrap();
        assert!(r.w >= 6 && r.h >= 6);
        assert!(r.pixels.iter().all(|p| p.a == 0 || *p == a || *p == b), "no blended colors");
        assert_eq!(rotate_free(&c, 90.0).unwrap(), rotate90(&c, true));
        assert_eq!(rotate_free(&c, 360.0).unwrap(), c);
        assert!(rotate_free(&c, f32::NAN).is_err());
    }
}
