//! Measuring one piece of a drawing (an arm, a hand, a foot) and comparing it
//! with another one.
//!
//! A piece is the pixels of a zone that have one of the given colors. Its own
//! axes are `u` (across) and `w` (along), turned by `angle` degrees: at 0 the
//! piece hangs straight down and the axis points to `(-sin a, cos a)`, with y
//! growing downwards. All the math runs on coordinates relative to the corner of
//! the piece's bounding box, so moving a piece never changes a result.

use super::palette::RgbaColor;

/// Largest magnitude accepted for an angle, a coordinate or a distance.
pub const MAX_NUMBER: f64 = 100_000.0;
/// Largest side, in pixels, of a piece compared with a reference.
pub const MAX_COMPARE_SIDE: i32 = 256;
/// Thinnest slice, and shortest stretch, that widths are read from.
pub const MIN_SLICE: f64 = 0.01;

/// Spacing of the sample lattice.
const STEP: f64 = 0.25;
/// Where the 4 samples across a 1px strip sit around its center.
const SUB: [f64; 4] = [-0.375, -0.125, 0.125, 0.375];
/// Largest shift tried when laying a piece over its reference, in lattice steps.
const SHIFT: i64 = 6;

#[derive(Debug, Clone)]
pub struct Mask {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    bits: Vec<bool>,
}

impl Mask {
    /// The pixels inside `zone` (`[x, y, w, h]`, may leave the canvas) that have
    /// one of `colors` (none = any pixel that is not transparent). `None` when
    /// there are no such pixels.
    pub fn new(pixels: &[RgbaColor], width: u32, height: u32, zone: Option<[i32; 4]>, colors: Option<&[RgbaColor]>) -> Option<Mask> {
        let [zx, zy, zw, zh] = zone.map_or([0, 0, width as i64, height as i64], |z| z.map(i64::from));
        let (xs, ys) = (zx.max(0)..(zx + zw).min(width as i64), zy.max(0)..(zy + zh).min(height as i64));
        let mut found = Vec::new();
        for y in ys {
            for x in xs.clone() {
                let c = pixels[(y * width as i64 + x) as usize];
                if colors.map_or(c.a > 0, |list| list.contains(&c)) {
                    found.push((x as i32, y as i32));
                }
            }
        }
        let (x, y) = (found.iter().map(|p| p.0).min()?, found.iter().map(|p| p.1).min()?);
        let w = found.iter().map(|p| p.0).max()? - x + 1;
        let h = found.iter().map(|p| p.1).max()? - y + 1;
        let mut bits = vec![false; (w * h) as usize];
        for (px, py) in found {
            bits[((py - y) * w + px - x) as usize] = true;
        }
        Some(Mask { x, y, w, h, bits })
    }

    pub fn count(&self) -> usize {
        self.bits.iter().filter(|b| **b).count()
    }

    fn get(&self, x: i64, y: i64) -> bool {
        let (x, y) = (x - self.x as i64, y - self.y as i64);
        x >= 0 && y >= 0 && x < self.w as i64 && y < self.h as i64 && self.bits[(y * self.w as i64 + x) as usize]
    }

    /// Canvas coordinates of the set pixels.
    fn points(&self) -> impl Iterator<Item = (i64, i64)> + '_ {
        let w = self.w as usize;
        self.bits
            .iter()
            .enumerate()
            .filter(|(_, b)| **b)
            .map(move |(i, _)| (self.x as i64 + (i % w) as i64, self.y as i64 + (i / w) as i64))
    }
}

/// Snap to 1/1024 so that rounding noise never decides which pixel is hit.
fn snap(v: f64) -> f64 {
    (v * 1024.0).round() / 1024.0
}

fn lattice(i: i64) -> f64 {
    STEP * i as f64 + STEP / 2.0
}

/// Indices of the lattice points between `lo` and `hi`.
fn cells(lo: f64, hi: f64) -> (i64, i64) {
    (((lo - STEP / 2.0) / STEP).ceil() as i64, ((hi - STEP / 2.0) / STEP).floor() as i64)
}

/// Area of a unit pixel that lies less than `t` past its center along an axis
/// turned so that its |cos| and |sin| are `a <= b`.
fn area_before(t: f64, a: f64, b: f64) -> f64 {
    // How far the line has cut into the pixel, from the nearest corner.
    let depth = (a + b) / 2.0 - t.abs();
    let cut = if depth <= 0.0 {
        0.0
    } else if depth < a {
        depth * depth / (2.0 * a * b)
    } else {
        (depth - a / 2.0) / b
    };
    if t < 0.0 { cut } else { 1.0 - cut }
}

#[derive(Clone)]
pub struct Piece {
    pub mask: Mask,
    /// Pixels of the inner lines inside the same zone, for `lines`.
    pub line_mask: Option<Mask>,
    /// Degrees.
    pub angle: f64,
    /// True when the angle could not be read from the shape and 0 was used.
    pub angle_unclear: bool,
    cos: f64,
    sin: f64,
    /// Relative to the mask's corner.
    origin: [f64; 2],
    from: Option<f64>,
    to: Option<f64>,
}

/// How a piece is read: `angle`, `origin` (canvas coordinates, a pixel center is
/// an integer) and the stretch `[from, to)` along the axis.
#[derive(Debug, Clone, Copy, Default)]
pub struct Pose {
    pub angle: Option<f64>,
    pub origin: Option<[f64; 2]>,
    pub from: Option<f64>,
    pub to: Option<f64>,
}

/// A width and where it was found: distance along the axis and a point
/// relative to the mask's corner.
#[derive(Debug, Clone, Copy)]
pub struct Width {
    pub width: f64,
    pub at: f64,
    pub xy: [f64; 2],
}

#[derive(Debug, Clone, Copy)]
pub struct Sizes {
    pub length: f64,
    /// `None` when the stretch is too short to read it.
    pub tilt: Option<f64>,
    pub max: Width,
    pub min: Width,
    pub mean: f64,
}

/// One run of pixels across the piece; points are relative to the mask's corner.
#[derive(Debug, Clone, Copy)]
pub struct Run {
    pub length: f64,
    pub start: [f64; 2],
    pub end: [f64; 2],
}

/// Booleans on a rectangle of the lattice.
struct Grid {
    i0: i64,
    j0: i64,
    w: i64,
    h: i64,
    bits: Vec<bool>,
}

impl Grid {
    fn new((i0, i1): (i64, i64), (j0, j1): (i64, i64), mut f: impl FnMut(i64, i64) -> bool) -> Grid {
        let (w, h) = ((i1 - i0 + 1).max(0), (j1 - j0 + 1).max(0));
        let mut bits = Vec::with_capacity((w * h) as usize);
        for j in j0..j0 + h {
            bits.extend((i0..i0 + w).map(|i| f(i, j)));
        }
        Grid { i0, j0, w, h, bits }
    }

    fn get(&self, i: i64, j: i64) -> bool {
        let (i, j) = (i - self.i0, j - self.j0);
        i >= 0 && j >= 0 && i < self.w && j < self.h && self.bits[(j * self.w + i) as usize]
    }

    /// Share of set points in the 5x5 box around each point of the rectangle.
    fn blurred(&self, (i0, i1): (i64, i64), (j0, j1): (i64, i64)) -> Vec<f64> {
        let mut out = Vec::new();
        for j in j0..=j1 {
            for i in i0..=i1 {
                let n = (-2..=2).flat_map(|dj| (-2..=2).map(move |di| (di, dj))).filter(|&(di, dj)| self.get(i + di, j + dj)).count();
                out.push(n as f64 / 25.0);
            }
        }
        out
    }
}

impl Piece {
    pub fn new(mask: Mask, line_mask: Option<Mask>, pose: Pose) -> Result<Piece, String> {
        let numbers = [pose.angle, pose.from, pose.to, pose.origin.map(|o| o[0]), pose.origin.map(|o| o[1])];
        if numbers.iter().flatten().any(|v| !(v.abs() <= MAX_NUMBER)) {
            return Err(format!("angle, origin, from and to must be numbers up to {}", MAX_NUMBER));
        }
        if let (Some(from), Some(to)) = (pose.from, pose.to) {
            if from >= to {
                return Err(format!("from ({}) must be less than to ({})", from, to));
            }
        }
        let (angle, angle_unclear) = match pose.angle {
            Some(a) => (a, false),
            None => principal_angle(&mask).map_or((0.0, true), |a| (a, false)),
        };
        let (sin, cos) = angle.to_radians().sin_cos();
        let mut piece = Piece { mask, line_mask, angle, angle_unclear, cos, sin, origin: [0.0; 2], from: pose.from, to: pose.to };
        piece.origin = match pose.origin {
            Some(o) => [snap(o[0]) - piece.mask.x as f64, snap(o[1]) - piece.mask.y as f64],
            None => {
                // The middle of the piece's extent on its own axes.
                let [u0, u1, w0, w1] = piece.extent(&piece.mask);
                let (u, w) = ((u0 + u1) / 2.0, (w0 + w1) / 2.0);
                [snap(u * cos - w * sin), snap(u * sin + w * cos)]
            }
        };
        if !piece.centers().any(|w| piece.in_stretch(w)) {
            return Err("empty stretch: no pixel of the piece lies between from and to".into());
        }
        Ok(piece)
    }

    /// The same piece read from its other end. Only for a piece without a
    /// stretch: `from` and `to` are not turned.
    pub fn turned(&self) -> Piece {
        Piece { cos: -self.cos, sin: -self.sin, ..self.clone() }
    }

    pub fn origin(&self) -> [f64; 2] {
        self.origin
    }

    fn in_stretch(&self, w: f64) -> bool {
        self.from.map_or(true, |f| w >= f) && self.to.map_or(true, |t| w < t)
    }

    /// (u, w) of a point given relative to the mask's corner.
    fn project_exact(&self, x: f64, y: f64) -> (f64, f64) {
        let (x, y) = (x - self.origin[0], y - self.origin[1]);
        (x * self.cos + y * self.sin, y * self.cos - x * self.sin)
    }

    /// The same, snapped.
    fn project(&self, x: f64, y: f64) -> (f64, f64) {
        let (u, w) = self.project_exact(x, y);
        (snap(u), snap(w))
    }

    /// The point, relative to the mask's corner, at (u, w).
    fn point(&self, u: f64, w: f64) -> [f64; 2] {
        [self.origin[0] + u * self.cos - w * self.sin, self.origin[1] + u * self.sin + w * self.cos]
    }

    /// Whether the pixel under (u, w) is set in `mask` (the piece's or another one).
    fn hit(&self, mask: &Mask, u: f64, w: f64) -> bool {
        let [x, y] = self.point(u, w);
        let pixel = |v: f64| (snap(v) + 0.5).floor() as i64;
        mask.get(pixel(x) + self.mask.x as i64, pixel(y) + self.mask.y as i64)
    }

    fn relative<'a>(&'a self, mask: &'a Mask) -> impl Iterator<Item = (f64, f64)> + 'a {
        mask.points().map(move |(x, y)| ((x - self.mask.x as i64) as f64, (y - self.mask.y as i64) as f64))
    }

    /// `w` of every pixel center of the piece.
    fn centers(&self) -> impl Iterator<Item = f64> + '_ {
        self.relative(&self.mask).map(move |(x, y)| self.project(x, y).1)
    }

    /// `[u_min, u_max, w_min, w_max]` of the pixel centers of `mask`.
    fn extent(&self, mask: &Mask) -> [f64; 4] {
        let start = [f64::MAX, f64::MIN, f64::MAX, f64::MIN];
        self.relative(mask).fold(start, |[u0, u1, w0, w1], (x, y)| {
            let (u, w) = self.project(x, y);
            [u0.min(u), u1.max(u), w0.min(w), w1.max(w)]
        })
    }

    /// Length, widths and tilt. `slice` is the thickness of the window that
    /// slides along the axis to read widths.
    pub fn sizes(&self, slice: Option<f64>) -> Result<Sizes, String> {
        let spread = self.cos.abs() + self.sin.abs();
        let usual = 2.0 * spread;
        let slice = slice.unwrap_or(usual);
        if !(slice >= MIN_SLICE && slice <= MAX_NUMBER) {
            return Err(format!("slice must be between {} and {}", MIN_SLICE, MAX_NUMBER));
        }
        // Pixel centers as (w, u), sorted along the axis, and the running sum of u.
        let mut centers: Vec<(f64, f64)> = self.relative(&self.mask).map(|(x, y)| self.project_exact(x, y)).map(|(u, w)| (w, u)).collect();
        centers.sort_unstable_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
        let mut sum = vec![0.0];
        for (_, u) in &centers {
            sum.push(sum[sum.len() - 1] + u);
        }

        // The stretch ends at the edges of the piece at most.
        let half = spread / 2.0;
        let lo = (centers[0].0 - half).max(self.from.unwrap_or(f64::MIN));
        let hi = (centers[centers.len() - 1].0 + half).min(self.to.unwrap_or(f64::MAX));
        let len = hi - lo;
        if !(len >= MIN_SLICE - 1e-9) {
            return Err(format!("empty stretch: to must be at least {} past from", MIN_SLICE));
        }

        // Area of the piece before distance `t`, and the sum of u weighted by it.
        // Only the pixels that `t` crosses need their area worked out.
        let (a, b) = (self.cos.abs().min(self.sin.abs()), self.cos.abs().max(self.sin.abs()));
        let before = |t: f64| {
            let first = centers.partition_point(|c| c.0 <= t - half);
            let crossed = centers[first..].iter().take_while(|c| c.0 < t + half);
            crossed.fold((first as f64, sum[first]), |(area, us), &(w, u)| {
                let part = area_before(t - w, a, b);
                (area + part, us + u * part)
            })
        };

        let starts = |thick: f64| (0..=((len - thick) / STEP + 1e-9).floor() as usize).map(move |i| lo + STEP * i as f64);
        // Area of a window and the `u` of its center; a sliver has no reliable center.
        let window = |start: f64, thick: f64| {
            let ((area0, us0), (area1, us1)) = (before(start), before(start + thick));
            let area = area1 - area0;
            (area, (area > 1e-6).then(|| (us1 - us0) / area))
        };

        let thick = slice.min(len);
        let (mut max, mut min): (Option<Width>, Option<Width>) = (None, None);
        for start in starts(thick) {
            let (area, u) = window(start, thick);
            let at = start + thick / 2.0;
            let width = Width { width: area / thick, at, xy: self.point(u.unwrap_or(0.0), at) };
            // The margin keeps the first of several equal widths despite rounding.
            if max.map_or(true, |m| width.width > m.width + 1e-9) {
                max = Some(width);
            }
            if min.map_or(true, |m| width.width < m.width - 1e-9) {
                min = Some(width);
            }
        }

        // Read with the usual window: a thick slice would hide the tilt.
        let tilt = (len >= 2.0 * usual - 1e-9).then(|| {
            let middles: Vec<(f64, f64)> = starts(usual).filter_map(|start| Some((start + usual / 2.0, window(start, usual).1?))).collect();
            self.angle - slope(&middles).atan().to_degrees()
        });

        let (a, b) = self.centers().filter(|&w| self.in_stretch(w)).fold((f64::MAX, f64::MIN), |(a, b), w| (a.min(w), b.max(w)));
        Ok(Sizes {
            length: b - a + 1.0,
            tilt,
            max: max.expect("at least one window"),
            min: min.expect("at least one window"),
            mean: (before(hi).0 - before(lo).0) / len,
        })
    }

    /// Runs of `mask` across the piece, in a 1px strip at distance `at`.
    pub fn runs(&self, mask: &Mask, at: f64) -> Result<Vec<Run>, String> {
        if !(at.abs() <= MAX_NUMBER) {
            return Err(format!("runs_at must be a number up to {}", MAX_NUMBER));
        }
        let [u0, u1, ..] = self.extent(mask);
        let (i0, i1) = cells(u0 - 1.0, u1 + 1.0);
        let mut runs = Vec::new();
        let mut start = None;
        for i in i0..=i1 + 1 {
            let on = i <= i1 && SUB.iter().filter(|&&d| self.hit(mask, lattice(i), at + d)).count() >= 3;
            match (on, start) {
                (true, None) => start = Some(i),
                (false, Some(s)) => {
                    let (a, b) = (lattice(s) - STEP / 2.0, lattice(i - 1) + STEP / 2.0);
                    runs.push(Run { length: b - a, start: self.point(a, at), end: self.point(b, at) });
                    start = None;
                }
                _ => {}
            }
        }
        Ok(runs)
    }

    /// The piece standing upright, `flip` = -1 mirrors it.
    fn upright(&self, flip: f64) -> Grid {
        let half = 0.5 * (self.cos.abs() + self.sin.abs());
        let [u0, u1, w0, w1] = self.extent(&self.mask);
        let (a, b) = (flip * (u0 - half), flip * (u1 + half));
        Grid::new(cells(a.min(b), a.max(b)), cells(w0 - half, w1 + half), |i, j| {
            self.in_stretch(lattice(j)) && self.hit(&self.mask, flip * lattice(i), lattice(j))
        })
    }

    fn check_compare_size(&self) -> Result<(), String> {
        if self.mask.w > MAX_COMPARE_SIDE || self.mask.h > MAX_COMPARE_SIDE {
            return Err(format!("A piece of {}x{} is too big to compare (limit {} px a side)", self.mask.w, self.mask.h, MAX_COMPARE_SIDE));
        }
        Ok(())
    }

    /// Overlap (intersection over union, 0..100) of this piece with `reference`,
    /// both upright, and how far this piece sits from the reference when they fit
    /// best, along its own (u, w).
    pub fn contour(&self, reference: &Piece, mirror: bool) -> Result<(f64, [f64; 2]), String> {
        self.check_compare_size()?;
        reference.check_compare_size()?;
        let a = self.upright(if mirror { -1.0 } else { 1.0 });
        let b = reference.upright(1.0);
        let set: Vec<(i64, i64)> = (0..b.bits.len() as i64).filter(|&n| b.bits[n as usize]).map(|n| (b.i0 + n % b.w, b.j0 + n / b.w)).collect();
        let mine = a.bits.iter().filter(|b| **b).count();
        for (n, who) in [(mine, ""), (set.len(), "reference: ")] {
            if n == 0 {
                return Err(format!("{}the stretch is too thin to compare: no sample of the piece falls between from and to", who));
            }
        }
        let total = mine + set.len();
        let mut best = (-1.0, 0, 0);
        for k in -SHIFT..=SHIFT {
            for l in -SHIFT..=SHIFT {
                let both = set.iter().filter(|&&(i, j)| a.get(i + k, j + l)).count();
                let share = both as f64 / (total - both).max(1) as f64;
                let closer = k * k + l * l < best.1 * best.1 + best.2 * best.2;
                if share > best.0 || (share == best.0 && closer) {
                    best = (share, k, l);
                }
            }
        }
        let across = if mirror { -best.1 } else { best.1 };
        Ok((best.0 * 100.0, [across as f64 * STEP, best.2 as f64 * STEP]))
    }

    /// Correlation (x100) of the inner lines with those of `reference`, over the
    /// reference's rectangle. `None` when there are no lines to compare.
    pub fn lines(&self, reference: &Piece, mirror: bool) -> Result<Option<f64>, String> {
        self.check_compare_size()?;
        reference.check_compare_size()?;
        let (Some(mine), Some(theirs)) = (&self.line_mask, &reference.line_mask) else {
            return Ok(None);
        };
        let flip = if mirror { -1.0 } else { 1.0 };
        let half = 0.5 * (reference.cos.abs() + reference.sin.abs());
        let [u0, u1, w0, w1] = reference.extent(&reference.mask);
        let w0 = reference.from.map_or(w0 - half, |f| f.max(w0 - half));
        let w1 = reference.to.map_or(w1 + half, |t| t.min(w1 + half));
        let (is, js) = (cells(u0 - half, u1 + half), cells(w0, w1));
        let wider = |(a, b): (i64, i64), by: i64| (a - by, b + by);

        let b = Grid::new(wider(is, 2), wider(js, 2), |i, j| reference.hit(theirs, lattice(i), lattice(j))).blurred(is, js);
        let a = Grid::new(wider(is, SHIFT + 2), wider(js, SHIFT + 2), |i, j| self.hit(mine, flip * lattice(i), lattice(j)))
            .blurred(wider(is, SHIFT), wider(js, SHIFT));
        let (w, h) = ((is.1 - is.0 + 1).max(0) as usize, (js.1 - js.0 + 1).max(0) as usize);
        let row = w + 2 * SHIFT as usize;
        let mut best: Option<f64> = None;
        for k in (0..=2 * SHIFT as usize).step_by(2) {
            for l in (0..=2 * SHIFT as usize).step_by(2) {
                let shifted = (0..h).flat_map(|j| a[(j + l) * row + k..][..w].iter().copied());
                if let Some(r) = pearson(shifted, &b) {
                    best = Some(best.map_or(r, |v| v.max(r)));
                }
            }
        }
        Ok(best.map(|r| r * 100.0))
    }
}

/// Principal axis of the pixel centers, in (-90, 90]. `None` when the shape is
/// about as wide as it is long.
fn principal_angle(mask: &Mask) -> Option<f64> {
    let points: Vec<(f64, f64)> = mask.points().map(|(x, y)| ((x - mask.x as i64) as f64, (y - mask.y as i64) as f64)).collect();
    let n = points.len() as f64;
    let (mx, my) = points.iter().fold((0.0, 0.0), |(a, b), p| (a + p.0 / n, b + p.1 / n));
    let (xx, yy, xy) = points.iter().fold((0.0, 0.0, 0.0), |(xx, yy, xy), p| {
        let (x, y) = (p.0 - mx, p.1 - my);
        (xx + x * x, yy + y * y, xy + x * y)
    });
    let (mid, half) = ((xx + yy) / 2.0, ((xx - yy) / 2.0).hypot(xy));
    // Ratio of the deviations below 1.3.
    if mid + half <= 0.0 || mid + half < 1.3 * 1.3 * (mid - half) {
        return None;
    }
    let angle = 0.5 * (2.0 * xy).atan2(xx - yy).to_degrees() - 90.0;
    Some(if angle <= -90.0 { angle + 180.0 } else { angle })
}

/// Least-squares slope of `u` against `w`.
fn slope(points: &[(f64, f64)]) -> f64 {
    let n = points.len() as f64;
    let (mw, mu) = points.iter().fold((0.0, 0.0), |(a, b), p| (a + p.0 / n, b + p.1 / n));
    let (top, bottom) = points.iter().fold((0.0, 0.0), |(a, b), p| (a + (p.0 - mw) * (p.1 - mu), b + (p.0 - mw) * (p.0 - mw)));
    if bottom > 0.0 {
        top / bottom
    } else {
        0.0
    }
}

fn pearson(a: impl Iterator<Item = f64> + Clone, b: &[f64]) -> Option<f64> {
    let n = b.len() as f64;
    let (ma, mb) = (a.clone().sum::<f64>() / n, b.iter().sum::<f64>() / n);
    let (ab, aa, bb) = a.zip(b).fold((0.0, 0.0, 0.0), |(ab, aa, bb), (x, y)| {
        let (x, y) = (x - ma, y - mb);
        (ab + x * y, aa + x * x, bb + y * y)
    });
    (aa > 1e-12 && bb > 1e-12).then(|| ab / (aa * bb).sqrt())
}

#[cfg(test)]
mod tests {
    use super::*;

    const W: u32 = 80;

    /// A canvas with the pixels whose (u, w) around `center` pass `inside`.
    fn draw(center: [f64; 2], angle: f64, inside: impl Fn(f64, f64) -> bool) -> Vec<RgbaColor> {
        let (s, c) = angle.to_radians().sin_cos();
        let mut out = vec![RgbaColor::TRANSPARENT; (W * W) as usize];
        for y in 0..W {
            for x in 0..W {
                let (dx, dy) = (x as f64 - center[0], y as f64 - center[1]);
                if inside(snap(dx * c + dy * s), snap(dy * c - dx * s)) {
                    out[(y * W + x) as usize] = RgbaColor::WHITE;
                }
            }
        }
        out
    }

    fn piece(pixels: &[RgbaColor], pose: Pose) -> Piece {
        Piece::new(Mask::new(pixels, W, W, None, None).unwrap(), None, pose).unwrap()
    }

    #[test]
    fn rectangles_at_several_angles_measure_their_size() {
        let (width, length) = (8.0, 24.0);
        for angle in [0.0, 10.0, 17.0, 30.0, 45.0, 60.0, 75.0, 90.0, -20.0, -45.0, -73.0] {
            // The width is the covered area; the length counts pixel centres
            // plus one, so the ends are half a pixel short of the length.
            let pixels = draw([40.5, 40.5], angle, |u, w| u.abs() <= width / 2.0 && w.abs() <= (length - 1.0) / 2.0);
            let whole = piece(&pixels, Pose::default());
            assert!(!whole.angle_unclear);
            assert!((whole.angle - angle).abs() <= 3.0, "angle {}: read {}", angle, whole.angle);
            let sizes = whole.sizes(None).unwrap();
            assert!((sizes.length - length).abs() <= 0.5, "angle {}: length {}", angle, sizes.length);
            let tilt = sizes.tilt.unwrap();
            assert!((tilt - angle).abs() <= 3.0, "angle {}: tilt {}", angle, tilt);

            let middle = piece(&pixels, Pose { angle: Some(angle), origin: Some([40.5, 40.5]), from: Some(-7.0), to: Some(7.0) });
            let sizes = middle.sizes(None).unwrap();
            for (name, value) in [("max", sizes.max.width), ("min", sizes.min.width), ("mean", sizes.mean)] {
                assert!((value - width).abs() <= 0.5, "angle {}: width {} {}", angle, name, value);
            }

            // The tilt is still found when the given angle is off.
            let off = piece(&pixels, Pose { angle: Some(angle + 8.0), origin: Some([40.5, 40.5]), from: Some(-7.0), to: Some(7.0) });
            let tilt = off.sizes(None).unwrap().tilt.unwrap();
            assert!((tilt - angle).abs() <= 3.0, "angle {}: tilt {} from an angle 8 off", angle, tilt);
        }
    }

    #[test]
    fn a_diagonal_band_is_not_wider_than_its_area() {
        // Diagonal rows of 7 and 8 pixels, sqrt(1/2) apart.
        let width = 7.5 * 2f64.sqrt();
        for angle in [45.0, -45.0] {
            let pixels = draw([40.0, 40.0], angle, |u, w| u.abs() <= 5.0 && w.abs() <= 14.0);
            for shift in [0.0, 0.1, 0.3] {
                let pose = Pose { angle: Some(angle), origin: Some([40.0, 40.0]), from: Some(shift - 9.0), to: Some(shift + 9.0) };
                let sizes = piece(&pixels, pose).sizes(None).unwrap();
                assert!((sizes.max.width - width).abs() < 1e-3, "angle {}: max {}", angle, sizes.max.width);
                assert!((sizes.min.width - width).abs() < 1e-3, "angle {}: min {}", angle, sizes.min.width);
            }
        }
    }

    #[test]
    fn widths_match_a_fine_brute_force_count() {
        const FINE: i32 = 64;
        // Lopsided: a stem with a wider foot.
        let pixels = draw([20.0, 20.0], 0.0, |u, w| (-2.0..=1.0).contains(&u) && w.abs() <= 5.0 || (1.0..=4.0).contains(&u) && (2.0..=5.0).contains(&w));
        for angle in [0.0, 90.0, 45.0, 0.01, 17.0, -45.0, -120.0] {
            let (from, to, thick) = (-4.1, 4.3, 2.3);
            let piece = piece(&pixels, Pose { angle: Some(angle), origin: Some([20.0, 20.0]), from: Some(from), to: Some(to) });
            let sizes = piece.sizes(Some(thick)).unwrap();

            let (sin, cos) = f64::to_radians(angle).sin_cos();
            let mut ws = Vec::new();
            for (x, y) in piece.mask.points() {
                for n in 0..FINE * FINE {
                    let sub = |i: i32| (i as f64 + 0.5) / FINE as f64 - 0.5;
                    let (dx, dy) = (x as f64 - 20.0 + sub(n % FINE), y as f64 - 20.0 + sub(n / FINE));
                    ws.push(dy * cos - dx * sin);
                }
            }
            // The stretch is cut at the edges of the piece.
            let half = (sin.abs() + cos.abs()) / 2.0;
            let centers = || piece.mask.points().map(|(x, y)| (y as f64 - 20.0) * cos - (x as f64 - 20.0) * sin);
            let (from, to) = (from.max(centers().fold(f64::MAX, f64::min) - half), to.min(centers().fold(f64::MIN, f64::max) + half));
            let width = |lo: f64, hi: f64| ws.iter().filter(|w| (lo..hi).contains(*w)).count() as f64 / (FINE * FINE) as f64 / (hi - lo);
            let windows: Vec<f64> = (0..).map(|i| from + 0.25 * i as f64).take_while(|s| s + thick <= to).map(|s| width(s, s + thick)).collect();
            let (max, min) = (windows.iter().copied().fold(f64::MIN, f64::max), windows.iter().copied().fold(f64::MAX, f64::min));
            for (name, value, brute) in [("max", sizes.max.width, max), ("min", sizes.min.width, min), ("mean", sizes.mean, width(from, to))] {
                assert!((value - brute).abs() < 0.05, "angle {}: {} {} but counted {}", angle, name, value, brute);
            }
        }
    }

    #[test]
    fn round_shapes_have_no_angle_and_lines_have_one() {
        let square = draw([20.0, 20.0], 0.0, |u, w| u.abs() <= 3.0 && w.abs() <= 3.0);
        let read = piece(&square, Pose::default());
        assert!(read.angle_unclear);
        assert_eq!(read.angle, 0.0);
        let flat = draw([20.0, 20.0], 0.0, |u, w| u.abs() <= 8.0 && w == 0.0);
        assert!((piece(&flat, Pose::default()).angle - 90.0).abs() < 1e-9);
    }

    #[test]
    fn zones_may_leave_the_canvas() {
        let pixels = vec![RgbaColor::BLACK; 16];
        let mask = Mask::new(&pixels, 4, 4, Some([-2, 2, 4, i32::MAX]), None).unwrap();
        assert_eq!((mask.x, mask.y, mask.w, mask.h, mask.count()), (0, 2, 2, 2, 4));
        assert!(Mask::new(&pixels, 4, 4, Some([i32::MAX, i32::MIN, i32::MAX, i32::MAX]), None).is_none());
        assert!(Mask::new(&pixels, 4, 4, None, Some(&[RgbaColor::WHITE])).is_none());
    }
}
