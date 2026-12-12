//! Import a sprite sheet PNG as an animation: one frame per grid cell, or the
//! frame rects, durations and tags from a JSON file next to it in Aseprite's
//! (or TexturePacker's) "array" or "hash" layout, which is what
//! `export::sprite_sheet_json` writes.

use std::path::{Path, PathBuf};

use serde::de::{Deserializer, MapAccess, SeqAccess, Visitor};
use serde::Deserialize;
use serde_json::Value;

use crate::canvas::reference::load_png_pixels;
use crate::canvas::tags::{MAX_FRAME_MS, MIN_FRAME_MS};
use crate::canvas::{CanvasDocument, Frame, Layer, RgbaColor, TagDirection, MAX_CANVAS_SIZE};

/// Most frames one import creates.
pub const MAX_IMPORT_FRAMES: usize = 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SheetImage {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<RgbaColor>,
}

impl SheetImage {
    pub fn load(path: &Path) -> Result<Self, String> {
        let (width, height, pixels) = load_png_pixels(path)?;
        Ok(Self { width, height, pixels })
    }

    /// Transparent outside the image.
    fn get(&self, x: i64, y: i64) -> RgbaColor {
        if x < 0 || y < 0 || x >= self.width as i64 || y >= self.height as i64 {
            return RgbaColor::TRANSPARENT;
        }
        self.pixels[(y as usize) * (self.width as usize) + x as usize]
    }
}

/// A regular grid of cells: `offset` to the first cell, `padding` between cells.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GridSpec {
    pub frame_w: u32,
    pub frame_h: u32,
    pub offset_x: u32,
    pub offset_y: u32,
    pub pad_x: u32,
    pub pad_y: u32,
}

impl GridSpec {
    /// Columns and rows of whole cells that fit in a `w` x `h` image.
    pub fn counts(&self, w: u32, h: u32) -> (u32, u32) {
        let fit = |size: u32, off: u32, cell: u32, pad: u32| -> u32 {
            let usable = size.saturating_sub(off);
            if cell == 0 || usable < cell {
                0
            } else {
                (usable - cell) / (cell + pad) + 1
            }
        };
        (fit(w, self.offset_x, self.frame_w, self.pad_x), fit(h, self.offset_y, self.frame_h, self.pad_y))
    }

    /// The cell size that splits a `w` x `h` image into `cols` x `rows`.
    pub fn from_cells(w: u32, h: u32, cols: u32, rows: u32, offset: (u32, u32), pad: (u32, u32)) -> Option<Self> {
        if cols == 0 || rows == 0 {
            return None;
        }
        let cell = |size: u32, off: u32, n: u32, p: u32| size.checked_sub(off)?.checked_sub(p.checked_mul(n - 1)?).map(|r| r / n);
        let frame_w = cell(w, offset.0, cols, pad.0).filter(|&v| v > 0)?;
        let frame_h = cell(h, offset.1, rows, pad.1).filter(|&v| v > 0)?;
        Some(Self { frame_w, frame_h, offset_x: offset.0, offset_y: offset.1, pad_x: pad.0, pad_y: pad.1 })
    }

    /// Every whole cell, row by row.
    pub fn layout(&self, w: u32, h: u32) -> SheetLayout {
        let (cols, rows) = self.counts(w, h);
        let mut frames = Vec::with_capacity((cols * rows) as usize);
        for r in 0..rows {
            for c in 0..cols {
                frames.push(SheetFrame::plain(
                    self.offset_x + c * (self.frame_w + self.pad_x),
                    self.offset_y + r * (self.frame_h + self.pad_y),
                    self.frame_w,
                    self.frame_h,
                ));
            }
        }
        SheetLayout { frames, tags: Vec::new(), scale: 1 }
    }
}

/// One frame's rectangle on the sheet and where it goes in the sprite.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SheetFrame {
    pub x: u32,
    pub y: u32,
    /// Size of the sprite part (before any rotation on the sheet).
    pub w: u32,
    pub h: u32,
    /// TexturePacker-style: stored rotated 90 degrees clockwise on the sheet.
    pub rotated: bool,
    /// Trimmed sprites: where the rect sits inside the full frame.
    pub dest_x: u32,
    pub dest_y: u32,
    /// Full (untrimmed) frame size.
    pub source_w: u32,
    pub source_h: u32,
    pub duration_ms: Option<u32>,
}

impl SheetFrame {
    pub fn plain(x: u32, y: u32, w: u32, h: u32) -> Self {
        Self { x, y, w, h, rotated: false, dest_x: 0, dest_y: 0, source_w: w, source_h: h, duration_ms: None }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SheetTag {
    pub name: String,
    pub from: usize,
    pub to: usize,
    pub direction: TagDirection,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SheetLayout {
    pub frames: Vec<SheetFrame>,
    pub tags: Vec<SheetTag>,
    /// Export scale from the JSON meta ("2" = every sprite pixel is 2x2 on the sheet).
    pub scale: u32,
}

// ---------- JSON ----------

/// `frames` as an array, or as an object whose key order is kept (serde_json
/// sorts objects otherwise, which would put "walk 10" before "walk 2").
struct OrderedFrames(Vec<Value>);

impl<'de> Deserialize<'de> for OrderedFrames {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V;
        impl<'de> Visitor<'de> for V {
            type Value = OrderedFrames;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("an array or object of frames")
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<OrderedFrames, A::Error> {
                let mut out = Vec::new();
                while let Some(v) = seq.next_element::<Value>()? {
                    out.push(v);
                }
                Ok(OrderedFrames(out))
            }
            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<OrderedFrames, A::Error> {
                let mut out = Vec::new();
                while let Some((_, v)) = map.next_entry::<String, Value>()? {
                    out.push(v);
                }
                Ok(OrderedFrames(out))
            }
        }
        d.deserialize_any(V)
    }
}

#[derive(Deserialize)]
struct SheetJson {
    frames: OrderedFrames,
    #[serde(default)]
    meta: Value,
}

fn num(v: &Value, key: &str) -> Option<u32> {
    let n = &v[key];
    n.as_u64().or_else(|| n.as_f64().filter(|f| *f >= 0.0).map(|f| f.round() as u64)).and_then(|n| u32::try_from(n).ok())
}

/// Read Aseprite / TexturePacker sprite-sheet JSON (array or hash).
pub fn parse_sheet_json(text: &str) -> Result<SheetLayout, String> {
    let root: SheetJson = serde_json::from_str(text).map_err(|e| format!("Not a sprite-sheet JSON: {}", e))?;
    let mut frames = Vec::with_capacity(root.frames.0.len());
    for (i, f) in root.frames.0.iter().enumerate() {
        let r = &f["frame"];
        let (Some(x), Some(y), Some(w), Some(h)) = (num(r, "x"), num(r, "y"), num(r, "w"), num(r, "h")) else {
            return Err(format!("Frame {} has no frame {{x, y, w, h}} rect", i));
        };
        if w == 0 || h == 0 {
            return Err(format!("Frame {} is empty ({}x{})", i, w, h));
        }
        let sss = &f["spriteSourceSize"];
        let src = &f["sourceSize"];
        let trimmed = f["trimmed"].as_bool().unwrap_or(false) || num(sss, "x").unwrap_or(0) > 0 || num(sss, "y").unwrap_or(0) > 0;
        let (dest_x, dest_y) = if trimmed { (num(sss, "x").unwrap_or(0), num(sss, "y").unwrap_or(0)) } else { (0, 0) };
        let source_w = num(src, "w").unwrap_or(w).max(dest_x + w);
        let source_h = num(src, "h").unwrap_or(h).max(dest_y + h);
        frames.push(SheetFrame {
            x,
            y,
            w,
            h,
            rotated: f["rotated"].as_bool().unwrap_or(false),
            dest_x,
            dest_y,
            source_w,
            source_h,
            duration_ms: num(f, "duration").filter(|&d| d > 0),
        });
    }
    if frames.is_empty() {
        return Err("The JSON lists no frames".into());
    }
    let tags = root.meta["frameTags"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|t| {
            let name = t["name"].as_str()?.trim().to_string();
            let (from, to) = (t["from"].as_u64()? as usize, t["to"].as_u64()? as usize);
            let direction = match t["direction"].as_str().unwrap_or("forward") {
                "reverse" => TagDirection::Reverse,
                "pingpong" | "ping_pong" | "pingpong_reverse" => TagDirection::PingPong,
                _ => TagDirection::Forward,
            };
            (!name.is_empty() && from <= to).then_some(SheetTag { name, from, to, direction })
        })
        .collect();
    let scale = match &root.meta["scale"] {
        Value::String(s) => s.trim().parse::<f64>().ok(),
        v => v.as_f64(),
    }
    .filter(|s| *s >= 1.0 && s.fract() == 0.0)
    .map_or(1, |s| s as u32);
    Ok(SheetLayout { frames, tags, scale })
}

/// `name.json` next to `name.png`, if it is a sprite-sheet JSON.
pub fn find_sheet_json(png: &Path) -> Option<(PathBuf, SheetLayout)> {
    let path = png.with_extension("json");
    let text = std::fs::read_to_string(&path).ok()?;
    parse_sheet_json(&text).ok().map(|l| (path, l))
}

// ---------- building the sprite ----------

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ImportReport {
    pub frames: usize,
    pub skipped_empty: usize,
    pub tags: usize,
    pub width: u32,
    pub height: u32,
}

impl ImportReport {
    pub fn summary(&self) -> String {
        let mut s = format!("{} frame{} of {}x{}", self.frames, if self.frames == 1 { "" } else { "s" }, self.width, self.height);
        if self.skipped_empty > 0 {
            s.push_str(&format!(", {} empty skipped", self.skipped_empty));
        }
        if self.tags > 0 {
            s.push_str(&format!(", {} tag{}", self.tags, if self.tags == 1 { "" } else { "s" }));
        }
        s
    }
}

/// Sprite size the layout produces (largest frame, divided by the scale).
pub fn frame_size(layout: &SheetLayout) -> (u32, u32) {
    let s = layout.scale.max(1);
    let w = layout.frames.iter().map(|f| f.source_w.div_ceil(s)).max().unwrap_or(0);
    let h = layout.frames.iter().map(|f| f.source_h.div_ceil(s)).max().unwrap_or(0);
    (w, h)
}

fn frame_pixels(img: &SheetImage, f: &SheetFrame, scale: u32, w: u32, h: u32) -> Vec<RgbaColor> {
    let mut px = vec![RgbaColor::TRANSPARENT; (w * h) as usize];
    let s = scale.max(1);
    for v in 0..f.h.div_ceil(s) {
        for u in 0..f.w.div_ceil(s) {
            let (sx, sy) = ((u * s) as i64, (v * s) as i64);
            let c = if f.rotated {
                // Stored turned 90 degrees clockwise: sprite (sx, sy) sits at (h-1-sy, sx).
                img.get(f.x as i64 + f.h as i64 - 1 - sy, f.y as i64 + sx)
            } else {
                img.get(f.x as i64 + sx, f.y as i64 + sy)
            };
            let (dx, dy) = (f.dest_x / s + u, f.dest_y / s + v);
            if dx < w && dy < h {
                px[(dy * w + dx) as usize] = c;
            }
        }
    }
    px
}

/// How many frames the layout has and how many of them are fully transparent.
pub fn count_frames(img: &SheetImage, layout: &SheetLayout) -> (usize, usize) {
    let (w, h) = frame_size(layout);
    if w == 0 || h == 0 || layout.frames.len() > MAX_IMPORT_FRAMES * 4 {
        return (layout.frames.len(), 0);
    }
    let empty = layout
        .frames
        .iter()
        .filter(|f| frame_pixels(img, f, layout.scale, w, h).iter().all(|p| p.a == 0))
        .count();
    (layout.frames.len(), empty)
}

/// Make a one-layer sprite with a frame per layout frame. Frame durations
/// become the FPS (the most common one) plus per-frame overrides; tags are
/// kept, following their frames when empty ones are skipped.
pub fn build_document(img: &SheetImage, layout: &SheetLayout, skip_empty: bool) -> Result<(CanvasDocument, ImportReport), String> {
    if layout.frames.is_empty() {
        return Err("No frames: the cells don't fit in the image".into());
    }
    let (w, h) = frame_size(layout);
    CanvasDocument::validate_dimensions(w, h)
        .map_err(|_| format!("Frames are {}x{}; Pivxel sprites can be at most {}x{}", w, h, MAX_CANVAS_SIZE, MAX_CANVAS_SIZE))?;

    let mut new_index = Vec::with_capacity(layout.frames.len());
    let mut frames = Vec::new();
    let mut durations = Vec::new();
    let mut skipped = 0;
    for f in &layout.frames {
        let pixels = frame_pixels(img, f, layout.scale, w, h);
        if skip_empty && pixels.iter().all(|p| p.a == 0) {
            skipped += 1;
            new_index.push(None);
            continue;
        }
        if frames.len() >= MAX_IMPORT_FRAMES {
            return Err(format!("More than {} frames; use bigger cells", MAX_IMPORT_FRAMES));
        }
        new_index.push(Some(frames.len()));
        durations.push(f.duration_ms);
        frames.push(Frame {
            layers: vec![Layer { pixels, ..Layer::new("Layer 1", 0, 0, RgbaColor::TRANSPARENT) }],
            duration_ms: None,
        });
    }
    if frames.is_empty() {
        return Err("Every cell is empty".into());
    }

    let mut doc = CanvasDocument::new_canvas(w, h, RgbaColor::TRANSPARENT)?;
    doc.frames = frames;
    // FPS from the most common duration; frames that differ keep their own.
    let mut counts: std::collections::HashMap<u32, usize> = std::collections::HashMap::new();
    for d in durations.iter().flatten() {
        *counts.entry(*d).or_default() += 1;
    }
    if let Some((common, _)) = counts.into_iter().max_by_key(|&(d, n)| (n, std::cmp::Reverse(d))) {
        doc.set_fps(((1000.0 / common.max(1) as f64).round() as u32).clamp(1, 24));
        let default_ms = doc.frame_duration_ms(usize::MAX);
        for (f, d) in doc.frames.iter_mut().zip(&durations) {
            f.duration_ms = d.filter(|&d| d != default_ms).map(|d| d.clamp(MIN_FRAME_MS, MAX_FRAME_MS));
        }
    }

    let mut tags = 0;
    for t in &layout.tags {
        let kept = |i: usize| new_index.get(i).copied().flatten();
        let from = (t.from..=t.to).find_map(kept);
        let to = (t.from..=t.to).rev().find_map(kept);
        if let (Some(from), Some(to)) = (from, to) {
            if doc.set_tag(&t.name, from, to, t.direction).is_ok() {
                tags += 1;
            }
        }
    }
    doc.normalize_tags();
    let report = ImportReport { frames: doc.frames.len(), skipped_empty: skipped, tags: doc.tags.len().min(tags), width: w, height: h };
    Ok((doc, report))
}

/// Parse "4" or "4,2" (also "4x2" / "4 2") into a pair; one number fills both.
pub fn parse_pair(s: &str) -> Option<(u32, u32)> {
    let parts: Vec<&str> = s.split(|c: char| c == ',' || c == 'x' || c == 'X' || c == ';' || c.is_whitespace()).filter(|p| !p.is_empty()).collect();
    match parts.as_slice() {
        [] => Some((0, 0)),
        [a] => a.parse().ok().map(|v| (v, v)),
        [a, b] => Some((a.parse().ok()?, b.parse().ok()?)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::export::sprite_sheet_json;

    const RED: RgbaColor = RgbaColor::new(255, 0, 0, 255);
    const BLUE: RgbaColor = RgbaColor::new(0, 0, 255, 255);

    /// 3x2 cells of 4x3 with offset (1,1) and 1px padding; cell (c, r) has a
    /// marker pixel at its top-left, except cell (2, 1) which is empty.
    fn grid_image() -> SheetImage {
        let (w, h) = (1 + 3 * 4 + 2 + 2, 1 + 2 * 3 + 1 + 1);
        let mut pixels = vec![RgbaColor::TRANSPARENT; (w * h) as usize];
        for r in 0..2u32 {
            for c in 0..3u32 {
                if (c, r) == (2, 1) {
                    continue;
                }
                let (x, y) = (1 + c * 5, 1 + r * 4);
                pixels[(y * w + x) as usize] = RgbaColor::rgb(10 * c as u8, 10 * r as u8, 200);
            }
        }
        SheetImage { width: w, height: h, pixels }
    }

    #[test]
    fn grid_counts_cells_and_slices_with_offset_and_padding() {
        let img = grid_image();
        let spec = GridSpec { frame_w: 4, frame_h: 3, offset_x: 1, offset_y: 1, pad_x: 1, pad_y: 1 };
        assert_eq!(spec.counts(img.width, img.height), (3, 2));
        assert_eq!(GridSpec::from_cells(img.width, img.height, 3, 2, (1, 1), (1, 1)).map(|s| (s.frame_w, s.frame_h)), Some((4, 3)));
        assert_eq!(GridSpec::default().counts(10, 10), (0, 0));

        let layout = spec.layout(img.width, img.height);
        assert_eq!(count_frames(&img, &layout), (6, 1));
        let (doc, report) = build_document(&img, &layout, true).unwrap();
        assert_eq!((report.frames, report.skipped_empty, doc.width, doc.height), (5, 1, 4, 3));
        assert_eq!(doc.frames[1].layers[0].pixels[0], RgbaColor::rgb(10, 0, 200));
        assert_eq!(doc.frames[3].layers[0].pixels[0], RgbaColor::rgb(0, 10, 200));
        assert!(doc.frames[0].layers[0].pixels[1..].iter().all(|p| p.a == 0), "no bleed from padding");
        let (doc, _) = build_document(&img, &layout, false).unwrap();
        assert_eq!(doc.frames.len(), 6);
        assert_eq!(parse_pair("2"), Some((2, 2)));
        assert_eq!(parse_pair("3, 4"), Some((3, 4)));
        assert_eq!(parse_pair("a"), None);
    }

    #[test]
    fn round_trips_pivxel_sheet_json_with_scale_durations_and_tags() {
        let mut src = CanvasDocument::new_canvas(3, 2, RgbaColor::TRANSPARENT).unwrap();
        src.set_pixel(0, 0, RED);
        for i in 1..4 {
            src.add_frame();
            src.set_pixel(i % 3, 1, BLUE);
        }
        src.set_fps(10);
        src.set_frame_duration(2, Some(300)).unwrap();
        src.set_tag("walk", 1, 3, TagDirection::PingPong).unwrap();
        let frames: Vec<usize> = (0..4).collect();
        let json = sprite_sheet_json(&src, &frames, 2, Some(2), "s.png").to_string();
        let (w, h, rgba) = crate::export::render_sprite_sheet_frames(&src, &frames, 2, Some(2)).unwrap();
        let img = SheetImage { width: w, height: h, pixels: rgba.chunks(4).map(|p| RgbaColor::new(p[0], p[1], p[2], p[3])).collect() };

        let layout = parse_sheet_json(&json).unwrap();
        assert_eq!((layout.frames.len(), layout.scale), (4, 2));
        let (doc, report) = build_document(&img, &layout, false).unwrap();
        assert_eq!((doc.width, doc.height), (3, 2));
        assert_eq!(doc.frames.len(), 4);
        for f in 0..4 {
            assert_eq!(doc.frames[f].layers[0].pixels, src.frames[f].layers[0].pixels, "frame {}", f);
        }
        assert_eq!(doc.fps, 10);
        assert_eq!(doc.frames[2].duration_ms, Some(300));
        assert_eq!(doc.frames[1].duration_ms, None);
        assert_eq!(report.tags, 1);
        assert_eq!(doc.tags[0], crate::canvas::AnimationTag { name: "walk".into(), from: 1, to: 3, direction: TagDirection::PingPong });
    }

    #[test]
    fn hash_json_keeps_order_and_handles_trim_and_rotation() {
        // 2x3 sprite "ab/cd/ef" stored rotated clockwise as a 3x2 block at (0,0),
        // and a trimmed 1x1 frame at (3,0) that belongs at (1,2) of a 2x3 frame.
        let c = |v: u8| RgbaColor::rgb(v, v, v);
        let mut pixels = vec![RgbaColor::TRANSPARENT; 4 * 2];
        // Clockwise: row0 = e c a, row1 = f d b.
        for (i, v) in [5u8, 3, 1, 0, 6, 4, 2, 0].iter().enumerate() {
            if *v > 0 {
                pixels[i] = c(*v * 10);
            }
        }
        pixels[3] = c(99);
        let img = SheetImage { width: 4, height: 2, pixels };
        let json = r#"{ "frames": {
            "s 10": { "frame": {"x":3,"y":0,"w":1,"h":1}, "trimmed": true, "spriteSourceSize": {"x":1,"y":2,"w":1,"h":1}, "sourceSize": {"w":2,"h":3}, "duration": 50 },
            "s 2": { "frame": {"x":0,"y":0,"w":2,"h":3}, "rotated": true, "sourceSize": {"w":2,"h":3}, "duration": 100 }
        }, "meta": { "frameTags": [ {"name":"all","from":0,"to":1,"direction":"forward"} ] } }"#;
        let layout = parse_sheet_json(json).unwrap();
        assert_eq!(layout.frames[0].x, 3, "hash keeps file order");
        let (doc, _) = build_document(&img, &layout, false).unwrap();
        assert_eq!((doc.width, doc.height), (2, 3));
        assert_eq!(doc.frames[0].layers[0].pixels[2 * 2 + 1], c(99));
        let got: Vec<u8> = doc.frames[1].layers[0].pixels.iter().map(|p| p.r / 10).collect();
        assert_eq!(got, vec![1, 2, 3, 4, 5, 6]);
        assert_eq!(doc.tags.len(), 1);
        assert!(parse_sheet_json("{\"frames\": []}").is_err());
        assert!(parse_sheet_json("not json").is_err());
    }
}
