//! Import .aseprite / .ase files: layers, frames, frame durations, tags and
//! palette become a Pivxel document.
//!
//! Format: https://github.com/aseprite/aseprite/blob/main/docs/ase-file-specs.md
//! Supported: RGBA, grayscale and indexed sprites; raw, compressed and linked
//! cels; layer visibility, opacity and blend mode; cel opacity; tags; new and
//! old palettes.
//! Not carried over (Pivxel has no equivalent): group nesting (child layers
//! are kept, flattened), the Hue/Saturation/Color/Luminosity/Divide blend
//! modes (imported as normal), tilemap layers, slices and user data.

use std::path::Path;

use crate::canvas::{AnimationTag, BlendMode, CanvasDocument, Frame, Layer, Palette, RgbaColor, TagDirection};

const HEADER_MAGIC: u16 = 0xA5E0;
const FRAME_MAGIC: u16 = 0xF1FA;

const CHUNK_OLD_PALETTE_256: u16 = 0x0004;
const CHUNK_OLD_PALETTE_64: u16 = 0x0011;
const CHUNK_LAYER: u16 = 0x2004;
const CHUNK_CEL: u16 = 0x2005;
const CHUNK_TAGS: u16 = 0x2018;
const CHUNK_PALETTE: u16 = 0x2019;

/// What an import kept and what it had to drop, for the user.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ImportNotes {
    pub skipped: Vec<String>,
}

pub fn load_aseprite(path: &Path) -> Result<(CanvasDocument, ImportNotes), String> {
    let bytes = std::fs::read(path).map_err(|e| format!("Failed to read {}: {}", path.display(), e))?;
    parse_aseprite(&bytes)
}

struct Reader<'a> {
    b: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn new(b: &'a [u8]) -> Self {
        Self { b, pos: 0 }
    }
    fn take(&mut self, n: usize) -> Result<&'a [u8], String> {
        let end = self.pos.checked_add(n).filter(|&e| e <= self.b.len()).ok_or("Aseprite file is truncated")?;
        let s = &self.b[self.pos..end];
        self.pos = end;
        Ok(s)
    }
    fn skip(&mut self, n: usize) -> Result<(), String> {
        self.take(n).map(|_| ())
    }
    fn u8(&mut self) -> Result<u8, String> {
        Ok(self.take(1)?[0])
    }
    fn u16(&mut self) -> Result<u16, String> {
        let s = self.take(2)?;
        Ok(u16::from_le_bytes([s[0], s[1]]))
    }
    fn i16(&mut self) -> Result<i16, String> {
        Ok(self.u16()? as i16)
    }
    fn u32(&mut self) -> Result<u32, String> {
        let s = self.take(4)?;
        Ok(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
    }
    fn string(&mut self) -> Result<String, String> {
        let n = self.u16()? as usize;
        Ok(String::from_utf8_lossy(self.take(n)?).into_owned())
    }
    fn rest(&mut self) -> &'a [u8] {
        let s = &self.b[self.pos..];
        self.pos = self.b.len();
        s
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Depth {
    Rgba,
    Gray,
    Indexed,
}

impl Depth {
    fn bytes(self) -> usize {
        match self {
            Depth::Rgba => 4,
            Depth::Gray => 2,
            Depth::Indexed => 1,
        }
    }
}

struct AseLayer {
    name: String,
    visible: bool,
    opacity: u8,
    blend: BlendMode,
    /// Index in the Pivxel layer list; None for groups and tilemaps.
    target: Option<usize>,
    background: bool,
}

/// Names of the Aseprite blend modes Pivxel has no equivalent for.
fn ase_blend_name(id: u16) -> String {
    match id {
        12 => "Hue".into(),
        13 => "Saturation".into(),
        14 => "Color".into(),
        15 => "Luminosity".into(),
        18 => "Divide".into(),
        other => format!("#{}", other),
    }
}

/// A decoded cel: pixels placed at (x, y), kept so linked cels can reuse them.
#[derive(Clone)]
struct Cel {
    x: i32,
    y: i32,
    w: u32,
    h: u32,
    opacity: u8,
    pixels: Vec<RgbaColor>,
}

pub fn parse_aseprite(bytes: &[u8]) -> Result<(CanvasDocument, ImportNotes), String> {
    let mut r = Reader::new(bytes);
    let _file_size = r.u32()?;
    if r.u16()? != HEADER_MAGIC {
        return Err("Not an Aseprite file (bad header)".into());
    }
    let frame_count = r.u16()? as usize;
    let width = r.u16()? as u32;
    let height = r.u16()? as u32;
    let depth = match r.u16()? {
        32 => Depth::Rgba,
        16 => Depth::Gray,
        8 => Depth::Indexed,
        d => return Err(format!("Unsupported Aseprite color depth {}", d)),
    };
    let header_flags = r.u32()?;
    let layer_opacity_valid = header_flags & 1 != 0;
    let has_uuids = header_flags & 4 != 0;
    let _speed = r.u16()?;
    r.skip(8)?;
    let transparent_index = r.u8()?;
    r.skip(3)?;
    let _num_colors = r.u16()?;
    r.skip(128 - r.pos)?;

    CanvasDocument::validate_dimensions(width, height)
        .map_err(|_| format!("Sprite is {}x{}; Pivxel sprites can be at most 512x512", width, height))?;
    if frame_count == 0 {
        return Err("Aseprite file has no frames".into());
    }

    let mut notes = ImportNotes::default();
    let mut layers: Vec<AseLayer> = Vec::new();
    let mut palette: Vec<RgbaColor> = Vec::new();
    let mut tags: Vec<AnimationTag> = Vec::new();
    let mut durations: Vec<u32> = Vec::with_capacity(frame_count);
    // cels[frame][ase layer index]
    let mut cels: Vec<Vec<Option<Cel>>> = Vec::with_capacity(frame_count);
    // Linked cels are resolved after every frame is read.
    let mut links: Vec<(usize, usize, usize)> = Vec::new();

    for frame_idx in 0..frame_count {
        let frame_start = r.pos;
        let frame_len = r.u32()? as usize;
        if r.u16()? != FRAME_MAGIC {
            return Err(format!("Frame {} is corrupt (bad magic)", frame_idx));
        }
        let old_chunks = r.u16()? as usize;
        let duration = r.u16()? as u32;
        r.skip(2)?;
        let new_chunks = r.u32()? as usize;
        let chunk_count = if new_chunks == 0 { old_chunks } else { new_chunks };
        durations.push(duration);
        let mut frame_cels: Vec<Option<Cel>> = Vec::new();

        for _ in 0..chunk_count {
            let chunk_start = r.pos;
            let size = r.u32()? as usize;
            if size < 6 {
                return Err("Aseprite chunk is corrupt".into());
            }
            let kind = r.u16()?;
            let mut c = Reader::new(r.take(size - 6)?);
            match kind {
                CHUNK_LAYER => {
                    let flags = c.u16()?;
                    let layer_type = c.u16()?;
                    let _child_level = c.u16()?;
                    c.skip(4)?;
                    let blend = c.u16()?;
                    let opacity = c.u8()?;
                    c.skip(3)?;
                    let name = c.string()?;
                    let _ = has_uuids;
                    let pixel_layer = layer_type == 0;
                    if layer_type == 2 {
                        notes.skipped.push(format!("tilemap layer '{}'", name));
                    }
                    let blend_mode = BlendMode::from_aseprite(blend);
                    if pixel_layer && blend_mode.is_none() {
                        notes.skipped.push(format!("blend mode {} of layer '{}' (no Pivxel equivalent; imported as normal)", ase_blend_name(blend), name));
                    }
                    let target = pixel_layer.then(|| layers.iter().filter(|l| l.target.is_some()).count());
                    layers.push(AseLayer {
                        name,
                        visible: flags & 1 != 0,
                        opacity: if layer_opacity_valid { opacity } else { 255 },
                        blend: blend_mode.unwrap_or_default(),
                        target,
                        background: flags & 8 != 0,
                    });
                }
                CHUNK_CEL => {
                    let layer = c.u16()? as usize;
                    let x = c.i16()? as i32;
                    let y = c.i16()? as i32;
                    let opacity = c.u8()?;
                    let cel_type = c.u16()?;
                    let _z = c.i16()?;
                    c.skip(5)?;
                    if frame_cels.len() <= layer {
                        frame_cels.resize(layer + 1, None);
                    }
                    let background = layers.get(layer).is_some_and(|l| l.background);
                    match cel_type {
                        0 | 2 => {
                            let w = c.u16()? as u32;
                            let h = c.u16()? as u32;
                            let need = (w as usize) * (h as usize) * depth.bytes();
                            let raw = if cel_type == 0 {
                                c.take(need)?.to_vec()
                            } else {
                                inflate(c.rest(), need)?
                            };
                            if raw.len() < need {
                                return Err("Aseprite cel has too few pixels".into());
                            }
                            let pixels = decode_pixels(&raw[..need], depth, &palette, transparent_index, background);
                            frame_cels[layer] = Some(Cel { x, y, w, h, opacity, pixels });
                        }
                        1 => {
                            let src_frame = c.u16()? as usize;
                            links.push((frame_idx, layer, src_frame));
                        }
                        3 => notes.skipped.push(format!("tilemap cel in frame {}", frame_idx + 1)),
                        t => notes.skipped.push(format!("unknown cel type {}", t)),
                    }
                }
                CHUNK_TAGS => {
                    let n = c.u16()? as usize;
                    c.skip(8)?;
                    for _ in 0..n {
                        let from = c.u16()? as usize;
                        let to = c.u16()? as usize;
                        let direction = match c.u8()? {
                            1 => TagDirection::Reverse,
                            2 | 3 => TagDirection::PingPong,
                            _ => TagDirection::Forward,
                        };
                        let _repeat = c.u16()?;
                        c.skip(6 + 3 + 1)?;
                        let name = c.string()?;
                        tags.push(AnimationTag { name, from, to, direction });
                    }
                }
                CHUNK_PALETTE => {
                    let size = c.u32()? as usize;
                    let first = c.u32()? as usize;
                    let last = c.u32()? as usize;
                    c.skip(8)?;
                    if palette.len() < size.min(256 * 256) {
                        palette.resize(size.min(256 * 256), RgbaColor::TRANSPARENT);
                    }
                    for i in first..=last {
                        let flags = c.u16()?;
                        let col = RgbaColor::new(c.u8()?, c.u8()?, c.u8()?, c.u8()?);
                        if flags & 1 != 0 {
                            let _ = c.string()?;
                        }
                        if i >= palette.len() {
                            palette.resize(i + 1, RgbaColor::TRANSPARENT);
                        }
                        palette[i] = col;
                    }
                }
                CHUNK_OLD_PALETTE_256 | CHUNK_OLD_PALETTE_64 => {
                    // Only used when the file has no new palette chunk.
                    if palette.is_empty() {
                        let six_bit = kind == CHUNK_OLD_PALETTE_64;
                        let scale = |v: u8| if six_bit { ((v as u16 * 255) / 63) as u8 } else { v };
                        let packets = c.u16()? as usize;
                        let mut idx = 0usize;
                        let mut old = Vec::new();
                        for _ in 0..packets {
                            idx += c.u8()? as usize;
                            let n = match c.u8()? {
                                0 => 256,
                                n => n as usize,
                            };
                            for _ in 0..n {
                                let (rr, gg, bb) = (c.u8()?, c.u8()?, c.u8()?);
                                if old.len() <= idx {
                                    old.resize(idx + 1, RgbaColor::TRANSPARENT);
                                }
                                old[idx] = RgbaColor::new(scale(rr), scale(gg), scale(bb), 255);
                                idx += 1;
                            }
                        }
                        palette = old;
                    }
                }
                _ => {}
            }
            r.pos = chunk_start + size;
        }
        cels.push(frame_cels);
        if frame_len >= 16 {
            r.pos = frame_start + frame_len;
        }
    }

    for (frame, layer, src) in links {
        let cel = cels.get(src).and_then(|f| f.get(layer)).cloned().flatten();
        let fc = &mut cels[frame];
        if fc.len() <= layer {
            fc.resize(layer + 1, None);
        }
        fc[layer] = cel;
    }

    // Build the Pivxel document: same layers in every frame, bottom first.
    let pixel_layers: Vec<&AseLayer> = layers.iter().filter(|l| l.target.is_some()).collect();
    if pixel_layers.is_empty() {
        return Err("Aseprite file has no pixel layers".into());
    }
    if layers.iter().any(|l| l.target.is_none() && !notes.skipped.iter().any(|s| s.contains(&l.name))) {
        notes.skipped.push("layer groups (their layers are kept, flattened)".into());
    }
    let len = (width as usize) * (height as usize);
    let mut frames = Vec::with_capacity(frame_count);
    for (fi, frame_cels) in cels.iter().enumerate() {
        let mut out_layers: Vec<Layer> = pixel_layers
            .iter()
            .map(|l| {
                let mut layer = Layer::new(l.name.clone(), width, height, RgbaColor::TRANSPARENT);
                layer.visible = l.visible;
                layer.opacity = l.opacity;
                layer.blend = l.blend;
                layer
            })
            .collect();
        for (ai, cel) in frame_cels.iter().enumerate() {
            let (Some(cel), Some(target)) = (cel, layers.get(ai).and_then(|l| l.target)) else {
                continue;
            };
            let dst = &mut out_layers[target].pixels;
            for cy in 0..cel.h as i32 {
                let py = cel.y + cy;
                if py < 0 || py >= height as i32 {
                    continue;
                }
                for cx in 0..cel.w as i32 {
                    let px = cel.x + cx;
                    if px < 0 || px >= width as i32 {
                        continue;
                    }
                    let mut c = cel.pixels[(cy as usize) * (cel.w as usize) + cx as usize];
                    if cel.opacity < 255 {
                        c.a = ((c.a as u16 * cel.opacity as u16 + 127) / 255) as u8;
                    }
                    dst[(py as usize) * (width as usize) + px as usize] = c;
                }
            }
        }
        debug_assert!(out_layers.iter().all(|l| l.pixels.len() == len));
        frames.push(Frame { layers: out_layers, duration_ms: durations.get(fi).copied().filter(|&d| d > 0) });
    }

    let mut doc = CanvasDocument::new_canvas(width, height, RgbaColor::TRANSPARENT)?;
    doc.frames = frames;
    doc.active_frame = 0;
    doc.active_layer = 0;

    // FPS from the most common frame duration; only frames that differ keep their own.
    let common = most_common(&durations).unwrap_or(100).max(1);
    doc.set_fps(((1000.0 / common as f64).round() as u32).clamp(1, 24));
    let default_ms = doc.frame_duration_ms(usize::MAX);
    for f in &mut doc.frames {
        if f.duration_ms == Some(default_ms) {
            f.duration_ms = None;
        }
    }

    let mut seen = std::collections::HashSet::new();
    for mut t in tags {
        if t.to >= doc.frames.len() || t.from > t.to {
            notes.skipped.push(format!("tag '{}' (frames out of range)", t.name));
            continue;
        }
        let base = if t.name.trim().is_empty() { "Tag".to_string() } else { t.name.clone() };
        let mut name = base.clone();
        let mut n = 2;
        while !seen.insert(name.clone()) {
            name = format!("{} {}", base, n);
            n += 1;
        }
        t.name = name;
        doc.tags.push(t);
    }

    let colors: Vec<RgbaColor> = palette.into_iter().filter(|c| c.a > 0).collect();
    if !colors.is_empty() {
        doc.palette = Palette { colors };
    }
    notes.skipped.dedup();
    Ok((doc, notes))
}

fn most_common(v: &[u32]) -> Option<u32> {
    let mut counts: std::collections::HashMap<u32, usize> = std::collections::HashMap::new();
    for &d in v.iter().filter(|&&d| d > 0) {
        *counts.entry(d).or_default() += 1;
    }
    counts.into_iter().max_by_key(|&(d, n)| (n, std::cmp::Reverse(d))).map(|(d, _)| d)
}

fn inflate(data: &[u8], expected: usize) -> Result<Vec<u8>, String> {
    miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(data, expected.max(1))
        .map_err(|e| format!("Aseprite cel failed to decompress: {:?}", e.status))
}

fn decode_pixels(raw: &[u8], depth: Depth, palette: &[RgbaColor], transparent: u8, background: bool) -> Vec<RgbaColor> {
    match depth {
        Depth::Rgba => raw.chunks_exact(4).map(|p| RgbaColor::new(p[0], p[1], p[2], p[3])).collect(),
        Depth::Gray => raw.chunks_exact(2).map(|p| RgbaColor::new(p[0], p[0], p[0], p[1])).collect(),
        Depth::Indexed => raw
            .iter()
            .map(|&i| {
                if i == transparent && !background {
                    RgbaColor::TRANSPARENT
                } else {
                    palette.get(i as usize).copied().unwrap_or(RgbaColor::TRANSPARENT)
                }
            })
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Builds a small .aseprite file in memory, following the spec.
    struct AseWriter {
        frames: Vec<Vec<u8>>,
    }

    fn chunk(kind: u16, body: &[u8]) -> Vec<u8> {
        let mut v = ((body.len() + 6) as u32).to_le_bytes().to_vec();
        v.extend(kind.to_le_bytes());
        v.extend(body);
        v
    }

    fn string(s: &str) -> Vec<u8> {
        let mut v = (s.len() as u16).to_le_bytes().to_vec();
        v.extend(s.as_bytes());
        v
    }

    fn layer_chunk(name: &str, layer_type: u16, visible: bool, opacity: u8) -> Vec<u8> {
        let mut b = Vec::new();
        b.extend((if visible { 1u16 } else { 0 } | 2).to_le_bytes());
        b.extend(layer_type.to_le_bytes());
        b.extend(0u16.to_le_bytes()); // child level
        b.extend([0u8; 4]); // default w/h
        b.extend(0u16.to_le_bytes()); // blend
        b.push(opacity);
        b.extend([0u8; 3]);
        b.extend(string(name));
        chunk(CHUNK_LAYER, &b)
    }

    fn cel_header(layer: u16, x: i16, y: i16, opacity: u8, cel_type: u16) -> Vec<u8> {
        let mut b = Vec::new();
        b.extend(layer.to_le_bytes());
        b.extend(x.to_le_bytes());
        b.extend(y.to_le_bytes());
        b.push(opacity);
        b.extend(cel_type.to_le_bytes());
        b.extend(0i16.to_le_bytes());
        b.extend([0u8; 5]);
        b
    }

    fn raw_cel(layer: u16, x: i16, y: i16, w: u16, h: u16, rgba: &[u8], compressed: bool) -> Vec<u8> {
        let mut b = cel_header(layer, x, y, 255, if compressed { 2 } else { 0 });
        b.extend(w.to_le_bytes());
        b.extend(h.to_le_bytes());
        if compressed {
            b.extend(miniz_oxide::deflate::compress_to_vec_zlib(rgba, 6));
        } else {
            b.extend(rgba);
        }
        chunk(CHUNK_CEL, &b)
    }

    fn linked_cel(layer: u16, src_frame: u16) -> Vec<u8> {
        let mut b = cel_header(layer, 0, 0, 255, 1);
        b.extend(src_frame.to_le_bytes());
        chunk(CHUNK_CEL, &b)
    }

    fn tags_chunk(tags: &[(&str, u16, u16, u8)]) -> Vec<u8> {
        let mut b = (tags.len() as u16).to_le_bytes().to_vec();
        b.extend([0u8; 8]);
        for (name, from, to, dir) in tags {
            b.extend(from.to_le_bytes());
            b.extend(to.to_le_bytes());
            b.push(*dir);
            b.extend(0u16.to_le_bytes());
            b.extend([0u8; 6 + 3 + 1]);
            b.extend(string(name));
        }
        chunk(CHUNK_TAGS, &b)
    }

    impl AseWriter {
        fn frame(&mut self, duration: u16, chunks: Vec<Vec<u8>>) {
            let body: Vec<u8> = chunks.concat();
            let mut f = ((body.len() + 16) as u32).to_le_bytes().to_vec();
            f.extend(FRAME_MAGIC.to_le_bytes());
            f.extend((chunks.len() as u16).to_le_bytes());
            f.extend(duration.to_le_bytes());
            f.extend([0u8; 2]);
            f.extend((chunks.len() as u32).to_le_bytes());
            f.extend(body);
            self.frames.push(f);
        }
        fn finish(&self, w: u16, h: u16) -> Vec<u8> {
            let mut hdr = vec![0u8; 128];
            hdr[4..6].copy_from_slice(&HEADER_MAGIC.to_le_bytes());
            hdr[6..8].copy_from_slice(&(self.frames.len() as u16).to_le_bytes());
            hdr[8..10].copy_from_slice(&w.to_le_bytes());
            hdr[10..12].copy_from_slice(&h.to_le_bytes());
            hdr[12..14].copy_from_slice(&32u16.to_le_bytes());
            hdr[14..18].copy_from_slice(&1u32.to_le_bytes()); // layer opacity valid
            let mut out = hdr;
            for f in &self.frames {
                out.extend(f);
            }
            let total = out.len() as u32;
            out[0..4].copy_from_slice(&total.to_le_bytes());
            out
        }
    }

    const RED: [u8; 4] = [255, 0, 0, 255];
    const BLUE: [u8; 4] = [0, 0, 255, 255];

    fn sample() -> Vec<u8> {
        let mut w = AseWriter { frames: Vec::new() };
        w.frame(
            100,
            vec![
                layer_chunk("Body", 0, true, 255),
                layer_chunk("Group", 1, true, 255),
                layer_chunk("Hat", 0, false, 128),
                raw_cel(0, 1, 1, 1, 1, &RED, false),
                raw_cel(2, 0, 0, 2, 1, &[BLUE, BLUE].concat(), true),
                tags_chunk(&[("idle", 0, 1, 0), ("bob", 1, 2, 2), ("idle", 2, 2, 1)]),
            ],
        );
        w.frame(100, vec![linked_cel(0, 0)]);
        w.frame(250, vec![raw_cel(0, -1, -1, 2, 2, &[RED, RED, RED, BLUE].concat(), false)]);
        w.finish(4, 4)
    }

    #[test]
    fn imports_layers_frames_cels_and_timing() {
        let (doc, notes) = parse_aseprite(&sample()).unwrap();
        assert_eq!((doc.width, doc.height, doc.frames.len()), (4, 4, 3));
        let names: Vec<&str> = doc.frames[0].layers.iter().map(|l| l.name.as_str()).collect();
        assert_eq!(names, vec!["Body", "Hat"], "group layer dropped, order kept bottom-first");
        assert!(!doc.frames[0].layers[1].visible);
        assert_eq!(doc.frames[0].layers[1].opacity, 128);

        let px = |f: usize, l: usize, x: usize, y: usize| doc.frames[f].layers[l].pixels[y * 4 + x];
        assert_eq!(px(0, 0, 1, 1), RgbaColor::new(255, 0, 0, 255), "raw cel placed at its offset");
        assert_eq!(px(0, 1, 1, 0), RgbaColor::new(0, 0, 255, 255), "compressed cel decoded");
        assert_eq!(px(1, 0, 1, 1), RgbaColor::new(255, 0, 0, 255), "linked cel copies frame 1");
        assert_eq!(px(2, 0, 0, 0), RgbaColor::new(0, 0, 255, 255), "cel clipped at negative offset");

        assert_eq!(doc.fps, 10);
        assert_eq!(doc.frames[0].duration_ms, None);
        assert_eq!(doc.frames[2].duration_ms, Some(250));
        assert!(notes.skipped.iter().any(|s| s.contains("group")));
    }

    #[test]
    fn imports_tags_with_unique_names() {
        let (doc, _) = parse_aseprite(&sample()).unwrap();
        let tags: Vec<(&str, usize, usize, TagDirection)> =
            doc.tags.iter().map(|t| (t.name.as_str(), t.from, t.to, t.direction)).collect();
        assert_eq!(
            tags,
            vec![
                ("idle", 0, 1, TagDirection::Forward),
                ("bob", 1, 2, TagDirection::PingPong),
                ("idle 2", 2, 2, TagDirection::Reverse),
            ]
        );
    }

    #[test]
    fn imports_blend_modes() {
        let with_blend = |name: &str, blend: u16| {
            let mut c = layer_chunk(name, 0, true, 255);
            c[16..18].copy_from_slice(&blend.to_le_bytes());
            c
        };
        let mut w = AseWriter { frames: Vec::new() };
        w.frame(100, vec![with_blend("Base", 0), with_blend("Shadow", 1), with_blend("Glow", 16), with_blend("Tint", 12)]);
        let (doc, notes) = parse_aseprite(&w.finish(2, 2)).unwrap();
        let modes: Vec<BlendMode> = doc.frames[0].layers.iter().map(|l| l.blend).collect();
        assert_eq!(modes, vec![BlendMode::Normal, BlendMode::Multiply, BlendMode::Addition, BlendMode::Normal]);
        assert!(notes.skipped.iter().any(|s| s.contains("Hue") && s.contains("Tint")));
        assert!(!notes.skipped.iter().any(|s| s.contains("Shadow")));
    }

    #[test]
    fn rejects_garbage_and_oversized() {
        assert!(parse_aseprite(b"not an aseprite file at all").is_err());
        let mut w = AseWriter { frames: Vec::new() };
        w.frame(100, vec![layer_chunk("L", 0, true, 255)]);
        assert!(parse_aseprite(&w.finish(1024, 8)).unwrap_err().contains("512"));
        let truncated = &sample()[..140];
        assert!(parse_aseprite(truncated).is_err());
    }
}
