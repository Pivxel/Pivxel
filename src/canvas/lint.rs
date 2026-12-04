//! Pixel-art cleanliness checks. Works on a flat RGBA buffer so it can run on
//! a single layer or a composited frame.

use std::collections::HashMap;

use serde::Serialize;

use super::palette::RgbaColor;

#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
pub struct LintIssue {
    pub kind: &'static str,
    pub x: u32,
    pub y: u32,
    pub hex: String,
    pub hint: String,
}

#[derive(Serialize, Debug, Clone)]
pub struct LintReport {
    pub color_count: usize,
    pub colors: Vec<(String, usize)>,
    pub issue_counts: HashMap<&'static str, usize>,
    pub issues: Vec<LintIssue>,
    pub truncated: bool,
}

pub struct LintOptions<'a> {
    pub palette: Option<&'a [RgbaColor]>,
    pub max_issues: usize,
}

const N8: [(i32, i32); 8] = [(-1, -1), (0, -1), (1, -1), (-1, 0), (1, 0), (-1, 1), (0, 1), (1, 1)];

pub fn lint(pixels: &[RgbaColor], w: u32, h: u32, opts: &LintOptions) -> LintReport {
    let (wi, hi) = (w as i32, h as i32);
    let at = |x: i32, y: i32| -> Option<RgbaColor> {
        if x < 0 || y < 0 || x >= wi || y >= hi {
            None
        } else {
            Some(pixels[(y * wi + x) as usize])
        }
    };
    let opaque = |x: i32, y: i32| at(x, y).map_or(false, |c| c.a > 0);

    let mut issues = Vec::new();
    let mut counts: HashMap<&'static str, usize> = HashMap::new();
    let mut usage: HashMap<RgbaColor, usize> = HashMap::new();

    let mut push = |issues: &mut Vec<LintIssue>, kind: &'static str, x: i32, y: i32, c: RgbaColor, hint: String| {
        *counts.entry(kind).or_insert(0) += 1;
        issues.push(LintIssue { kind, x: x as u32, y: y as u32, hex: c.to_hex(), hint });
    };

    for y in 0..hi {
        for x in 0..wi {
            let c = pixels[(y * wi + x) as usize];
            if c.a == 0 {
                continue;
            }
            *usage.entry(c).or_insert(0) += 1;

            // Stray: opaque pixel with no opaque 8-neighbour.
            if N8.iter().all(|(dx, dy)| !opaque(x + dx, y + dy)) {
                push(&mut issues, "stray_pixel", x, y, c, "isolated pixel with nothing around it".into());
                continue;
            }

            // Speck: differs from all 8 neighbours, which all share one color.
            let neigh: Vec<Option<RgbaColor>> = N8.iter().map(|(dx, dy)| at(x + dx, y + dy)).collect();
            if neigh.iter().all(|n| n.is_some()) {
                let first = neigh[0].unwrap();
                if first != c && neigh.iter().all(|n| *n == Some(first)) {
                    push(&mut issues, "speck", x, y, c, format!("single pixel inside a {} area", first.to_hex()));
                }
            }

            // Doubled corner ("L" step in a 1px line). P has a horizontal arm H and
            // a vertical arm V that touch diagonally, the pixel between them is
            // empty (so it's a line, not a filled area) and at least one arm turns
            // away instead of running straight (so it's a staircase, not a box corner).
            let same = |dx: i32, dy: i32| at(x + dx, y + dy) == Some(c);
            let same_n = N8.iter().filter(|&&(dx, dy)| same(dx, dy)).count();
            if same_n <= 3 {
                'outer: for hx in [-1, 1] {
                    for vy in [-1, 1] {
                        if same(hx, 0) && same(0, vy) && !same(hx, vy) && !same(-hx, 0) && !same(0, -vy) {
                            let h_straight = same(2 * hx, 0);
                            let v_straight = same(0, 2 * vy);
                            if !(h_straight && v_straight) {
                                push(&mut issues, "double_corner", x, y, c, "L-step in a 1px line; erasing this pixel keeps the line connected and cleaner".into());
                                break 'outer;
                            }
                        }
                    }
                }
            }

            if c.a < 255 {
                push(&mut issues, "semi_transparent", x, y, c, "partial alpha; most sprites want 0 or 255".into());
            }

            if let Some(pal) = opts.palette {
                if !pal.contains(&c) {
                    push(&mut issues, "off_palette", x, y, c, "color is not in the document palette".into());
                }
            }
        }
    }

    // Rare colors: used 1-2 times while the image has many colors – usually a
    // mis-click or a near-duplicate shade.
    let total: usize = usage.values().sum();
    if usage.len() > 4 && total > 32 {
        for (c, n) in usage.iter().filter(|(_, n)| **n <= 2) {
            if let Some(nearest) = usage
                .keys()
                .filter(|o| *o != c)
                .min_by_key(|o| color_dist(**o, *c))
            {
                if color_dist(*nearest, *c) < 40 * 40 * 3 {
                    for y in 0..hi {
                        for x in 0..wi {
                            if pixels[(y * wi + x) as usize] == *c {
                                push(&mut issues, "near_duplicate_color", x, y, *c, format!("used {}x, almost identical to {}", n, nearest.to_hex()));
                            }
                        }
                    }
                }
            }
        }
    }

    issues.sort_by_key(|i| (i.kind, i.y, i.x));
    let truncated = issues.len() > opts.max_issues;
    issues.truncate(opts.max_issues);
    let mut colors: Vec<(String, usize)> = usage.into_iter().map(|(c, n)| (c.to_hex(), n)).collect();
    colors.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    LintReport {
        color_count: colors.len(),
        colors,
        issue_counts: counts,
        issues,
        truncated,
    }
}

fn color_dist(a: RgbaColor, b: RgbaColor) -> u32 {
    let d = |x: u8, y: u8| (x as i32 - y as i32).pow(2) as u32;
    d(a.r, b.r) + d(a.g, b.g) + d(a.b, b.b)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grid(rows: &[&str]) -> (Vec<RgbaColor>, u32, u32) {
        let h = rows.len() as u32;
        let w = rows[0].len() as u32;
        let px = rows
            .iter()
            .flat_map(|r| r.chars())
            .map(|ch| match ch {
                'k' => RgbaColor::BLACK,
                'w' => RgbaColor::WHITE,
                _ => RgbaColor::TRANSPARENT,
            })
            .collect();
        (px, w, h)
    }

    fn kinds(rows: &[&str]) -> Vec<&'static str> {
        let (p, w, h) = grid(rows);
        lint(&p, w, h, &LintOptions { palette: None, max_issues: 100 })
            .issues
            .into_iter()
            .map(|i| i.kind)
            .collect()
    }

    #[test]
    fn finds_stray_speck_and_double_corner() {
        assert_eq!(kinds(&["k....", ".....", "..kk."]), vec!["stray_pixel"]);
        assert_eq!(kinds(&["www", "wkw", "www"]), vec!["speck"]);
        // A staircase with an L-corner at (2,1).
        let k = kinds(&["kkk....", "..kkk..", "....kkk"]);
        assert!(k.contains(&"double_corner"), "{:?}", k);
        // A box corner is fine.
        assert!(kinds(&["kkk", "k..", "k.."]).is_empty());
        // A clean 1px diagonal has no issues.
        assert!(kinds(&["kk....", "..kk..", "....kk"]).is_empty());
    }
}
