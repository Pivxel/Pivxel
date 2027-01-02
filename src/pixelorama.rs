//! Import Pixelorama 1.x `.pxo` files: layers, layer groups, linked cels,
//! frames, frame durations and tags become a Pivxel document.
//!
//! A `.pxo` is a zip holding `data.json` and the raw RGBA pixels of every cel
//! in `image_data/frames/F/layer_L` (F and L count from 1).
//! Format: https://github.com/Orama-Interactive/Pixelorama/blob/master/src/Autoload/OpenSave.gd
//! Not carried over, with a note: indexed color mode, 3D and audio layers, tilemap data, effects,
//! clipping masks, z-index, animated opacity, blend modes Pivxel lacks, pixels
//! outside the canvas, tilesets, palettes, brushes, guides, reference images, vanishing
//! points, tag colors, user data and author or license texts.
//! Not carried over, without a note (they don't change the drawing): interface
//! colors, symmetry axes, tiled mode and export settings.
//!
//! The file may come from anywhere: everything is read in memory, with limits.

use std::collections::{HashMap, HashSet};
use std::io::{Cursor, Read};
use std::path::Path;

use serde_json::Value;

use crate::aseprite::ImportNotes;
use crate::canvas::tags::{MAX_FRAME_MS, MIN_FRAME_MS};
use crate::canvas::{
    AnimationTag, BlendMode, CanvasDocument, Frame, Layer, LayerGroup, RgbaColor, TagDirection,
};

/// Newest `pxo_version` this reader knows.
const PXO_VERSION: i64 = 8;
/// Parsed JSON can take over 100 times its size in memory.
const MAX_JSON_BYTES: u64 = 16 << 20;
const MAX_CEL_BYTES: u64 = 64 << 20;
/// Limit for the whole imported sprite, and for all the cel data read to build it.
const MAX_PIXEL_BYTES: u64 = 512 << 20;
/// Counting groups and the layers that are left out.
const MAX_LAYERS: usize = 1000;
/// The document only looks at the nearest 33 groups of a layer (`effective_layer_visibility`).
const MAX_GROUP_DEPTH: usize = 32;
const MAX_NAME_CHARS: usize = 256;

const LAYER_PIXEL: i64 = 0;
const LAYER_GROUP: i64 = 1;
const LAYER_3D: i64 = 2;
const LAYER_TILEMAP: i64 = 3;
const LAYER_AUDIO: i64 = 4;
const PASS_THROUGH: i64 = -2;

pub fn load_pixelorama(path: &Path) -> Result<(CanvasDocument, ImportNotes), String> {
    let bytes = std::fs::read(path).map_err(|e| format!("Failed to read {}: {}", path.display(), e))?;
    parse_pixelorama(&bytes)
}

type Zip<'a> = zip::ZipArchive<Cursor<&'a [u8]>>;

/// Import notes in the order found, each one once.
#[derive(Default)]
struct Notes {
    list: Vec<String>,
    seen: HashSet<String>,
}

impl Notes {
    fn add(&mut self, note: impl Into<String>) {
        let note = note.into();
        if self.seen.insert(note.clone()) {
            self.list.push(note);
        }
    }
}

/// Hands out names that are still free: `base`, `base 2`, `base 3`...
#[derive(Default)]
struct Names {
    used: HashSet<String>,
    next: HashMap<String, usize>,
}

impl Names {
    fn unique(&mut self, base: &str) -> String {
        let mut name = base.to_string();
        let mut n = self.next.get(base).copied().unwrap_or(2);
        while !self.used.insert(name.clone()) {
            name = format!("{} {}", base, n);
            n += 1;
        }
        self.next.insert(base.to_string(), n);
        name
    }
}

/// What the layers inside an imported group need from it.
#[derive(Clone)]
struct Parent {
    name: String,
    /// Locked itself or by a group around it.
    locked: bool,
    /// 1 for a group outside any other.
    depth: usize,
}

/// A pixel layer that will be imported, bottom first.
struct Source {
    /// Position in the file, which also names its cel files.
    index: usize,
    name: String,
    visible: bool,
    locked: bool,
    opacity: f64,
    blend: BlendMode,
    group: Option<String>,
}

fn list<'a>(v: &'a Value, key: &str) -> &'a [Value] {
    v[key].as_array().map_or(&[], Vec::as_slice)
}

/// A whole number, which the file may write as `2` or `2.0`.
fn int(v: &Value) -> Option<i64> {
    v.as_i64()
        .or_else(|| v.as_f64().filter(|f| f.fract() == 0.0 && f.abs() < 9e15).map(|f| f as i64))
}

fn int_or(v: &Value, key: &str, default: i64) -> Result<i64, String> {
    match &v[key] {
        Value::Null => Ok(default),
        x => int(x).ok_or_else(|| format!("Pixelorama file is damaged: {} is not a whole number", key)),
    }
}

/// Finite and above zero (fps and frame durations).
fn positive(v: &Value, default: f64, what: &str) -> Result<f64, String> {
    match v {
        Value::Null => Ok(default),
        x => x
            .as_f64()
            .filter(|n| n.is_finite() && *n > 0.0)
            .ok_or_else(|| format!("Pixelorama file is damaged: {} must be above zero", what)),
    }
}

fn opacity(v: &Value) -> Result<f64, String> {
    match v {
        Value::Null => Ok(1.0),
        x => x
            .as_f64()
            .map(|n| n.clamp(0.0, 1.0))
            .ok_or_else(|| "Pixelorama file is damaged: opacity is not a number".into()),
    }
}

/// Godot vectors are saved as text: "(44, 1)" or "Vector2i(87, 151)".
fn pair(v: &Value, default: (i64, i64), what: &str) -> Result<(i64, i64), String> {
    let number = |s: &str| {
        let n: f64 = s.trim().parse().ok()?;
        (n.fract() == 0.0 && n.abs() <= i32::MAX as f64).then_some(n as i64)
    };
    let parse = |s: &str| {
        let (a, b) = s.split_once('(')?.1.split_once(')')?.0.split_once(',')?;
        Some((number(a)?, number(b)?))
    };
    match v {
        Value::Null => Ok(default),
        x => x
            .as_str()
            .and_then(parse)
            .ok_or_else(|| format!("Pixelorama file is damaged: invalid {}", what)),
    }
}

/// Whether the file holds anything under this value.
fn present(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(_) => true,
        Value::String(s) => !s.is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(o) => !o.is_empty(),
    }
}

/// A layer, group or tag name without control characters (they would reach the console),
/// cut short so a hostile one can't be copied into every frame.
fn name_of(v: &Value, notes: &mut Notes) -> String {
    let full = v["name"].as_str().unwrap_or("");
    let clean: String = full.chars().filter(|c| !c.is_control()).collect();
    if clean.len() < full.len() {
        notes.add("control characters in names (removed)");
    }
    let name: String = clean.chars().take(MAX_NAME_CHARS).collect();
    if name.len() < clean.len() {
        notes.add(format!("long names (shortened to {} characters)", MAX_NAME_CHARS));
    }
    name
}

/// Trimmed, not empty and unique, as Pivxel names its own: it finds them by name.
fn final_name(names: &mut Names, old: &str, what: &str, empty: &str, notes: &mut Notes) -> String {
    let trimmed = old.trim();
    let name = names.unique(if trimmed.is_empty() { empty } else { trimmed });
    if name != old {
        notes.add(format!("name of {} '{}' (renamed to '{}')", what, old, name));
    }
    name
}

/// Notes what a cel carries that Pivxel lacks. `owner` is its layer or group.
fn note_cel_extras(cel: &Value, owner: &str, notes: &mut Notes) {
    if int(&cel["z_index"]) != Some(0) && present(&cel["z_index"]) {
        notes.add(format!("z-index of {}", owner));
    }
    if present(&cel["user_data"]) {
        notes.add(format!("user data of {}", owner));
    }
}

/// Reads at most `max + 1` bytes, so a longer entry is noticed without unpacking it all.
fn read_entry(zip: &mut Zip, name: &str, max: u64) -> Result<Vec<u8>, String> {
    let fail = |e: String| format!("Pixelorama file is damaged or incomplete: {}: {}", name, e);
    let entry = zip.by_name(name).map_err(|e| fail(e.to_string()))?;
    let mut out = Vec::new();
    entry.take(max + 1).read_to_end(&mut out).map_err(|e| fail(e.to_string()))?;
    Ok(out)
}

fn blend_name(id: i64) -> String {
    match id {
        1 => "erase".into(),
        5 => "linear burn".into(),
        21 => "intersection".into(),
        22 => "match colors".into(),
        other => format!("#{}", other),
    }
}

pub fn parse_pixelorama(bytes: &[u8]) -> Result<(CanvasDocument, ImportNotes), String> {
    if !bytes.starts_with(b"PK") {
        return Err("Not a Pixelorama 1.x file (not a zip). Open a Pixelorama 0.x file in Pixelorama 1.x and save it again".into());
    }
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).map_err(|e| format!("Pixelorama file is damaged: {}", e))?;
    let json = read_entry(&mut zip, "data.json", MAX_JSON_BYTES)?;
    if json.len() as u64 > MAX_JSON_BYTES {
        return Err("Pixelorama data.json is over 16 MB".into());
    }
    let data: Value = serde_json::from_slice(&json)
        .map_err(|e| format!("Pixelorama file is damaged: data.json: {}", e))?;
    drop(json);

    let mut notes = Notes::default();
    let version = int_or(&data, "pxo_version", 1)?;
    if version > PXO_VERSION {
        notes.add(format!("anything new in the newer .pxo format {} (Pivxel reads up to {})", version, PXO_VERSION));
    }
    let (Some(w), Some(h)) = (int(&data["size_x"]), int(&data["size_y"])) else {
        return Err("Pixelorama file is damaged: no sprite size".into());
    };
    let (width, height) = u32::try_from(w)
        .ok()
        .zip(u32::try_from(h).ok())
        .filter(|&(w, h)| CanvasDocument::validate_dimensions(w, h).is_ok())
        .ok_or_else(|| format!("Sprite is {}x{}; Pivxel sprites can be at most 512x512", w, h))?;
    // 5 is RGBA8; the others are indexed, which Pixelorama also saves as RGBA.
    let color_mode = int_or(&data, "color_mode", 5)?;
    if ![5, -1, 40, 48].contains(&color_mode) {
        return Err(format!("Unsupported Pixelorama color mode {}", color_mode));
    }
    if color_mode != 5 {
        notes.add("indexed color mode (opened as RGBA)");
    }

    let file_layers = list(&data, "layers");
    let file_frames = list(&data, "frames");
    if file_frames.is_empty() {
        return Err("Pixelorama file has no frames".into());
    }
    if file_layers.len() > MAX_LAYERS {
        return Err(format!("Pixelorama project has {} layers; Pivxel opens at most {}", file_layers.len(), MAX_LAYERS));
    }
    for (i, frame) in file_frames.iter().enumerate() {
        let cels = list(frame, "cels").len();
        if cels != file_layers.len() {
            return Err(format!(
                "Pixelorama file is damaged: frame {} has {} cels for {} layers",
                i + 1,
                cels,
                file_layers.len()
            ));
        }
    }

    // Bottom first, so the lowest of several layers with one name keeps it.
    let mut names = Names::default();
    let mut layer_names = Vec::with_capacity(file_layers.len());
    for layer in file_layers {
        let name = name_of(layer, &mut notes);
        layer_names.push(match int_or(layer, "type", LAYER_PIXEL)? {
            LAYER_PIXEL | LAYER_TILEMAP => final_name(&mut names, &name, "layer", "Layer", &mut notes),
            _ => name,
        });
    }

    // Top first: a group always comes above its children, so its parents are
    // already named when they are needed, and no cycle can be built.
    let mut parents: Vec<Option<Parent>> = vec![None; file_layers.len()];
    let mut names = Names::default();
    let mut layer_groups: Vec<LayerGroup> = Vec::new();
    let mut layers: Vec<Source> = Vec::new();
    for (index, layer) in file_layers.iter().enumerate().rev() {
        let mut name = std::mem::take(&mut layer_names[index]);
        let kind = int_or(layer, "type", LAYER_PIXEL)?;
        let parent = int_or(layer, "parent", -1)?;
        let parent = if parent == -1 {
            None
        } else {
            let found = usize::try_from(parent)
                .ok()
                .and_then(|p| parents.get(p).cloned().flatten());
            Some(found.ok_or_else(|| format!("Pixelorama file is damaged: layer '{}' has an invalid parent", name))?)
        };
        match kind {
            LAYER_PIXEL | LAYER_GROUP | LAYER_TILEMAP => {}
            LAYER_3D => {
                notes.add(format!("3D layer '{}'", name));
                continue;
            }
            LAYER_AUDIO => {
                notes.add(format!("audio layer '{}'", name));
                continue;
            }
            _ => {
                notes.add(format!("layer '{}' of unknown type", name));
                continue;
            }
        }

        if kind == LAYER_GROUP {
            name = final_name(&mut names, &name, "group", "Group", &mut notes);
        }
        let owner = format!("{} '{}'", if kind == LAYER_GROUP { "group" } else { "layer" }, name);
        let locked = layer["locked"].as_bool().unwrap_or(false) || parent.as_ref().is_some_and(|p| p.locked);
        let depth = parent.as_ref().map_or(0, |p| p.depth) + 1;
        let group = parent.map(|p| p.name);

        if layer["effects"].as_array().is_some_and(|e| !e.is_empty()) {
            notes.add(format!("effects of {}", owner));
        }
        if present(&layer["clipping_mask"]) {
            notes.add(format!("clipping mask of {}", owner));
        }
        // Godot's text for "no keyframes" is {"opacity": {}}.
        let animated: String = layer["animated_params"].as_str().unwrap_or("").split_whitespace().collect();
        if animated.contains("\"opacity\"") && !animated.contains("\"opacity\":{}") {
            notes.add(format!("animated opacity of {}", owner));
        }
        if present(&layer["user_data"]) {
            notes.add(format!("user data of {}", owner));
        }

        let mut mode = int_or(layer, "blend_mode", 0)?;
        // Erase was added in format 4 as id 1.
        if version < 4 && mode >= 1 {
            mode = mode.saturating_add(1);
        }
        let visible = layer["visible"].as_bool().unwrap_or(true);
        let alpha = opacity(&layer["opacity"])?;

        if kind == LAYER_GROUP {
            if depth > MAX_GROUP_DEPTH {
                return Err(format!("Pixelorama groups are nested over {} levels deep", MAX_GROUP_DEPTH));
            }
            for frame in file_frames {
                note_cel_extras(&frame["cels"][index], &owner, &mut notes);
            }
            let group_opacity = if mode == PASS_THROUGH {
                if alpha != 1.0 {
                    notes.add(format!("opacity of pass-through group '{}'", name));
                }
                255
            } else {
                notes.add(format!("blending of group '{}' (Pixelorama blends it as one image)", name));
                for frame in file_frames {
                    if opacity(&frame["cels"][index]["opacity"])? != 1.0 {
                        notes.add(format!("cel opacity of group '{}'", name));
                    }
                }
                (alpha * 255.0).round() as u8
            };
            layer_groups.push(LayerGroup {
                name: name.clone(),
                visible,
                opacity: group_opacity,
                collapsed: !layer["expanded"].as_bool().unwrap_or(true),
                parent: group,
            });
            parents[index] = Some(Parent { name, locked, depth });
            continue;
        }

        if kind == LAYER_TILEMAP {
            notes.add(format!("tilemap data of layer '{}' (imported as a normal layer)", name));
        }
        let blend = BlendMode::from_pixelorama(mode).unwrap_or_else(|| {
            notes.add(format!("blend mode {} of layer '{}' (imported as normal)", blend_name(mode), name));
            BlendMode::Normal
        });
        layers.push(Source {
            index,
            name,
            visible,
            locked,
            opacity: alpha,
            blend,
            group,
        });
    }
    layers.reverse();
    if layers.is_empty() {
        return Err("Pixelorama file has no pixel layers".into());
    }
    (width as u64 * height as u64 * 4)
        .checked_mul(file_frames.len() as u64)
        .and_then(|n| n.checked_mul(layers.len() as u64))
        .filter(|&n| n <= MAX_PIXEL_BYTES)
        .ok_or("Pixelorama project is over 512 MB of pixels")?;

    // A whole FPS that Pivxel has leaves only the different frames with a time of their own.
    let fps = positive(&data["fps"], 6.0, "fps")?;
    let exact_fps = fps.fract() == 0.0 && (1.0..=24.0).contains(&fps);
    let new_fps = fps.round().clamp(1.0, 24.0) as u32;
    if !exact_fps {
        notes.add(format!("{} fps (frames keep their times, but new frames use {} fps)", data["fps"], new_fps));
    }

    let canvas = (width as usize) * (height as usize);
    let mut read_bytes = 0u64;
    let mut frames: Vec<Frame> = Vec::with_capacity(file_frames.len());
    for (fi, frame) in file_frames.iter().enumerate() {
        if present(&frame["user_data"]) {
            notes.add("user data of frames");
        }
        // Old files list the durations at the root.
        let duration = match &frame["duration"] {
            Value::Null => &data["frame_duration"][fi],
            own => own,
        };
        let duration = positive(duration, 1.0, "frame duration")?;
        let duration_ms = if exact_fps && duration == 1.0 {
            None
        } else {
            let ms = (duration * 1000.0 / fps).round();
            let allowed = ms.clamp(MIN_FRAME_MS as f64, MAX_FRAME_MS as f64);
            if allowed != ms {
                notes.add(format!("frame durations outside {}..={} ms (adjusted)", MIN_FRAME_MS, MAX_FRAME_MS));
            }
            Some(allowed as u32)
        };

        let mut out = Vec::with_capacity(layers.len());
        for source in &layers {
            let cel = &frame["cels"][source.index];
            note_cel_extras(cel, &format!("layer '{}'", source.name), &mut notes);
            let (x0, y0) = pair(&cel["offset"], (0, 0), "cel offset")?;
            let (cw, ch) = pair(&cel["image_size"], (width as i64, height as i64), "cel size")?;
            let need = u64::try_from(cw)
                .ok()
                .zip(u64::try_from(ch).ok())
                .and_then(|(w, h)| w.checked_mul(h)?.checked_mul(4))
                .filter(|&n| n <= MAX_CEL_BYTES)
                .ok_or_else(|| format!("Pixelorama file is damaged: cel size {}x{}", cw, ch))?;
            read_bytes += need;
            if read_bytes > MAX_PIXEL_BYTES {
                return Err("Pixelorama project is over 512 MB of pixels".into());
            }
            let path = format!("image_data/frames/{}/layer_{}", fi + 1, source.index + 1);
            let raw = read_entry(&mut zip, &path, need)?;
            if raw.len() as u64 != need {
                return Err(format!("Pixelorama file is damaged: {} has the wrong size", path));
            }

            let mut pixels = vec![RgbaColor::TRANSPARENT; canvas];
            let mut outside = false;
            for (i, p) in raw.chunks_exact(4).enumerate() {
                let x = x0 + i as i64 % cw;
                let y = y0 + i as i64 / cw;
                if (0..width as i64).contains(&x) && (0..height as i64).contains(&y) {
                    pixels[y as usize * width as usize + x as usize] = RgbaColor::new(p[0], p[1], p[2], p[3]);
                } else if p[3] != 0 {
                    outside = true;
                }
            }
            if outside {
                notes.add(format!("pixels outside the canvas on layer '{}'", source.name));
            }
            let mut layer = Layer::new(source.name.clone(), 0, 0, RgbaColor::TRANSPARENT);
            layer.pixels = pixels;
            layer.visible = source.visible;
            layer.locked = source.locked;
            layer.opacity = (source.opacity * opacity(&cel["opacity"])? * 255.0).round() as u8;
            layer.blend = source.blend;
            layer.group = source.group.clone();
            out.push(layer);
        }
        frames.push(Frame { layers: out, duration_ms });
    }

    // Linked cels stay linked only if what was imported is identical.
    let mut next_link = 1u32;
    for (li, source) in layers.iter().enumerate() {
        let layer = &file_layers[source.index];
        let mut sets: Vec<&[Value]> = list(layer, "link_sets").iter().map(|s| list(s, "cels")).collect();
        if sets.is_empty() {
            sets.push(list(layer, "linked_cels"));
        }
        // Each frame is looked at once, however often the file repeats it.
        let mut taken = vec![false; frames.len()];
        for set in sets {
            let members: Vec<usize> = set
                .iter()
                .filter_map(|v| usize::try_from(int(v)?).ok())
                .filter(|&f| f < taken.len() && !std::mem::replace(&mut taken[f], true))
                .collect();
            if members.len() < 2 {
                continue;
            }
            let first = &frames[members[0]].layers[li].pixels;
            if members.iter().all(|&f| frames[f].layers[li].pixels == *first) {
                for f in members {
                    frames[f].layers[li].link_group = Some(next_link);
                }
                next_link += 1;
            } else {
                notes.add(format!("linked cels of layer '{}' (their pixels differ)", source.name));
            }
        }
    }

    // Tags count from 1 in the file.
    let mut names = Names::default();
    let mut tags = Vec::new();
    for tag in list(&data, "tags") {
        let old = name_of(tag, &mut notes);
        let range = int(&tag["from"])
            .zip(int(&tag["to"]))
            .filter(|&(from, to)| from >= 1 && from <= to && to <= frames.len() as i64);
        let Some((from, to)) = range else {
            notes.add(format!("tag '{}' (frames out of range)", old));
            continue;
        };
        let name = final_name(&mut names, &old, "tag", "Tag", &mut notes);
        if present(&tag["user_data"]) {
            notes.add("user data of tags");
        }
        tags.push(AnimationTag { name, from: from as usize - 1, to: to as usize - 1, direction: TagDirection::Forward });
    }
    if !tags.is_empty() {
        notes.add("tag colors");
    }

    for (key, what) in [
        ("tilesets", "tilesets"),
        ("palettes", "palettes"),
        ("brushes", "brushes"),
        ("guides", "guides"),
        ("reference_images", "reference images"),
        ("vanishing_points", "vanishing points"),
        ("user_data", "project user data"),
        ("license", "license"),
        ("author_display_name", "author information"),
        ("author_real_name", "author information"),
        ("author_contact", "author information"),
        ("author_company", "author information"),
    ] {
        if present(&data[key]) {
            notes.add(what);
        }
    }

    let mut doc = CanvasDocument::new_canvas(width, height, RgbaColor::TRANSPARENT)?;
    let current = |key: &str| int(&data[key]).and_then(|n| usize::try_from(n).ok()).unwrap_or(0);
    doc.active_frame = current("current_frame").min(frames.len() - 1);
    let current_layer = current("current_layer");
    doc.active_layer = layers.iter().filter(|l| l.index < current_layer).count().min(layers.len() - 1);
    doc.frames = frames;
    doc.layer_groups = layer_groups;
    doc.tags = tags;
    doc.set_fps(new_fps);
    Ok((doc, ImportNotes { skipped: notes.list }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::io::Write;
    use zip::write::SimpleFileOptions;
    use zip::CompressionMethod;

    type Files = Vec<(String, Vec<u8>)>;

    fn layer(name: &str) -> Value {
        json!({"name": name, "visible": true, "locked": false, "opacity": 1.0, "blend_mode": 0,
               "parent": -1, "type": 0})
    }

    fn group(name: &str) -> Value {
        json!({"name": name, "visible": true, "opacity": 1.0, "blend_mode": -2, "parent": -1,
               "type": 1, "expanded": true})
    }

    /// A 4x3 project at 6 fps with one cel per layer in every frame.
    fn project(layers: Vec<Value>, frames: usize) -> Value {
        let cels = vec![json!({"opacity": 1.0, "z_index": 0}); layers.len()];
        json!({"pxo_version": 8, "size_x": 4, "size_y": 3, "color_mode": 5, "fps": 6.0,
               "frames": vec![json!({"cels": cels, "duration": 1.0}); frames], "layers": layers})
    }

    fn simple() -> Value {
        project(vec![layer("Body")], 1)
    }

    /// Transparent pixel files for every pixel and tilemap cel, sized as `data` says.
    fn cel_files(data: &Value) -> Files {
        let mut files = Files::new();
        for (f, frame) in list(data, "frames").iter().enumerate() {
            for (l, lay) in list(data, "layers").iter().enumerate() {
                if matches!(int(&lay["type"]).unwrap_or(0), 0 | 3) {
                    let (w, h) = pair(&frame["cels"][l]["image_size"], (int(&data["size_x"]).unwrap(), int(&data["size_y"]).unwrap()), "cel size").unwrap();
                    files.push((format!("image_data/frames/{}/layer_{}", f + 1, l + 1), vec![0; (w * h * 4) as usize]));
                }
            }
        }
        files
    }

    fn zip_of(entries: &[(&str, &[u8])], method: CompressionMethod) -> Vec<u8> {
        let mut w = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for (name, body) in entries {
            w.start_file(*name, SimpleFileOptions::default().compression_method(method)).unwrap();
            w.write_all(body).unwrap();
        }
        w.finish().unwrap().into_inner()
    }

    fn pack_files(data: &Value, files: &Files) -> Vec<u8> {
        let json = serde_json::to_vec(data).unwrap();
        let mut entries: Vec<(&str, &[u8])> = vec![("data.json", &json)];
        entries.extend(files.iter().map(|(n, b)| (n.as_str(), b.as_slice())));
        zip_of(&entries, CompressionMethod::Deflated)
    }

    fn pack(data: &Value) -> Vec<u8> {
        pack_files(data, &cel_files(data))
    }

    /// Replaces the pixels of frame `f`, layer `l` (both from 1).
    fn set(files: &mut Files, f: usize, l: usize, pixels: Vec<u8>) {
        let name = format!("image_data/frames/{f}/layer_{l}");
        files.iter_mut().find(|(n, _)| *n == name).unwrap().1 = pixels;
    }

    fn open(data: &Value) -> (CanvasDocument, Vec<String>) {
        let (doc, notes) = parse_pixelorama(&pack(data)).unwrap();
        (doc, notes.skipped)
    }

    fn error(data: &Value) -> String {
        parse_pixelorama(&pack(data)).unwrap_err()
    }

    fn noted(notes: &[String], text: &str) -> bool {
        notes.iter().any(|n| n.contains(text))
    }

    #[test]
    fn size_layers_and_pixels_come_across() {
        let mut data = project(vec![layer("Bottom"), layer("Top")], 1);
        data["layers"][0]["visible"] = json!(false);
        data["layers"][1]["locked"] = json!(true);
        data["size_x"] = json!(4.0);
        data["frames"][0]["cels"][1]["offset"] = json!("(2, 1)");
        data["frames"][0]["cels"][1]["image_size"] = json!("Vector2i(2, 1)");
        let mut files = cel_files(&data);
        set(&mut files, 1, 2, vec![10, 20, 30, 40, 50, 60, 70, 0]);
        let (doc, notes) = parse_pixelorama(&pack_files(&data, &files)).unwrap();
        assert_eq!((doc.width, doc.height, doc.frames.len()), (4, 3, 1));
        let l = &doc.frames[0].layers;
        assert_eq!((l[0].name.as_str(), l[0].visible, l[0].locked), ("Bottom", false, false));
        assert_eq!((l[1].name.as_str(), l[1].visible, l[1].locked), ("Top", true, true));
        // Offset (2, 1) of a 4-wide canvas; color and alpha untouched, even at alpha 0.
        assert_eq!(l[1].pixels[6], RgbaColor::new(10, 20, 30, 40));
        assert_eq!(l[1].pixels[7], RgbaColor::new(50, 60, 70, 0));
        assert_eq!(l[1].pixels.iter().filter(|p| **p != RgbaColor::new(0, 0, 0, 0)).count(), 2);
        assert!(notes.skipped.is_empty(), "{:?}", notes.skipped);
        crate::project::validate_project(&doc).unwrap();
    }

    #[test]
    fn pixels_outside_the_canvas_are_noted_once_per_layer() {
        let mut data = project(vec![layer("Body")], 2);
        for f in 0..2 {
            data["frames"][f]["cels"][0]["offset"] = json!("(-1, 0)");
            data["frames"][f]["cels"][0]["image_size"] = json!("Vector2i(2, 1)");
        }
        let mut files = cel_files(&data);
        // Only transparent pixels fall outside: nothing to report.
        set(&mut files, 1, 1, vec![9, 9, 9, 0, 1, 2, 3, 255]);
        let (doc, notes) = parse_pixelorama(&pack_files(&data, &files)).unwrap();
        assert_eq!(doc.frames[0].layers[0].pixels[0], RgbaColor::new(1, 2, 3, 255));
        assert!(notes.skipped.is_empty(), "{:?}", notes.skipped);
        set(&mut files, 1, 1, vec![9, 9, 9, 255, 1, 2, 3, 255]);
        set(&mut files, 2, 1, vec![9, 9, 9, 255, 1, 2, 3, 255]);
        let (_, notes) = parse_pixelorama(&pack_files(&data, &files)).unwrap();
        assert_eq!(notes.skipped, ["pixels outside the canvas on layer 'Body'"]);
    }

    #[test]
    fn layer_and_cel_opacity_multiply_per_frame() {
        let mut data = project(vec![layer("Body")], 2);
        data["layers"][0]["opacity"] = json!(0.5);
        data["frames"][1]["cels"][0]["opacity"] = json!(0.5);
        let (doc, _) = open(&data);
        assert_eq!(doc.frames[0].layers[0].opacity, 128);
        assert_eq!(doc.frames[1].layers[0].opacity, 64);
    }

    #[test]
    fn blend_modes_map_or_become_normal_with_a_note() {
        let mut data = project(vec![layer("A"), layer("B")], 1);
        data["layers"][0]["blend_mode"] = json!(3.0);
        data["layers"][1]["blend_mode"] = json!(5);
        let (doc, notes) = open(&data);
        assert_eq!(doc.frames[0].layers[0].blend, BlendMode::Multiply);
        assert_eq!(doc.frames[0].layers[1].blend, BlendMode::Normal);
        assert_eq!(notes, ["blend mode linear burn of layer 'B' (imported as normal)"]);
        // Before format 4 there was no Erase, so ids from 1 on are shifted.
        data["pxo_version"] = json!(3);
        data["layers"][1]["blend_mode"] = json!(1);
        let (doc, notes) = open(&data);
        assert_eq!(doc.frames[0].layers[0].blend, BlendMode::ColorBurn);
        assert_eq!(doc.frames[0].layers[1].blend, BlendMode::Darken);
        assert!(notes.is_empty(), "{notes:?}");
        // A file without a version is format 1.
        data.as_object_mut().unwrap().remove("pxo_version");
        assert_eq!(open(&data).0.frames[0].layers[0].blend, BlendMode::ColorBurn);
    }

    #[test]
    fn version_and_color_mode() {
        let mut data = simple();
        data["pxo_version"] = json!(9);
        assert!(noted(&open(&data).1, "newer .pxo format 9"));
        data["pxo_version"] = json!(8);
        for mode in [-1, 5, 40, 48] {
            data["color_mode"] = json!(mode);
            assert_eq!(noted(&open(&data).1, "indexed color mode (opened as RGBA)"), mode != 5, "{mode}");
        }
        data.as_object_mut().unwrap().remove("color_mode");
        assert!(open(&data).1.is_empty());
        data["color_mode"] = json!(3);
        assert!(error(&data).contains("color mode 3"));
    }

    #[test]
    fn tilemaps_become_layers_and_3d_and_audio_are_left_out() {
        let mut data = project(vec![layer("Map"), layer("Cube"), layer("Song"), layer("Top")], 1);
        data["layers"][0]["type"] = json!(3);
        data["layers"][1]["type"] = json!(2);
        data["layers"][2]["type"] = json!(4);
        data["current_layer"] = json!(3);
        let (doc, notes) = open(&data);
        let names: Vec<&str> = doc.frames[0].layers.iter().map(|l| l.name.as_str()).collect();
        assert_eq!(names, ["Map", "Top"]);
        assert_eq!(doc.active_layer, 1);
        assert!(noted(&notes, "tilemap data of layer 'Map'"));
        assert!(noted(&notes, "3D layer 'Cube'"));
        assert!(noted(&notes, "audio layer 'Song'"));
        data["layers"] = json!([data["layers"][2]]);
        data["frames"][0]["cels"] = json!([{}]);
        assert!(error(&data).contains("no pixel layers"));
    }

    #[test]
    fn groups_keep_nesting_visibility_and_collapse() {
        // Bottom to top: a, b (children), "G" inside the outer "G", c.
        let mut data = project(vec![layer("a"), group("G"), group("G"), layer("c")], 1);
        data["layers"][0]["parent"] = json!(1);
        data["layers"][1]["parent"] = json!(2);
        data["layers"][1]["expanded"] = json!(false);
        data["layers"][2]["visible"] = json!(false);
        let (doc, notes) = open(&data);
        assert_eq!(notes, ["name of group 'G' (renamed to 'G 2')"]);
        let g = &doc.layer_groups;
        assert_eq!(g.len(), 2);
        assert_eq!((g[0].name.as_str(), g[0].visible, g[0].collapsed, g[0].parent.as_deref()), ("G", false, false, None));
        assert_eq!((g[1].name.as_str(), g[1].visible, g[1].collapsed, g[1].parent.as_deref()), ("G 2", true, true, Some("G")));
        let l = &doc.frames[0].layers;
        assert_eq!(l.len(), 2);
        assert_eq!(l[0].group.as_deref(), Some("G 2"));
        assert_eq!(l[1].group, None);
        assert!(!doc.effective_layer_visibility(&l[0]));
    }

    #[test]
    fn group_opacity_depends_on_pass_through() {
        let mut data = project(vec![layer("a"), group("G")], 1);
        data["layers"][0]["parent"] = json!(1);
        data["layers"][1]["opacity"] = json!(0.5);
        data["frames"][0]["cels"][1]["opacity"] = json!(0.5);
        let (doc, notes) = open(&data);
        assert_eq!(doc.layer_groups[0].opacity, 255);
        assert_eq!(notes, ["opacity of pass-through group 'G'"]);
        data["layers"][1]["blend_mode"] = json!(0);
        let (doc, notes) = open(&data);
        assert_eq!(doc.layer_groups[0].opacity, 128);
        assert!(noted(&notes, "blending of group 'G'"));
        assert!(noted(&notes, "cel opacity of group 'G'"));
    }

    #[test]
    fn invalid_parents_are_errors() {
        let base = project(vec![layer("a"), group("G"), group("H")], 1);
        for (child, parent) in [(1, json!(1)), (2, json!(1)), (0, json!(3)), (0, json!(-2)), (1, json!(0)), (0, json!("x"))] {
            let mut data = base.clone();
            data["layers"][child]["parent"] = parent.clone();
            assert!(error(&data).contains("parent"), "layer {child} parent {parent}");
        }
        // A two-group cycle.
        let mut data = base.clone();
        data["layers"][1]["parent"] = json!(2);
        data["layers"][2]["parent"] = json!(1);
        assert!(error(&data).contains("parent"));
    }

    #[test]
    fn linked_cels_link_only_when_identical() {
        let mut data = project(vec![layer("a")], 4);
        data["layers"][0]["link_sets"] = json!([{"cels": [0, 2.0, 99, -1, 0], "hue": 0.5}, {"cels": [1, 3]}]);
        let mut files = cel_files(&data);
        set(&mut files, 4, 1, vec![1; 48]);
        let (doc, notes) = parse_pixelorama(&pack_files(&data, &files)).unwrap();
        let ids: Vec<Option<u32>> = doc.frames.iter().map(|f| f.layers[0].link_group).collect();
        assert_eq!(ids, [Some(1), None, Some(1), None]);
        assert_eq!(notes.skipped, ["linked cels of layer 'a' (their pixels differ)"]);
        // The old spelling holds a single set.
        data["layers"][0].as_object_mut().unwrap().remove("link_sets");
        data["layers"][0]["linked_cels"] = json!([1, 2]);
        let (doc, _) = open(&data);
        let ids: Vec<Option<u32>> = doc.frames.iter().map(|f| f.layers[0].link_group).collect();
        assert_eq!(ids, [None, Some(1), Some(1), None]);
    }

    fn durations(doc: &CanvasDocument) -> Vec<Option<u32>> {
        doc.frames.iter().map(|f| f.duration_ms).collect()
    }

    #[test]
    fn whole_fps_keeps_only_different_durations() {
        let mut data = project(vec![layer("a")], 3);
        data["frames"][1]["duration"] = json!(2);
        data["frames"][2].as_object_mut().unwrap().remove("duration");
        let (doc, notes) = open(&data);
        assert_eq!(doc.fps, 6);
        assert_eq!(durations(&doc), [None, Some(333), None]);
        assert!(notes.is_empty(), "{notes:?}");
        // Old files list the durations at the root.
        data["frames"][1].as_object_mut().unwrap().remove("duration");
        data["frame_duration"] = json!([1, 1, 3]);
        data["frames"][0].as_object_mut().unwrap().remove("duration");
        assert_eq!(durations(&open(&data).0), [None, None, Some(500)]);
        data.as_object_mut().unwrap().remove("fps");
        assert_eq!(open(&data).0.fps, 6);
    }

    #[test]
    fn other_fps_gives_every_frame_its_own_time() {
        let mut data = project(vec![layer("a")], 2);
        data["fps"] = json!(30);
        let (doc, notes) = open(&data);
        assert_eq!((doc.fps, durations(&doc)), (24, vec![Some(33), Some(33)]));
        assert_eq!(notes, ["30 fps (frames keep their times, but new frames use 24 fps)"]);
        data["fps"] = json!(2.5);
        let (doc, notes) = open(&data);
        assert_eq!(notes, ["2.5 fps (frames keep their times, but new frames use 3 fps)"]);
        assert_eq!((doc.fps, durations(&doc)), (3, vec![Some(400), Some(400)]));
        data["fps"] = json!(0.05);
        data["frames"][1]["duration"] = json!(0.0001);
        let (doc, notes) = open(&data);
        assert_eq!((doc.fps, durations(&doc)), (1, vec![Some(10_000), Some(10)]));
        assert_eq!(notes, [
            "0.05 fps (frames keep their times, but new frames use 1 fps)",
            "frame durations outside 10..=10000 ms (adjusted)",
        ]);
    }

    #[test]
    fn bad_fps_or_duration_is_an_error() {
        for bad in [json!(0), json!(-6), json!("fast"), json!([])] {
            let mut data = simple();
            data["fps"] = bad.clone();
            assert!(error(&data).contains("fps"), "{bad}");
            let mut data = simple();
            data["frames"][0]["duration"] = bad.clone();
            assert!(error(&data).contains("frame duration"), "{bad}");
        }
    }

    #[test]
    fn tags_count_from_one_and_get_unique_names() {
        let mut data = project(vec![layer("a")], 3);
        data["tags"] = json!([
            {"name": "walk", "color": "ff0000ff", "from": 1, "to": 2},
            {"name": "walk", "from": 3.0, "to": 3.0},
            {"name": "  ", "from": 1, "to": 3},
            {"name": "zero", "from": 0, "to": 1},
            {"name": "long", "from": 2, "to": 4},
            {"name": "back", "from": 3, "to": 2},
        ]);
        let (doc, notes) = open(&data);
        let tags: Vec<(&str, usize, usize)> = doc.tags.iter().map(|t| (t.name.as_str(), t.from, t.to)).collect();
        assert_eq!(tags, [("walk", 0, 1), ("walk 2", 2, 2), ("Tag", 0, 2)]);
        assert!(noted(&notes, "tag 'walk' (renamed to 'walk 2')"));
        assert!(noted(&notes, "(renamed to 'Tag')"));
        for name in ["zero", "long", "back"] {
            assert!(noted(&notes, &format!("tag '{name}' (frames out of range)")), "{name}");
        }
        assert!(noted(&notes, "tag colors"));
    }

    #[test]
    fn current_frame_and_layer_are_kept() {
        let mut data = project(vec![layer("a"), group("G"), layer("b"), layer("c")], 3);
        data["current_frame"] = json!(2.0);
        data["current_layer"] = json!(2);
        let (doc, _) = open(&data);
        assert_eq!((doc.active_frame, doc.active_layer), (2, 1));
        data["current_frame"] = json!(99);
        data["current_layer"] = json!(-5);
        let (doc, _) = open(&data);
        assert_eq!((doc.active_frame, doc.active_layer), (2, 0));
    }

    #[test]
    fn what_cannot_come_across_is_noted() {
        let still = "Dictionary[String, Dictionary]({\n\"opacity\": {}\n})";
        let mut data = project(vec![layer("a")], 2);
        data["layers"][0]["animated_params"] = json!(still);
        data["layers"][0]["effects"] = json!([]);
        for key in ["palettes", "brushes", "guides", "reference_images", "vanishing_points", "tags", "tilesets"] {
            data[key] = json!([]);
        }
        for key in ["user_data", "license", "author_display_name", "author_real_name", "author_contact", "author_company"] {
            data[key] = json!("");
        }
        assert_eq!(open(&data).1, Vec::<String>::new());

        data["layers"][0]["animated_params"] = json!("Dictionary[String, Dictionary]({\n\"opacity\": {\n0: {\"value\": 0.5}\n}\n})");
        data["layers"][0]["effects"] = json!([{"name": "outline"}]);
        data["layers"][0]["clipping_mask"] = json!(true);
        data["layers"][0]["user_data"] = json!("hello");
        for f in 0..2 {
            data["frames"][f]["cels"][0]["z_index"] = json!(1.0);
            data["frames"][f]["cels"][0]["user_data"] = json!("hi");
        }
        data["frames"][0]["user_data"] = json!("hi");
        for key in ["tilesets", "palettes", "brushes", "guides", "reference_images", "vanishing_points"] {
            data[key] = json!([{}]);
        }
        for key in ["user_data", "license", "author_display_name", "author_real_name", "author_contact", "author_company"] {
            data[key] = json!("x");
        }
        let (_, mut notes) = open(&data);
        notes.sort();
        let mut expected = [
            "animated opacity of layer 'a'", "effects of layer 'a'", "clipping mask of layer 'a'",
            "user data of layer 'a'", "z-index of layer 'a'", "user data of frames", "tilesets", "palettes", "brushes",
            "guides", "reference images", "vanishing points", "project user data", "license",
            "author information",
        ];
        expected.sort();
        assert_eq!(notes, expected);
    }

    #[test]
    fn huge_names_are_shortened() {
        let mut data = simple();
        data["layers"][0]["name"] = json!("x".repeat(100_000));
        let (doc, notes) = open(&data);
        assert_eq!(doc.frames[0].layers[0].name.len(), 256);
        assert!(noted(&notes, "long names"));
    }

    #[test]
    fn layer_names_are_trimmed_and_unique_from_the_bottom() {
        let mut data = project(vec![layer("Body"), layer(" Body "), layer("  "), layer("Body")], 1);
        data["layers"][3]["effects"] = json!([{"name": "outline"}]);
        data["layers"][3]["blend_mode"] = json!(5);
        data["frames"][0]["cels"][3]["z_index"] = json!(1);
        let (mut doc, notes) = open(&data);
        let names = |doc: &CanvasDocument| doc.frames[0].layers.iter().map(|l| l.name.clone()).collect::<Vec<_>>();
        assert_eq!(names(&doc), ["Body", "Body 2", "Layer", "Body 3"]);
        assert_eq!(notes, [
            "name of layer ' Body ' (renamed to 'Body 2')",
            "name of layer '  ' (renamed to 'Layer')",
            "name of layer 'Body' (renamed to 'Body 3')",
            "effects of layer 'Body 3'",
            "blend mode linear burn of layer 'Body 3' (imported as normal)",
            "z-index of layer 'Body 3'",
        ]);
        // Pivxel finds the layer by name.
        doc.manage_layer("delete", "Body 2").unwrap();
        assert_eq!(names(&doc), ["Body", "Layer", "Body 3"]);
    }

    #[test]
    fn control_characters_are_removed_from_names() {
        let mut data = project(vec![layer("a\u{1b}[2J"), group("G\n\u{7f}")], 1);
        data["tags"] = json!([{"name": "w\u{9b}alk\r", "from": 1, "to": 1}]);
        let (doc, notes) = open(&data);
        assert_eq!(doc.frames[0].layers[0].name, "a[2J");
        assert_eq!(doc.layer_groups[0].name, "G");
        assert_eq!(doc.tags[0].name, "walk");
        assert_eq!(notes, ["control characters in names (removed)", "tag colors"]);
    }

    #[test]
    fn over_1000_layers_is_an_error() {
        let mut layers = vec![layer("a"); 999];
        layers.push(group("G"));
        open(&project(layers.clone(), 1));
        layers.push(group("H"));
        let e = parse_pixelorama(&pack_files(&project(layers, 1), &Files::new())).unwrap_err();
        assert!(e.contains("1001 layers"), "{e}");
    }

    #[test]
    fn groups_nest_32_levels_at_most() {
        let nested = |levels: usize| {
            let mut layers = vec![layer("a")];
            layers.extend((0..levels).map(|i| group(&format!("G{i}"))));
            let mut data = project(layers, 1);
            for i in 0..levels {
                data["layers"][i]["parent"] = json!(i + 1);
            }
            // The outermost group hides the layer.
            data["layers"][levels]["visible"] = json!(false);
            data
        };
        let (doc, _) = open(&nested(32));
        assert!(!doc.effective_layer_visibility(&doc.frames[0].layers[0]));
        assert!(error(&nested(33)).contains("32 levels"));
    }

    #[test]
    fn locked_groups_lock_the_layers_inside() {
        let mut data = project(vec![layer("a"), group("In"), layer("b"), group("Out"), layer("c")], 1);
        data["layers"][0]["parent"] = json!(1);
        data["layers"][1]["parent"] = json!(3);
        data["layers"][2]["parent"] = json!(3);
        let locked = |data: &Value| open(data).0.frames[0].layers.iter().map(|l| l.locked).collect::<Vec<_>>();
        data["layers"][1]["locked"] = json!(true);
        assert_eq!(locked(&data), [true, false, false]);
        data["layers"][1]["locked"] = json!(false);
        data["layers"][3]["locked"] = json!(true);
        assert_eq!(locked(&data), [true, true, false]);
    }

    #[test]
    fn group_cel_extras_are_noted_once() {
        let mut data = project(vec![layer("a"), group("G"), group("G")], 2);
        data["layers"][1]["user_data"] = json!("hi");
        for f in 0..2 {
            data["frames"][f]["cels"][1]["user_data"] = json!("hi");
            data["frames"][f]["cels"][1]["z_index"] = json!(-1);
        }
        assert_eq!(open(&data).1, [
            "name of group 'G' (renamed to 'G 2')", "user data of group 'G 2'", "z-index of group 'G 2'",
        ]);
    }

    #[test]
    fn not_a_zip_and_damaged_files() {
        let old = parse_pixelorama(b"{\"pixelorama_version\":\"v0.11\"}").unwrap_err();
        assert!(old.contains("0.x") && old.contains("1.x"), "{old}");
        assert!(parse_pixelorama(b"").is_err());
        assert!(parse_pixelorama(b"PK\x03\x04 nonsense").unwrap_err().contains("damaged"));
        let none = zip_of(&[("mimetype", b"x")], CompressionMethod::Deflated);
        assert!(parse_pixelorama(&none).unwrap_err().contains("data.json"));
        let bad = zip_of(&[("data.json", b"{\"size_x\":")], CompressionMethod::Deflated);
        assert!(parse_pixelorama(&bad).unwrap_err().contains("data.json"));
    }

    #[test]
    fn cel_errors() {
        let data = simple();
        let missing = pack_files(&data, &Files::new());
        assert!(parse_pixelorama(&missing).unwrap_err().contains("image_data/frames/1/layer_1"));
        for len in [0, 47, 49] {
            let mut files = cel_files(&data);
            set(&mut files, 1, 1, vec![0; len]);
            assert!(parse_pixelorama(&pack_files(&data, &files)).unwrap_err().contains("wrong size"), "{len}");
        }
        for size in ["Vector2i(100000, 100000)", "Vector2i(2147483647, 2147483647)", "Vector2i(-1, 3)"] {
            let mut data = simple();
            data["frames"][0]["cels"][0]["image_size"] = json!(size);
            let e = parse_pixelorama(&pack_files(&data, &Files::new())).unwrap_err();
            assert!(e.contains("cel size"), "{size}: {e}");
        }
        for offset in ["44, 1", "(1)", "(a, b)", "(0.5, 0)", "(1e30, 0)"] {
            let mut data = simple();
            data["frames"][0]["cels"][0]["offset"] = json!(offset);
            assert!(error(&data).contains("offset"), "{offset}");
        }
    }

    #[test]
    fn structure_errors() {
        let mut data = simple();
        data["frames"][0]["cels"] = json!([]);
        assert!(error(&data).contains("0 cels for 1 layers"));
        data["frames"] = json!([]);
        assert!(error(&data).contains("no frames"));
        for (w, h) in [(513, 3), (4, 513), (0, 3), (-4, 3), (1i64 << 40, 3)] {
            let mut data = simple();
            data["size_x"] = json!(w);
            data["size_y"] = json!(h);
            let e = parse_pixelorama(&pack_files(&data, &Files::new())).unwrap_err();
            assert!(e.contains("at most 512x512"), "{w}x{h}: {e}");
        }
    }

    #[test]
    fn over_512_mb_of_pixels_is_an_error() {
        // 512x512x4 is 1 MB a cel, so 513 frames are just over the limit.
        let mut data = project(vec![layer("a")], 513);
        data["size_x"] = json!(512);
        data["size_y"] = json!(512);
        let e = parse_pixelorama(&pack_files(&data, &Files::new())).unwrap_err();
        assert!(e.contains("512 MB"), "{e}");
    }

    #[test]
    fn reading_stops_one_byte_past_the_limit() {
        let bytes = zip_of(&[("big", &[7; 1000])], CompressionMethod::Deflated);
        let mut zip = zip::ZipArchive::new(Cursor::new(bytes.as_slice())).unwrap();
        assert_eq!(read_entry(&mut zip, "big", 10).unwrap().len(), 11);
        assert_eq!(read_entry(&mut zip, "big", 1000).unwrap().len(), 1000);
    }

    #[test]
    fn data_json_over_16_mb_is_an_error() {
        let big = vec![b' '; (16 << 20) + 1];
        let bytes = zip_of(&[("data.json", &big)], CompressionMethod::Stored);
        assert!(parse_pixelorama(&bytes).unwrap_err().contains("over 16 MB"));
    }

    /// A project that reaches every branch, for the damage tests.
    fn rich() -> (Value, Files) {
        let mut data = project(vec![layer("a"), layer("b"), group("G"), layer("s")], 2);
        data["layers"][0]["parent"] = json!(2);
        data["layers"][3]["type"] = json!(4);
        data["layers"][0]["link_sets"] = json!([{"cels": [0, 1]}]);
        data["layers"][1]["linked_cels"] = json!([0, 1]);
        data["layers"][1]["animated_params"] = json!("x");
        data["frames"][0]["cels"][0]["offset"] = json!("(1, 1)");
        data["frames"][0]["cels"][0]["image_size"] = json!("Vector2i(2, 2)");
        data["frame_duration"] = json!([1, 2]);
        data["tags"] = json!([{"name": "t", "from": 1, "to": 2}]);
        data["current_frame"] = json!(1);
        data["current_layer"] = json!(1);
        let files = cel_files(&data);
        (data, files)
    }

    fn must_not_panic(bytes: &[u8]) {
        if let Ok((doc, _)) = parse_pixelorama(bytes) {
            crate::project::validate_project(&doc).unwrap();
            for f in 0..doc.frames.len() {
                doc.composite_frame(f).unwrap();
            }
        }
    }

    #[test]
    fn truncated_files_never_panic() {
        let (data, files) = rich();
        let bytes = pack_files(&data, &files);
        parse_pixelorama(&bytes).unwrap();
        for end in 0..bytes.len() {
            must_not_panic(&bytes[..end]);
        }
    }

    #[test]
    fn altered_bytes_never_panic() {
        let (data, files) = rich();
        let bytes = pack_files(&data, &files);
        let mut seed = 0x2545_F491_4F6C_DD1Du64;
        let mut random = move |n: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed % n as u64) as usize
        };
        for _ in 0..5000 {
            let mut bad = bytes.clone();
            for _ in 0..1 + random(4) {
                let at = random(bad.len());
                bad[at] = random(256) as u8;
            }
            must_not_panic(&bad);
        }
    }

    /// JSON pointers of every value inside `v`.
    fn pointers(v: &Value, at: &str, out: &mut Vec<String>) {
        let children: Vec<(String, &Value)> = match v {
            Value::Object(o) => o.iter().map(|(k, v)| (k.clone(), v)).collect(),
            Value::Array(a) => a.iter().enumerate().map(|(i, v)| (i.to_string(), v)).collect(),
            _ => Vec::new(),
        };
        for (key, child) in children {
            let path = format!("{at}/{key}");
            pointers(child, &path, out);
            out.push(path);
        }
    }

    #[test]
    fn odd_values_in_data_json_never_panic() {
        let (data, files) = rich();
        let odd = [
            json!(null), json!(true), json!(-1), json!(0), json!(1), json!(2), json!(3), json!(2.5),
            json!(1e308), json!(-1e308), json!(i64::MIN), json!(i64::MAX), json!(u64::MAX), json!(""),
            json!("x"), json!("(2147483647, -2147483647)"), json!("(99999999999999999999, 0)"),
            json!("Vector2i(0, 0)"), json!("Vector2i(4096, 4096)"), json!("(NaN, inf)"), json!(")("),
            json!([]), json!([0, 0]), json!([-1, 999999]), json!({}), json!([{"cels": [-1, 1e30]}]),
        ];
        let mut paths = Vec::new();
        pointers(&data, "", &mut paths);
        for path in &paths {
            for value in &odd {
                let mut bad = data.clone();
                *bad.pointer_mut(path).unwrap() = value.clone();
                must_not_panic(&pack_files(&bad, &files));
            }
        }
    }

    #[test]
    fn opens_through_open_any() {
        let dir = std::env::temp_dir().join(format!("pivxel_pxo_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("a.PXO");
        let mut data = simple();
        data["license"] = json!("MIT");
        std::fs::write(&path, pack(&data)).unwrap();
        let (doc, notes) = crate::project::open_any_with_notes(&path).unwrap();
        assert_eq!((doc.width, notes), (4, vec!["license".to_string()]));
        std::fs::remove_dir_all(&dir).ok();
    }
}
