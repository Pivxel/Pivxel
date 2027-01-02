//! Import Piskel `.piskel` files (format 2): layers with their names and
//! opacity, frames and the frame rate become a Pivxel document.
//!
//! The file is JSON, and each entry of `piskel.layers` is one more JSON text:
//! `{name, opacity, frameCount, chunks: [{layout, base64PNG}]}`. A chunk is a
//! PNG sheet of frames, and `layout[column][row]` is the number of the frame in
//! that cell. Older saves have no chunks: one `base64PNG` holds the
//! `frameCount` frames side by side. Layer 0 is the bottom one, as in Pivxel.
//! Format: https://github.com/piskelapp/piskel/blob/master/src/js/utils/serialization/Deserializer.ts
//! Not carried over, with a note: hidden frames (they come in visible), frame
//! rates Pivxel lacks, layer names that have to change and the description.
//! Not carried over, without a note: the project name (a document has none).
//!
//! The file may come from anywhere: everything is read in memory, with limits.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::io::{Cursor, Read};
use std::path::Path;

use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader, Limits, RgbaImage};
use serde::de::{Deserializer, IgnoredAny, MapAccess, SeqAccess, Visitor};
use serde::Deserialize;

use crate::aseprite::ImportNotes;
use crate::canvas::{CanvasDocument, Frame, Layer, RgbaColor};
use crate::preview::base64_decode;

const MAX_FILE_BYTES: usize = 32 << 20;
const MAX_LAYERS: usize = 1000;
/// Limit for the whole imported sprite.
const MAX_PIXEL_BYTES: u64 = 512 << 20;
/// What a frame of one layer counts at least, so that millions of tiny ones
/// can't use up the memory in their bookkeeping.
const MIN_CEL_BYTES: u64 = 1024;
const MAX_NAME_CHARS: usize = 256;
const MAX_REASON_CHARS: usize = 200;
/// Hidden frames listed one by one in the note.
const MAX_LISTED_FRAMES: usize = 10;

/// A number that may be written as text, as Piskel accepts; anything else is
/// `None`. Objects and arrays are skipped without being kept.
struct Loose(Option<f64>);

impl<'de> Deserialize<'de> for Loose {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct Any;
        impl<'de> Visitor<'de> for Any {
            type Value = Loose;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("any value")
            }
            fn visit_f64<E>(self, n: f64) -> Result<Loose, E> {
                Ok(Loose(Some(n).filter(|n| n.is_finite())))
            }
            fn visit_u64<E>(self, n: u64) -> Result<Loose, E> {
                Ok(Loose(Some(n as f64)))
            }
            fn visit_i64<E>(self, n: i64) -> Result<Loose, E> {
                Ok(Loose(Some(n as f64)))
            }
            fn visit_str<E>(self, s: &str) -> Result<Loose, E> {
                Ok(Loose(s.trim().parse().ok().filter(|n: &f64| n.is_finite())))
            }
            fn visit_bool<E>(self, _: bool) -> Result<Loose, E> {
                Ok(Loose(None))
            }
            fn visit_unit<E>(self) -> Result<Loose, E> {
                Ok(Loose(None))
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Loose, A::Error> {
                while seq.next_element::<IgnoredAny>()?.is_some() {}
                Ok(Loose(None))
            }
            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Loose, A::Error> {
                while map.next_entry::<IgnoredAny, IgnoredAny>()?.is_some() {}
                Ok(Loose(None))
            }
        }
        d.deserialize_any(Any)
    }
}

/// Read first: other formats don't have the shape of `Project`.
#[derive(Deserialize)]
struct Header {
    #[serde(rename = "modelVersion")]
    model_version: Option<Loose>,
}

#[derive(Deserialize)]
struct Project {
    piskel: Sprite,
}

#[derive(Deserialize)]
struct Sprite {
    width: u32,
    height: u32,
    /// Each one is a JSON text of its own (`LayerData`).
    layers: Vec<String>,
    fps: Option<Loose>,
    description: Option<String>,
    #[serde(rename = "hiddenFrames")]
    hidden_frames: Option<Vec<Loose>>,
}

#[derive(Deserialize)]
struct LayerData {
    name: Option<String>,
    opacity: Option<Loose>,
    #[serde(rename = "frameCount")]
    frame_count: Option<u32>,
    chunks: Option<Vec<Chunk>>,
    #[serde(rename = "base64PNG")]
    png: Option<String>,
}

#[derive(Deserialize)]
struct Chunk {
    /// `layout[column][row]` is a frame number.
    layout: Vec<Vec<u32>>,
    #[serde(rename = "base64PNG")]
    png: String,
}

/// The reason is cut short: serde's errors repeat the text found in the file.
fn damaged(why: impl std::fmt::Display) -> String {
    let why: String = why.to_string().chars().take(MAX_REASON_CHARS).collect();
    format!("Piskel file is damaged: {}", why)
}

/// A number from the file as text: `Debug` writes huge and tiny ones as 1e308,
/// where `Display` gives hundreds of digits.
fn short_number(n: f64) -> String {
    format!("{:?}", n).trim_end_matches(".0").to_string()
}

const OLD_FORMAT: &str = "This Piskel file has an old format. Open it in Piskel, save it again and import the new file";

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
            let suffix = format!(" {}", n);
            let stem: String = base.chars().take(MAX_NAME_CHARS - suffix.len()).collect();
            name = stem + &suffix;
            n += 1;
        }
        self.next.insert(base.to_string(), n);
        name
    }
}

/// A layer name without control characters (they would reach the console), cut
/// short so a hostile one can't be copied into every frame, trimmed and unique.
fn layer_name(given: &str, names: &mut Names) -> String {
    let clean: String = given.chars().filter(|c| !c.is_control()).take(MAX_NAME_CHARS).collect();
    let trimmed = clean.trim();
    names.unique(if trimmed.is_empty() { "Layer" } else { trimmed })
}

/// The pixels of a sheet that has to measure `width` x `height`.
fn decode_sheet(url: &str, width: u32, height: u32) -> Result<RgbaImage, String> {
    let data = url
        .strip_prefix("data:image/png;base64,")
        .ok_or_else(|| damaged("an image is not a data:image/png;base64 text"))?;
    let bytes = base64_decode(data).map_err(damaged)?;
    let mut reader = ImageReader::with_format(Cursor::new(bytes), ImageFormat::Png);
    let mut limits = Limits::default();
    limits.max_image_width = Some(width);
    limits.max_image_height = Some(height);
    reader.limits(limits);
    // Only the header is read until the size is known to be the expected one.
    let wrong_size = || damaged(format!("an image does not match its layout ({}x{})", width, height));
    let decoder = reader.into_decoder().map_err(|e| match e {
        image::ImageError::Limits(_) => wrong_size(),
        other => damaged(other),
    })?;
    if decoder.dimensions() != (width, height) {
        return Err(wrong_size());
    }
    // 16-bit channels take twice the room.
    if decoder.total_bytes() > MAX_PIXEL_BYTES {
        return Err(damaged("an image is too large"));
    }
    Ok(DynamicImage::from_decoder(decoder).map_err(damaged)?.into_rgba8())
}

fn frame_rate(given: Option<Loose>, notes: &mut Vec<String>) -> u32 {
    match given {
        None => 12,
        Some(Loose(None)) => {
            notes.push("frame rate (not a number; set to 12 fps)".into());
            12
        }
        Some(Loose(Some(fps))) => {
            let used = fps.round().clamp(1.0, 24.0);
            if used != fps {
                notes.push(format!("frame rate {} (Pivxel has 1 to 24 whole frames per second; set to {})", short_number(fps), used));
            }
            used as u32
        }
    }
}

fn note_hidden_frames(hidden: &[Loose], frames: usize, notes: &mut Vec<String>) {
    let hidden: BTreeSet<usize> = hidden
        .iter()
        .filter_map(|f| f.0)
        .filter(|&f| f >= 0.0 && f.fract() == 0.0 && f < frames as f64)
        .map(|f| f as usize)
        .collect();
    if hidden.is_empty() {
        return;
    }
    let listed: Vec<String> = hidden.iter().take(MAX_LISTED_FRAMES).map(|f| (f + 1).to_string()).collect();
    let mut list = listed.join(", ");
    if hidden.len() > listed.len() {
        list.push_str(&format!(" and {} more", hidden.len() - listed.len()));
    }
    notes.push(format!("hidden frames (imported as visible: {})", list));
}

pub fn load_piskel(path: &Path) -> Result<(CanvasDocument, ImportNotes), String> {
    let fail = |e: std::io::Error| format!("Failed to read {}: {}", path.display(), e);
    let mut bytes = Vec::new();
    // One byte over the limit is enough to know, without reading the rest.
    std::fs::File::open(path)
        .map_err(fail)?
        .take(MAX_FILE_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(fail)?;
    parse_piskel(&bytes)
}

pub fn parse_piskel(bytes: &[u8]) -> Result<(CanvasDocument, ImportNotes), String> {
    if bytes.len() > MAX_FILE_BYTES {
        return Err("Piskel file is over 32 MB".into());
    }
    // The first format was a bare list of frames.
    if bytes.iter().find(|b| !b.is_ascii_whitespace()) == Some(&b'[') {
        return Err(OLD_FORMAT.into());
    }
    let header: Header = serde_json::from_slice(bytes).map_err(damaged)?;
    match header.model_version.and_then(|v| v.0) {
        Some(v) if v == 2.0 => {}
        Some(v) if v == 0.0 || v == 1.0 => return Err(OLD_FORMAT.into()),
        Some(v) => return Err(format!("Piskel format {} is not supported, only format 2", short_number(v))),
        None => return Err("Not a Piskel file of format 2 (no modelVersion). If it is an old one, open it in Piskel and save it again".into()),
    }
    let sprite = serde_json::from_slice::<Project>(bytes).map_err(damaged)?.piskel;
    let (width, height) = (sprite.width, sprite.height);
    CanvasDocument::validate_dimensions(width, height)
        .map_err(|_| format!("Sprite is {}x{}; Pivxel sprites can be at most 512x512", width, height))?;
    let layer_count = sprite.layers.len();
    if layer_count == 0 {
        return Err(damaged("it has no layers"));
    }
    if layer_count > MAX_LAYERS {
        return Err(format!("Piskel file has over {} layers", MAX_LAYERS));
    }

    let cel_bytes = (width as u64 * height as u64 * 4).max(MIN_CEL_BYTES);
    let mut frames: Vec<Frame> = Vec::new();
    let mut names = Names::default();
    let mut renamed = false;
    for text in &sprite.layers {
        let data: LayerData = serde_json::from_str(text).map_err(damaged)?;
        let count = match &data.chunks {
            Some(chunks) => chunks.iter().flat_map(|c| &c.layout).map(Vec::len).sum(),
            None => data.frame_count.unwrap_or(0) as usize,
        };
        if count == 0 {
            return Err(damaged("a layer has no frames"));
        }
        if !frames.is_empty() && count != frames.len() {
            return Err(damaged("the layers do not have the same number of frames"));
        }
        // Before anything is reserved for this many frames.
        (count as u64)
            .checked_mul(layer_count as u64)
            .and_then(|cels| cels.checked_mul(cel_bytes))
            .filter(|&total| total <= MAX_PIXEL_BYTES)
            .ok_or("Piskel sprite is too large: over 512 MB of pixels across its frames and layers")?;
        let chunks = match data.chunks {
            Some(chunks) => chunks,
            None => vec![Chunk {
                layout: (0..count as u32).map(|f| vec![f]).collect(),
                png: data.png.ok_or_else(|| damaged("a layer has no image"))?,
            }],
        };
        // `count` cells, each with a different number below `count`: every frame once.
        let mut seen = vec![false; count];
        for chunk in &chunks {
            let rows = chunk.layout.first().map_or(0, Vec::len);
            if rows == 0 || chunk.layout.iter().any(|column| column.len() != rows) {
                return Err(damaged("a layout has an empty or uneven column"));
            }
            for &f in chunk.layout.iter().flatten() {
                match seen.get_mut(f as usize) {
                    Some(free) if !*free => *free = true,
                    _ => return Err(damaged("a frame number is missing, repeated or out of range")),
                }
            }
        }
        if frames.is_empty() {
            frames = (0..count).map(|_| Frame { layers: Vec::new(), duration_ms: None }).collect();
        }

        let given = data.name.unwrap_or_default();
        let name = layer_name(&given, &mut names);
        renamed |= name != given;
        let opacity = data.opacity.and_then(|o| o.0).filter(|o| (0.0..=1.0).contains(o)).unwrap_or(1.0);
        let opacity = (opacity * 255.0).round() as u8;

        for chunk in chunks {
            let (columns, rows) = (chunk.layout.len() as u32, chunk.layout[0].len() as u32);
            // Both fit: the cells are at most `count`, which passed the limit.
            let sheet = decode_sheet(&chunk.png, columns * width, rows * height)?;
            for (column, numbers) in chunk.layout.iter().enumerate() {
                for (row, &f) in numbers.iter().enumerate() {
                    let (left, top) = (column as u32 * width, row as u32 * height);
                    let mut pixels = Vec::with_capacity((width * height) as usize);
                    for y in top..top + height {
                        for x in left..left + width {
                            let [r, g, b, a] = sheet.get_pixel(x, y).0;
                            pixels.push(RgbaColor::new(r, g, b, a));
                        }
                    }
                    let mut layer = Layer::new(&name, 0, 0, RgbaColor::TRANSPARENT);
                    layer.pixels = pixels;
                    layer.opacity = opacity;
                    frames[f as usize].layers.push(layer);
                }
            }
        }
    }

    let mut notes = Vec::new();
    let fps = frame_rate(sprite.fps, &mut notes);
    note_hidden_frames(&sprite.hidden_frames.unwrap_or_default(), frames.len(), &mut notes);
    if renamed {
        notes.push("layer names (cleaned, shortened or made unique)".into());
    }
    if sprite.description.is_some_and(|d| !d.trim().is_empty()) {
        notes.push("description".into());
    }

    let mut doc = CanvasDocument::new_canvas(width, height, RgbaColor::TRANSPARENT)?;
    doc.frames = frames;
    doc.fps = fps;
    Ok((doc, ImportNotes { skipped: notes }))
}

#[cfg(test)]
mod tests {
    use serde_json::{json, Value};

    use super::*;
    use crate::canvas::RgbaColor;
    use crate::export::encode_rgba_png;
    use crate::preview::base64_encode;

    type Px = [u8; 4];

    fn url(png: &[u8]) -> String {
        format!("data:image/png;base64,{}", base64_encode(png))
    }

    fn png_url(w: u32, h: u32, pixels: &[Px]) -> String {
        url(&encode_rgba_png(w, h, &pixels.concat()).unwrap())
    }

    /// The color that marks frame `f` in these tests.
    fn mark(f: u32) -> Px {
        [f as u8 + 1, 0, 0, 255]
    }

    /// A chunk for a 1x1 sprite, each pixel holding the mark of its frame.
    fn chunk(layout: &[&[u32]]) -> Value {
        let (cols, rows) = (layout.len(), layout[0].len());
        let mut pixels = vec![[0; 4]; cols * rows];
        for (c, column) in layout.iter().enumerate() {
            for (r, &f) in column.iter().enumerate() {
                pixels[r * cols + c] = mark(f);
            }
        }
        json!({"layout": layout, "base64PNG": png_url(cols as u32, rows as u32, &pixels)})
    }

    fn layer(name: &str, chunks: Vec<Value>) -> String {
        json!({"name": name, "opacity": 1, "frameCount": 1, "chunks": chunks}).to_string()
    }

    fn file(w: u32, h: u32, layers: Vec<String>) -> Value {
        json!({"modelVersion": 2, "piskel": {
            "name": "x", "description": "", "fps": 12, "width": w, "height": h,
            "layers": layers, "hiddenFrames": []}})
    }

    /// A 1x1 sprite with one layer and `frames` frames.
    fn small(frames: u32) -> Value {
        let layout: Vec<[u32; 1]> = (0..frames).map(|f| [f]).collect();
        let layout: Vec<&[u32]> = layout.iter().map(|c| &c[..]).collect();
        file(1, 1, vec![layer("Layer 1", vec![chunk(&layout)])])
    }

    fn parse(v: &Value) -> Result<(CanvasDocument, ImportNotes), String> {
        parse_piskel(v.to_string().as_bytes())
    }

    fn error(v: &Value) -> String {
        parse(v).map(|_| ()).expect_err(&v.to_string())
    }

    fn notes(v: &Value) -> Vec<String> {
        parse(v).unwrap().1.skipped
    }

    fn pixels(doc: &CanvasDocument, frame: usize, layer: usize) -> Vec<Px> {
        doc.frames[frame].layers[layer].pixels.iter().map(|c| [c.r, c.g, c.b, c.a]).collect()
    }

    #[test]
    fn keeps_layers_opacity_order_and_exact_pixels() {
        // Two frames side by side, 2x1 each.
        let bottom: [Px; 4] = [[10, 20, 30, 0], [1, 2, 3, 128], [4, 5, 6, 255], [0, 0, 0, 0]];
        let top: [Px; 4] = [[7, 8, 9, 1], [11, 12, 13, 254], [14, 15, 16, 2], [17, 18, 19, 3]];
        let make = |name: &str, opacity: Value, p: &[Px]| {
            let chunk = json!({"layout": [[0], [1]], "base64PNG": png_url(4, 1, p)});
            let mut l = json!({"name": name, "frameCount": 2, "chunks": [chunk]});
            if !opacity.is_null() {
                l["opacity"] = opacity;
            }
            l.to_string()
        };
        let (doc, notes) = parse(&file(2, 1, vec![make("Bottom", json!(0.5), &bottom), make("Top", json!("0.25"), &top)])).unwrap();
        assert!(notes.skipped.is_empty(), "{:?}", notes);
        assert_eq!((doc.width, doc.height, doc.frames.len(), doc.fps), (2, 1, 2, 12));
        crate::project::validate_project(&doc).unwrap();
        let names: Vec<&str> = doc.frames[1].layers.iter().map(|l| l.name.as_str()).collect();
        assert_eq!(names, ["Bottom", "Top"]);
        assert_eq!(doc.frames[0].layers.iter().map(|l| l.opacity).collect::<Vec<_>>(), [128, 64]);
        assert_eq!(pixels(&doc, 0, 0), bottom[..2]);
        assert_eq!(pixels(&doc, 1, 0), bottom[2..]);
        assert_eq!(pixels(&doc, 0, 1), top[..2]);
        assert_eq!(pixels(&doc, 1, 1), top[2..]);

        for (opacity, expected) in [
            (Value::Null, 255),
            (json!("abc"), 255),
            (json!(2), 255),
            (json!(-0.5), 255),
            (json!("NaN"), 255),
            (json!([1]), 255),
            (json!({"a": 1}), 255),
            (json!(0), 0),
            (json!(1), 255),
        ] {
            let (doc, _) = parse(&file(2, 1, vec![make("a", opacity.clone(), &bottom)])).unwrap();
            assert_eq!(doc.frames[0].layers[0].opacity, expected, "{}", opacity);
        }
    }

    #[test]
    fn reads_layouts_with_columns_rows_and_several_chunks() {
        let layouts: [&[&[u32]]; 2] = [&[&[5, 1], &[0, 4]], &[&[3], &[2]]];
        let v = file(1, 1, vec![layer("a", layouts.iter().map(|l| chunk(l)).collect())]);
        let (doc, _) = parse(&v).unwrap();
        assert_eq!(doc.frames.len(), 6);
        for f in 0..6 {
            assert_eq!(pixels(&doc, f, 0), [mark(f as u32)], "frame {}", f);
        }
        // Frames of more than one pixel are cut out of the sheet as blocks.
        let sheet: Vec<Px> = (0..16).map(|i| [i, 0, 0, 255]).collect();
        let c = json!({"layout": [[0, 1], [2, 3]], "base64PNG": png_url(4, 4, &sheet)});
        let (doc, _) = parse(&file(2, 2, vec![layer("a", vec![c])])).unwrap();
        let reds = |f: usize| pixels(&doc, f, 0).iter().map(|p| p[0]).collect::<Vec<_>>();
        assert_eq!(reds(0), [0, 1, 4, 5]);
        assert_eq!(reds(1), [8, 9, 12, 13]);
        assert_eq!(reds(2), [2, 3, 6, 7]);
        assert_eq!(reds(3), [10, 11, 14, 15]);
    }

    #[test]
    fn reads_the_older_layer_with_a_single_png() {
        let l = json!({"name": "a", "opacity": 1, "frameCount": 3,
            "base64PNG": png_url(3, 1, &[mark(0), mark(1), mark(2)])});
        let (doc, _) = parse(&file(1, 1, vec![l.to_string()])).unwrap();
        assert_eq!(doc.frames.len(), 3);
        for f in 0..3 {
            assert_eq!(pixels(&doc, f, 0), [mark(f as u32)]);
        }
    }

    #[test]
    fn frame_rate_is_kept_or_noted() {
        let with = |fps: Value| {
            let mut v = small(1);
            v["piskel"]["fps"] = fps;
            let (doc, notes) = parse(&v).unwrap();
            (doc.fps, notes.skipped)
        };
        for fps in [1, 7, 24] {
            assert_eq!(with(json!(fps)), (fps, vec![]));
        }
        for (fps, expected) in [(json!(0), 1), (json!(60), 24), (json!(7.6), 8), (json!(-3), 1), (json!(1e300), 24), (json!([8]), 12)] {
            let (got, notes) = with(fps.clone());
            assert_eq!(got, expected, "{}", fps);
            assert!(notes.len() == 1 && notes[0].starts_with("frame rate"), "{}: {:?}", fps, notes);
        }
        let mut v = small(1);
        v["piskel"].as_object_mut().unwrap().remove("fps");
        assert_eq!(parse(&v).unwrap().0.fps, 12);
        assert!(notes(&v).is_empty());
        // A number too big for a float is a damaged file, not a crash.
        let huge = small(1).to_string().replace("\"fps\":12", "\"fps\":1e999");
        assert!(parse_piskel(huge.as_bytes()).is_err());
    }

    #[test]
    fn hidden_frames_come_in_visible_with_a_note() {
        let with = |frames: u32, hidden: Value| {
            let mut v = small(frames);
            v["piskel"]["hiddenFrames"] = hidden;
            notes(&v)
        };
        assert_eq!(with(5, json!([3, 1, 3, 9, -1, 1.5, "x", null])), ["hidden frames (imported as visible: 2, 4)"]);
        assert_eq!(
            with(15, json!((0..15).collect::<Vec<u32>>())),
            ["hidden frames (imported as visible: 1, 2, 3, 4, 5, 6, 7, 8, 9, 10 and 5 more)"]
        );
        assert!(with(2, json!([7])).is_empty());
        assert!(with(2, Value::Null).is_empty());
        let mut v = small(1);
        v["piskel"].as_object_mut().unwrap().remove("hiddenFrames");
        assert!(notes(&v).is_empty());
    }

    #[test]
    fn layer_names_are_cleaned_and_made_unique_with_a_note() {
        let names = |given: &[&str]| {
            let layers = given.iter().map(|n| layer(n, vec![chunk(&[&[0]])])).collect();
            let (doc, notes) = parse(&file(1, 1, layers)).unwrap();
            let names: Vec<String> = doc.frames[0].layers.iter().map(|l| l.name.clone()).collect();
            (names, notes.skipped)
        };
        assert_eq!(names(&["a", "b"]).1, Vec::<String>::new());
        let (got, notes) = names(&["a", "a", " a ", "", "  ", "b\u{1b}[31m\n"]);
        assert_eq!(got, ["a", "a 2", "a 3", "Layer", "Layer 2", "b[31m"]);
        assert_eq!(notes.len(), 1, "{:?}", notes);
        assert!(notes[0].starts_with("layer names"), "{:?}", notes);

        let long = "x".repeat(5000);
        let (got, notes) = names(&[&long, &long]);
        assert_eq!(got[0], "x".repeat(256));
        assert!(got[1].chars().count() <= 256 && got[1].ends_with(" 2"), "{}", got[1]);
        assert_eq!(notes.len(), 1);

        let (got, _) = names(&["same"; 1000]);
        assert_eq!((got[0].as_str(), got[999].as_str()), ("same", "same 1000"));
    }

    #[test]
    fn a_description_is_noted() {
        let mut v = small(1);
        v["piskel"]["description"] = json!("my hero");
        assert_eq!(notes(&v), ["description"]);
    }

    #[test]
    fn old_and_unknown_formats_are_refused() {
        for old in [json!([]), json!([1, 2]), json!({"modelVersion": 1, "piskel": {}}), json!({"modelVersion": 0})] {
            assert!(error(&old).contains("save it again"), "{}: {}", old, error(&old));
        }
        let mut none = small(1);
        none.as_object_mut().unwrap().remove("modelVersion");
        assert!(error(&none).contains("modelVersion"), "{}", error(&none));
        let mut newer = small(1);
        newer["modelVersion"] = json!(3);
        assert!(error(&newer).contains("format 3"), "{}", error(&newer));
        for bytes in [&b""[..], b"nope", b"{", b"7", b"\xff\xfe"] {
            assert!(parse_piskel(bytes).unwrap_err().contains("Piskel"));
        }
    }

    #[test]
    fn a_sprite_of_the_wrong_size_is_refused() {
        for (w, h) in [(513, 1), (1, 513), (0, 1), (4_000_000_000, 4_000_000_000)] {
            let v = file(w, h, vec![layer("a", vec![chunk(&[&[0]])])]);
            assert_eq!(error(&v), format!("Sprite is {}x{}; Pivxel sprites can be at most 512x512", w, h));
        }
    }

    #[test]
    fn damaged_layers_are_refused() {
        let one = |l: String| error(&file(1, 1, vec![l]));
        let layout = |layout: Value| {
            let png = png_url(1, 1, &[mark(0)]);
            one(json!({"name": "a", "chunks": [{"layout": layout, "base64PNG": png}]}).to_string())
        };
        assert!(layout(json!([[1]])).contains("frame"));
        assert!(layout(json!([[0], [2]])).contains("frame"));
        assert!(layout(json!([[0], [0]])).contains("frame"));
        assert!(layout(json!([[4_000_000_000u32]])).contains("frame"));
        assert!(layout(json!([[-1]])).contains("damaged"));
        assert!(layout(json!([[1e30]])).contains("damaged"));
        assert!(layout(json!([[]])).contains("no frames"));
        assert!(layout(json!([[0], []])).contains("column"));
        assert!(layout(json!([[0, 1], [2]])).contains("column"));
        assert!(layout(json!([])).contains("no frames"));
        assert!(one(layer("a", vec![])).contains("no frames"));
        assert!(one(json!({"name": "a"}).to_string()).contains("damaged"));
        assert!(one(json!({"name": "a", "base64PNG": png_url(1, 1, &[mark(0)])}).to_string()).contains("no frames"));
        assert!(one("not json".into()).contains("damaged"));
        // Each chunk must have rows and columns of its own, even beside a good one.
        let empty = json!({"layout": [], "base64PNG": png_url(1, 1, &[mark(0)])});
        assert!(one(layer("a", vec![chunk(&[&[0]]), empty])).contains("column"));

        assert!(error(&file(1, 1, vec![])).contains("no layers"));
        let uneven = vec![layer("a", vec![chunk(&[&[0]])]), layer("b", vec![chunk(&[&[0], &[1]])])];
        assert!(error(&file(1, 1, uneven)).contains("same number of frames"));

        let mut v = small(1);
        v["piskel"].as_object_mut().unwrap().remove("layers");
        assert!(error(&v).contains("damaged"));
    }

    #[test]
    fn messages_stay_short_whatever_the_file_says() {
        let long = "ñ".repeat(100_000);
        let mut wide = small(1);
        wide["piskel"]["width"] = json!(long);
        let chunks = file(1, 1, vec![json!({"name": "a", "chunks": long}).to_string()]);
        for v in [wide, chunks] {
            let e = parse(&v).unwrap_err();
            let count = e.chars().count();
            assert!(count <= 250, "{} characters", count);
            assert!(e.starts_with("Piskel file is damaged: invalid type: string \"ñ"), "{}", e);
        }

        for (n, shown) in [
            (json!(0), "0"),
            (json!(7.6), "7.6"),
            (json!(30), "30"),
            (json!(60), "60"),
            (json!(1e308), "1e308"),
            (json!(-1e308), "-1e308"),
            (json!(1e-300), "1e-300"),
        ] {
            let mut v = small(1);
            v["piskel"]["fps"] = n;
            let note = notes(&v).remove(0);
            assert!(note.starts_with(&format!("frame rate {} (", shown)), "{}", note);
        }
        for (n, shown) in [(json!(3), "3"), (json!(2.5), "2.5"), (json!(1e308), "1e308")] {
            let mut v = small(1);
            v["modelVersion"] = n;
            assert_eq!(error(&v), format!("Piskel format {} is not supported, only format 2", shown));
        }
    }

    /// A PNG that only declares its size: decoding its pixels would fail.
    fn header_only_png(w: u32, h: u32) -> Vec<u8> {
        fn crc(data: &[u8]) -> u32 {
            !data.iter().fold(!0u32, |mut c, &b| {
                c ^= b as u32;
                for _ in 0..8 {
                    c = (c >> 1) ^ (0xedb8_8320 & (c & 1).wrapping_neg());
                }
                c
            })
        }
        let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
        let mut add = |kind: &[u8; 4], body: &[u8]| {
            png.extend((body.len() as u32).to_be_bytes());
            let data = [&kind[..], body].concat();
            png.extend(&data);
            png.extend(crc(&data).to_be_bytes());
        };
        add(b"IHDR", &[&w.to_be_bytes()[..], &h.to_be_bytes(), &[8, 6, 0, 0, 0]].concat());
        add(b"IDAT", b"junk");
        png
    }

    #[test]
    fn images_must_match_their_layout() {
        let with = |data: String| {
            let l = json!({"name": "a", "chunks": [{"layout": [[0], [1]], "base64PNG": data}]});
            error(&file(1, 1, vec![l.to_string()]))
        };
        // The size is refused before the pixels are unpacked.
        for (w, h) in [(1, 1), (3, 1), (2, 2), (100_000, 100_000), (u32::MAX >> 1, 1)] {
            let e = with(url(&header_only_png(w, h)));
            assert!(e.contains("does not match its layout"), "{}x{}: {}", w, h, e);
        }
        // With the right size the junk pixels are what fails.
        let e = with(url(&header_only_png(2, 1)));
        assert!(e.contains("damaged") && !e.contains("layout"), "{}", e);

        let good = png_url(2, 1, &[mark(0), mark(1)]);
        assert!(with(good.replace("image/png", "image/gif")).contains("data:image/png"));
        assert!(with(good["data:image/png;base64,".len()..].to_string()).contains("data:image/png"));
        assert!(with("data:image/png;base64,@@@@".into()).contains("damaged"));
        assert!(with("data:image/png;base64,AAAA".into()).contains("damaged"));
    }

    #[test]
    fn limits_are_checked_before_memory_is_reserved() {
        let mut padded = small(1).to_string().into_bytes();
        padded.resize(MAX_FILE_BYTES + 1, b' ');
        assert!(parse_piskel(&padded).unwrap_err().contains("32 MB"));
        let path = std::env::temp_dir().join(format!("pivxel_big_{}.piskel", std::process::id()));
        std::fs::write(&path, &padded).unwrap();
        let loaded = load_piskel(&path);
        std::fs::remove_file(&path).ok();
        assert!(loaded.unwrap_err().contains("32 MB"));
        padded.pop();
        parse_piskel(&padded).unwrap();

        assert!(error(&file(1, 1, vec![String::new(); 1001])).contains("1000 layers"));

        // The PNG is never looked at: the frame count alone is over the limit.
        let old = |size: u32, frames: u32, layers: usize| {
            let l = json!({"name": "a", "frameCount": frames, "base64PNG": "x"}).to_string();
            error(&file(size, size, vec![l; layers]))
        };
        for (size, frames, layers) in [(512, 513, 1), (512, 257, 2), (1, u32::MAX, 1), (1, 600_000, 1), (512, u32::MAX, 1000)] {
            let e = old(size, frames, layers);
            assert!(e.contains("512 MB"), "{} {} {}: {}", size, frames, layers, e);
        }
        // Exactly at the limit passes the check and fails on the bad image.
        assert!(old(512, 512, 1).contains("data:image/png"));
    }

    #[test]
    fn cut_or_changed_files_never_panic() {
        let mut v = file(1, 1, vec![layer("a", vec![chunk(&[&[0, 1]])])]);
        v["piskel"]["hiddenFrames"] = json!([1]);
        let good = v.to_string().into_bytes();
        for len in 0..good.len() {
            assert!(parse_piskel(&good[..len]).is_err(), "cut at {}", len);
        }
        for i in 0..good.len() {
            for byte in [0, b'0', b'9', b'[', b']', b'"', b'A', b'=', 0xff, good[i] ^ 1] {
                let mut bad = good.clone();
                bad[i] = byte;
                let _ = parse_piskel(&bad);
            }
        }
        // The same inside the PNG, where the text around it stays valid.
        let png = encode_rgba_png(2, 1, &[mark(0), mark(1)].concat()).unwrap();
        for i in 0..png.len() {
            for bad in [png[..i].to_vec(), {
                let mut p = png.clone();
                p[i] ^= 0xff;
                p
            }] {
                let c = json!({"layout": [[0], [1]], "base64PNG": url(&bad)});
                let _ = parse(&file(1, 1, vec![layer("a", vec![c])]));
            }
        }
    }

    #[test]
    fn opens_from_any_entry_and_leaves_the_file_alone() {
        let path = std::env::temp_dir().join(format!("pivxel_open_{}.PISKEL", std::process::id()));
        let mut v = small(2);
        v["piskel"]["hiddenFrames"] = json!([0]);
        std::fs::write(&path, v.to_string()).unwrap();
        let opened = crate::project::open_any_with_notes(&path);
        let after = std::fs::read_to_string(&path).unwrap();
        std::fs::remove_file(&path).ok();
        let (doc, notes) = opened.unwrap();
        assert_eq!(after, v.to_string());
        assert_eq!(notes, ["hidden frames (imported as visible: 1)"]);
        assert_eq!(doc.frames[1].layers[0].pixels, [RgbaColor::new(2, 0, 0, 255)]);
        assert!(!doc.palette.colors.is_empty());
        crate::project::validate_project(&doc).unwrap();
        assert!(!crate::project::is_project_path(&path));
    }
}
