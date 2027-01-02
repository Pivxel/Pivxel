//! Measure tool: sizes of one piece of a drawing, and how it compares with another.

use std::path::Path;

use serde_json::{json, Map, Value};

use crate::canvas::measure::{Mask, Piece, Pose};
use crate::canvas::{parse_hex_color, CanvasDocument, RgbaColor, SharedStudioState};

use super::art::{opt_f64, opt_str};
use super::handlers::{opt_bool, req_i32, req_non_negative_u32, tool_err, tool_ok, ToolCallResult};
use super::protocol::INVALID_PARAMS;

type ToolResult = Result<(ToolCallResult, bool), (i64, String)>;

const LIMITS: [&str; 11] = ["pixels", "length", "width_max", "width_min", "width_mean", "tilt", "runs", "run_min", "run_max", "contour", "lines"];

pub(super) fn definitions() -> Vec<Value> {
    let hex_list = |description: &str| json!({ "type": "array", "items": { "type": "string" }, "description": description });
    let piece = json!({
        "frame_index": { "type": "integer", "minimum": 0, "description": "Default: the active frame" },
        "layer": { "type": "string", "description": "Layer name. Default: the visible composite" },
        "x": { "type": "integer" },
        "y": { "type": "integer" },
        "w": { "type": "integer", "minimum": 1 },
        "h": { "type": "integer", "minimum": 1 },
        "colors": hex_list("Colors that belong to the piece. Default: every pixel that is not transparent"),
        "angle": { "type": "number", "description": "Degrees; 0 hangs straight down, the axis points to (-sin, cos) with y down. Needed by from, to and runs_at. Default: read from the shape, which can't tell up from down" },
        "origin": { "type": "array", "items": { "type": "number" }, "minItems": 2, "maxItems": 2, "description": "[x, y] in canvas units, a pixel center is an integer. Default: the middle of the piece. When comparing, give it to both pieces or neither" },
        "from": { "type": "number", "description": "Start of the measured stretch, distance along the axis from origin" },
        "to": { "type": "number", "description": "End of the measured stretch (not included)" },
        "line_colors": hex_list("Colors of the inner lines, compared with the reference's")
    });
    let mut reference = piece.clone();
    reference["path"] = json!({ "type": "string", "description": "Another file (.pvx, .png, .aseprite); default: this document. Its default frame is 0" });
    reference["mirror"] = json!({ "type": "boolean", "default": false, "description": "Compare with the piece mirrored" });
    let mut properties = piece;
    properties["slice"] = json!({ "type": "number", "minimum": 0.01, "description": "Thickness of the window that reads widths. Default: 2 px upright, more when turned" });
    properties["runs_at"] = json!({ "type": "number", "description": "Distance along the axis where the runs across the piece are counted" });
    properties["run_colors"] = hex_list("Colors that make a run (e.g. skin without the dark lines). Default: 'colors'");
    properties["reference"] = json!({ "type": "object", "properties": reference, "description": "Piece to compare with; colors, line_colors, from and to default to this piece's" });
    properties["limits"] = json!({
        "type": "object",
        "description": "name -> [min, max]; names: pixels, length, width_max, width_min, width_mean, tilt, runs, run_min, run_max, contour, lines",
        "additionalProperties": { "type": "array", "items": { "type": "number" }, "minItems": 2, "maxItems": 2 }
    });
    vec![json!({
        "name": "measure",
        "description": "Measure one piece of a drawing (an arm, a hand, a foot) without changing anything. The piece is the pixels of the rect x, y, w, h (default: the whole canvas) that have one of 'colors'. Returns pixels, bounds, origin, angle, tilt, length and widths (max, min, mean, with where), all on the piece's own axis. pixels and bounds are of the whole piece, without from and to. tilt is null when the stretch is too short, and misleading when 'angle' is more than about 45 degrees off. 'runs_at' also returns the runs across the piece there (fingers). 'reference' compares it with another piece, upright (up to 256 px a side): 'contour' is the overlap (0-100), 'shift' how far, in px, the piece sits from the reference at the best fit, [across, along] its own axes, and 'lines' the correlation of the inner lines (-100 to 100, needs line_colors). 'limits' adds ok and problems.",
        "inputSchema": { "type": "object", "properties": properties, "required": [] }
    })]
}

/// A bad argument (protocol error) or something the drawing can't answer (tool error).
enum Fail {
    Param((i64, String)),
    Tool(String),
}

impl From<(i64, String)> for Fail {
    fn from(e: (i64, String)) -> Self {
        Fail::Param(e)
    }
}

impl From<String> for Fail {
    fn from(e: String) -> Self {
        Fail::Tool(e)
    }
}

fn bad(message: impl Into<String>) -> Fail {
    Fail::Param((INVALID_PARAMS, message.into()))
}

/// The arguments that describe a piece.
#[derive(Default)]
struct Fields {
    frame: Option<usize>,
    layer: Option<String>,
    zone: Option<[i32; 4]>,
    colors: Option<Vec<RgbaColor>>,
    line_colors: Option<Vec<RgbaColor>>,
    pose: Pose,
}

fn present<'a>(args: &'a Map<String, Value>, key: &str) -> Option<&'a Value> {
    args.get(key).filter(|v| !v.is_null())
}

fn pair(value: &Value) -> Option<[f64; 2]> {
    match value.as_array()?.as_slice() {
        [a, b] => Some([a.as_f64()?, b.as_f64()?]),
        _ => None,
    }
}

fn colors(args: &Map<String, Value>, key: &str) -> Result<Option<Vec<RgbaColor>>, Fail> {
    let Some(value) = present(args, key) else { return Ok(None) };
    let wrong = || bad(format!("Parameter '{}' must be a list of hex colors", key));
    let list = value.as_array().ok_or_else(wrong)?;
    let parsed: Result<Vec<RgbaColor>, Fail> = list.iter().map(|c| Ok(parse_hex_color(c.as_str().ok_or_else(wrong)?)?)).collect();
    parsed.map(Some)
}

fn fields(args: &Map<String, Value>) -> Result<Fields, Fail> {
    let zone = if ["x", "y", "w", "h"].iter().any(|k| present(args, k).is_some()) {
        let zone = [req_i32(args, "x")?, req_i32(args, "y")?, req_i32(args, "w")?, req_i32(args, "h")?];
        if zone[2] < 1 || zone[3] < 1 {
            return Err(Fail::Tool("w and h must be at least 1".into()));
        }
        Some(zone)
    } else {
        None
    };
    let frame = match present(args, "frame_index") {
        Some(_) => Some(req_non_negative_u32(args, "frame_index")? as usize),
        None => None,
    };
    let origin = match present(args, "origin") {
        Some(v) => Some(pair(v).ok_or_else(|| bad("Parameter 'origin' must be [x, y]"))?),
        None => None,
    };
    Ok(Fields {
        frame,
        layer: opt_str(args, "layer")?.map(str::to_string),
        zone,
        colors: colors(args, "colors")?,
        line_colors: colors(args, "line_colors")?,
        pose: Pose { angle: opt_f64(args, "angle")?, origin, from: opt_f64(args, "from")?, to: opt_f64(args, "to")? },
    })
}

/// The pixels a piece is read from.
struct Source {
    pixels: Vec<RgbaColor>,
    width: u32,
    height: u32,
}

impl Source {
    fn new(doc: &CanvasDocument, frame: usize, layer: Option<&str>) -> Result<Source, String> {
        let pixels = match layer {
            None => doc.composite_frame(frame)?,
            Some(name) => {
                let layers = &doc.frames.get(frame).ok_or_else(|| format!("Frame index {} out of range (0..{})", frame, doc.frames.len()))?.layers;
                layers.iter().find(|l| l.name == name).ok_or_else(|| format!("Layer '{}' not found", name))?.pixels.clone()
            }
        };
        Ok(Source { pixels, width: doc.width, height: doc.height })
    }

    fn mask(&self, zone: Option<[i32; 4]>, colors: Option<&[RgbaColor]>) -> Option<Mask> {
        Mask::new(&self.pixels, self.width, self.height, zone, colors)
    }

    fn piece(&self, f: &Fields) -> Result<Piece, String> {
        let mask = self.mask(f.zone, f.colors.as_deref()).ok_or("The piece is empty: no pixel of the zone matches its colors")?;
        let lines = f.line_colors.as_deref().and_then(|c| self.mask(f.zone, Some(c)));
        Piece::new(mask, lines, f.pose)
    }
}

fn limits(args: &Map<String, Value>) -> Result<Vec<(&'static str, f64, f64)>, Fail> {
    let Some(value) = present(args, "limits") else { return Ok(Vec::new()) };
    let map = value.as_object().ok_or_else(|| bad("Parameter 'limits' must be an object"))?;
    map.iter()
        .map(|(name, range)| {
            let name = *LIMITS.iter().find(|l| **l == name).ok_or_else(|| format!("Unknown limit '{}' (use {})", name, LIMITS.join(", ")))?;
            match pair(range) {
                Some([min, max]) if min <= max => Ok((name, min, max)),
                _ => Err(Fail::Tool(format!("Limit '{}' must be [min, max] with min <= max", name))),
            }
        })
        .collect()
}

fn round(v: f64, places: f64) -> f64 {
    // `+ 0.0` turns -0.0 into 0.0.
    (v * places).round() / places + 0.0
}

fn px(v: f64) -> f64 {
    round(v, 100.0)
}

fn tenth(v: f64) -> f64 {
    round(v, 10.0)
}

/// A point relative to the piece's corner, in canvas coordinates. Rounded
/// before and after adding the corner, so moving a piece never changes decimals.
fn canvas(piece: &Piece, [x, y]: [f64; 2]) -> [f64; 2] {
    [px(px(x) + piece.mask.x as f64), px(px(y) + piece.mask.y as f64)]
}

fn run_measure(args: &Map<String, Value>, state: &SharedStudioState) -> Result<Value, Fail> {
    let mine = fields(args)?;
    let slice = opt_f64(args, "slice")?;
    let runs_at = opt_f64(args, "runs_at")?;
    let run_colors = colors(args, "run_colors")?;
    let limits = limits(args)?;

    let mut mirror = false;
    let mut other = None;
    let mut file = None;
    let mut notes = Vec::new();
    if let Some(value) = present(args, "reference") {
        let r = value.as_object().ok_or_else(|| bad("Parameter 'reference' must be an object"))?;
        mirror = opt_bool(r, "mirror", false)?;
        let mut f = fields(r)?;
        f.colors = f.colors.or_else(|| mine.colors.clone());
        f.line_colors = f.line_colors.or_else(|| mine.line_colors.clone());
        f.pose.from = f.pose.from.or(mine.pose.from);
        f.pose.to = f.pose.to.or(mine.pose.to);
        if f.line_colors.is_some() && mine.line_colors.is_none() {
            return Err(Fail::Tool("reference.line_colors needs line_colors for the piece too".into()));
        }
        // Read the other file before locking the document.
        if let Some(path) = opt_str(r, "path")? {
            let (doc, skipped) = crate::project::open_any_with_notes(Path::new(path)).map_err(|e| format!("reference: {}", e))?;
            notes.extend(skipped.into_iter().map(|n| format!("reference: {}", n)));
            file = Some(doc);
        }
        other = Some(f);
    }

    let along = "need 'angle': one read from the shape can't tell up from down";
    if mine.pose.angle.is_none() && (mine.pose.from.is_some() || mine.pose.to.is_some() || runs_at.is_some()) {
        return Err(Fail::Tool(format!("from, to and runs_at {}", along)));
    }
    if let Some(f) = &other {
        if f.pose.angle.is_none() && (f.pose.from.is_some() || f.pose.to.is_some()) {
            return Err(Fail::Tool(format!("reference: from and to (its own or the piece's) {}", along)));
        }
        if f.pose.origin.is_some() != mine.pose.origin.is_some() {
            return Err(Fail::Tool("Give 'origin' to both the piece and the reference, or to neither".into()));
        }
    }

    for &(name, ..) in &limits {
        let missing = match name {
            "runs" | "run_min" | "run_max" if runs_at.is_none() => "runs_at",
            "contour" if other.is_none() => "reference",
            "lines" if other.is_none() || mine.line_colors.is_none() => "reference and line_colors",
            _ => continue,
        };
        return Err(Fail::Tool(format!("Limit '{}' needs {}: it was not measured", name, missing)));
    }

    let (source, reference) = {
        let g = state.lock().map_err(|_| bad("StudioState lock poisoned"))?;
        let doc = &g.doc;
        let source = Source::new(doc, mine.frame.unwrap_or(doc.active_frame), mine.layer.as_deref())?;
        let reference = match &other {
            Some(f) => {
                let (doc, frame) = file.as_ref().map_or((doc, doc.active_frame), |d| (d, 0));
                Some(Source::new(doc, f.frame.unwrap_or(frame), f.layer.as_deref()).map_err(|e| format!("reference: {}", e))?)
            }
            None => None,
        };
        (source, reference)
    };

    let piece = source.piece(&mine)?;
    let sizes = piece.sizes(slice)?;
    let unclear = "could not read the angle from this shape (about as wide as long), used 0: pass 'angle'";
    if piece.angle_unclear {
        notes.push(unclear.to_string());
    }

    let mask = &piece.mask;
    let (max_xy, min_xy) = (canvas(&piece, sizes.max.xy), canvas(&piece, sizes.min.xy));
    // Rounded to one decimal, in (-180, 180].
    let tilt = sizes.tilt.map(|t| {
        let t = tenth(t.rem_euclid(360.0));
        if t > 180.0 { tenth(t - 360.0) } else { t }
    });
    if tilt.is_none() {
        notes.push("tilt: the stretch is too short to read it".to_string());
    }
    let mut out = json!({
        "pixels": mask.count(),
        "bounds": { "x": mask.x, "y": mask.y, "w": mask.w, "h": mask.h },
        "origin": canvas(&piece, piece.origin()),
        "angle": tenth(piece.angle),
        "tilt": tilt,
        "length": px(sizes.length),
        "width": {
            "max": px(sizes.max.width), "max_at": px(sizes.max.at), "max_xy": max_xy,
            "min": px(sizes.min.width), "min_at": px(sizes.min.at), "min_xy": min_xy,
            "mean": px(sizes.mean)
        }
    });

    let mut run_lengths = Vec::new();
    if let Some(at) = runs_at {
        let runs = match source.mask(mine.zone, run_colors.as_deref().or(mine.colors.as_deref())) {
            Some(m) => piece.runs(&m, at)?,
            None => Vec::new(),
        };
        run_lengths = runs.iter().map(|r| px(r.length)).collect();
        out["runs"] = runs
            .iter()
            .map(|r| json!({ "length": px(r.length), "from_xy": canvas(&piece, r.start), "to_xy": canvas(&piece, r.end) }))
            .collect();
    }

    let (mut contour, mut lines) = (None, None);
    if let (Some(f), Some(source)) = (&other, &reference) {
        let target = source.piece(f).map_err(|e| format!("reference: {}", e))?;
        if target.angle_unclear {
            notes.push(format!("reference: {}", unclear));
        }
        let (mut share, mut shift) = piece.contour(&target, mirror)?;
        let mut turned = None;
        // An angle read from the shape may be upside down.
        if mine.pose.angle.is_none() || f.pose.angle.is_none() {
            let other_way = piece.turned();
            let (s, [across, along]) = other_way.contour(&target, mirror)?;
            if s > share {
                (share, shift) = (s, [0.0 - across, 0.0 - along]);
                turned = Some(other_way);
            }
        }
        contour = Some(tenth(share));
        out["contour"] = json!(contour);
        out["shift"] = json!(shift);
        if mine.line_colors.is_some() {
            lines = turned.as_ref().unwrap_or(&piece).lines(&target, mirror)?.map(tenth);
            out["lines"] = json!(lines);
            if lines.is_none() {
                notes.push("lines: nothing to compare (no line_colors pixels, or no detail inside the reference's rectangle)".to_string());
            }
        }
    }
    if !notes.is_empty() {
        out["notes"] = json!(notes);
    }

    if !limits.is_empty() {
        let mut problems = Vec::new();
        for (name, min, max) in limits {
            let value = match name {
                "pixels" => Some(mask.count() as f64),
                "length" => Some(px(sizes.length)),
                "width_max" => Some(px(sizes.max.width)),
                "width_min" => Some(px(sizes.min.width)),
                "width_mean" => Some(px(sizes.mean)),
                "tilt" => tilt,
                "runs" => Some(run_lengths.len() as f64),
                "run_min" => run_lengths.iter().copied().reduce(f64::min),
                "run_max" => run_lengths.iter().copied().reduce(f64::max),
                "contour" => contour,
                _ => lines,
            };
            let inside = value.is_some_and(|v| match name {
                // Angles wrap: -90 is inside [260, 280], and also inside
                // [80, 100] when the angle was read from the shape.
                "tilt" => {
                    let wrap = if mine.pose.angle.is_some() { 360.0 } else { 180.0 };
                    let past = (v - min).rem_euclid(wrap);
                    past <= max - min + 1e-9 || past >= wrap - 1e-9
                }
                _ => v >= min && v <= max,
            });
            if inside {
                continue;
            }
            let shown = match value {
                None => "none".to_string(),
                Some(v) if name == "pixels" || name == "runs" => (v as usize).to_string(),
                Some(v) => json!(v).to_string(),
            };
            let place = match name {
                "width_max" => format!(" at ({},{})", max_xy[0], max_xy[1]),
                "width_min" => format!(" at ({},{})", min_xy[0], min_xy[1]),
                _ => String::new(),
            };
            problems.push(format!("{} {}{}, expected {} to {}", name, shown, place, min, max));
        }
        out["ok"] = json!(problems.is_empty());
        out["problems"] = json!(problems);
    }
    Ok(out)
}

pub(super) fn measure(args: &Map<String, Value>, state: &SharedStudioState) -> ToolResult {
    match run_measure(args, state) {
        Ok(out) => Ok((tool_ok(out.to_string()), false)),
        Err(Fail::Tool(e)) => Ok((tool_err(e), false)),
        Err(Fail::Param(e)) => Err(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::StudioState;
    use crate::mcp::handle_jsonrpc_value_with_outcome;

    const SKIN: &str = "#c08060";
    const LINE: &str = "#402010";

    /// A lopsided piece: '#' is skin, 'o' an inner line.
    const FOOT: [&str; 14] = [
        "###.....", "###.....", "####....", "#o##....", "#o##....", "#o##....", "####....",
        "##o#....", "####....", "#######.", "##oo###.", "########", "#####o##", "..######",
    ];

    /// Four fingers, split by lines, over a palm.
    const HAND: [&str; 11] = [
        "###o####o###o##", "###o####o###o##", "###o####o###o##", "###o####o###o##", "###o####o###o##",
        "###o####o###o##", "###############", "###############", "###############", "###############", "###############",
    ];

    fn rows(art: &[&str]) -> Vec<Vec<char>> {
        art.iter().map(|r| r.chars().collect()).collect()
    }

    /// Clockwise by 90 degrees.
    fn turned(art: &[Vec<char>]) -> Vec<Vec<char>> {
        (0..art[0].len()).map(|x| art.iter().rev().map(|r| r[x]).collect()).collect()
    }

    fn mirrored(art: &[Vec<char>]) -> Vec<Vec<char>> {
        art.iter().map(|r| r.iter().rev().copied().collect()).collect()
    }

    fn paint(doc: &mut CanvasDocument, art: &[Vec<char>], x: i32, y: i32) {
        for (j, row) in art.iter().enumerate() {
            for (i, ch) in row.iter().enumerate() {
                let color = match ch {
                    '#' => SKIN,
                    'o' => LINE,
                    _ => continue,
                };
                doc.set_pixel(x + i as i32, y + j as i32, parse_hex_color(color).unwrap());
            }
        }
    }

    fn state_with(w: u32, h: u32, pieces: &[(&[Vec<char>], i32, i32)]) -> SharedStudioState {
        let state = StudioState::new_shared();
        {
            let mut g = state.lock().unwrap();
            g.doc = CanvasDocument::new_canvas(w, h, RgbaColor::TRANSPARENT).unwrap();
            for &(art, x, y) in pieces {
                paint(&mut g.doc, art, x, y);
            }
        }
        state
    }

    fn call(state: &SharedStudioState, args: Value) -> (bool, String) {
        let args = args.as_object().unwrap().clone();
        let (res, mutated) = match measure(&args, state) {
            Ok(r) => r,
            Err((_, message)) => return (false, message),
        };
        assert!(!mutated);
        let res = serde_json::to_value(&res).unwrap();
        (res["isError"] != true, res["content"][0]["text"].as_str().unwrap().to_string())
    }

    fn ok(state: &SharedStudioState, args: Value) -> Value {
        let (ok, text) = call(state, args);
        assert!(ok, "{}", text);
        serde_json::from_str(&text).unwrap()
    }

    /// `out` with every canvas coordinate moved back by (dx, dy).
    fn moved_back(mut out: Value, dx: f64, dy: f64) -> Value {
        fn shift(point: &mut Value, dx: f64, dy: f64) {
            let [x, y] = pair(point).unwrap();
            *point = json!([px(x - dx), px(y - dy)]);
        }
        out["bounds"]["x"] = json!(out["bounds"]["x"].as_f64().unwrap() - dx);
        out["bounds"]["y"] = json!(out["bounds"]["y"].as_f64().unwrap() - dy);
        shift(&mut out["origin"], dx, dy);
        shift(&mut out["width"]["max_xy"], dx, dy);
        shift(&mut out["width"]["min_xy"], dx, dy);
        for run in out["runs"].as_array_mut().into_iter().flatten() {
            shift(&mut run["from_xy"], dx, dy);
            shift(&mut run["to_xy"], dx, dy);
        }
        out
    }

    #[test]
    fn moving_a_piece_changes_only_coordinates() {
        let foot = rows(&FOOT);
        for angle in [None, Some(0), Some(45), Some(17)] {
            for origin in [None, Some([3.5, 6.5])] {
                let at = |x: i32, y: i32| {
                    let state = state_with(96, 96, &[(&foot, x, y), (&mirrored(&foot), x + 20, y)]);
                    let mut args = json!({
                        "x": x, "y": y, "w": 8, "h": 14, "line_colors": [LINE],
                        "reference": { "x": x + 20, "y": y, "w": 8, "h": 14, "mirror": true },
                        "limits": { "pixels": [1, 500] }
                    });
                    if let Some(a) = angle {
                        args["angle"] = json!(a);
                        args["runs_at"] = json!(-2);
                        args["reference"]["angle"] = json!(-a);
                    }
                    if let Some([ox, oy]) = origin {
                        args["origin"] = json!([ox + x as f64, oy + y as f64]);
                        args["reference"]["origin"] = json!([ox + x as f64 + 20.0, oy + y as f64]);
                    }
                    moved_back(ok(&state, args), x as f64, y as f64)
                };
                let first = at(0, 0);
                for (x, y) in [(1, 0), (0, 1), (7, 3), (13, 29), (41, 5), (63, 77)] {
                    assert_eq!(at(x, y), first, "angle {:?}, origin {:?}, at {},{}", angle, origin, x, y);
                }
            }
        }
    }

    #[test]
    fn a_piece_matches_itself_turned_and_mirrored() {
        let foot = rows(&FOOT);
        let quarter = turned(&foot);
        let half = turned(&quarter);
        let three = turned(&half);
        let flipped = mirrored(&foot);
        let state = state_with(96, 40, &[(&foot, 2, 2), (&quarter, 14, 2), (&half, 32, 2), (&three, 44, 2), (&flipped, 62, 2)]);
        let piece = json!({ "x": 2, "y": 2, "w": 8, "h": 14, "angle": 0, "line_colors": [LINE] });
        let compare = |reference: Value| {
            let mut args = piece.clone();
            args["reference"] = reference;
            ok(&state, args)
        };
        for (x, w, h, angle) in [(2, 8, 14, 0), (14, 14, 8, 90), (32, 8, 14, 180), (44, 14, 8, 270)] {
            let out = compare(json!({ "x": x, "y": 2, "w": w, "h": h, "angle": angle }));
            assert_eq!((&out["contour"], &out["lines"]), (&json!(100.0), &json!(100.0)), "{}", angle);
            assert_eq!(out["shift"], json!([0.0, 0.0]));
        }
        let reference = json!({ "x": 62, "y": 2, "w": 8, "h": 14, "angle": 0, "mirror": true });
        let out = compare(reference.clone());
        assert_eq!((&out["contour"], &out["lines"]), (&json!(100.0), &json!(100.0)));
        let mut unmirrored = reference;
        unmirrored["mirror"] = json!(false);
        let out = compare(unmirrored);
        assert!(out["contour"].as_f64().unwrap() < 90.0, "{}", out);
        assert!(out["lines"].as_f64().unwrap() < 90.0, "{}", out);

        // No lines to compare: null and a note.
        let out = compare(json!({ "x": 62, "y": 2, "w": 8, "h": 14, "line_colors": ["#000000"] }));
        assert!(out["lines"].is_null() && out["notes"].to_string().contains("lines"), "{}", out);
    }

    #[test]
    fn a_hand_has_four_runs() {
        let hand = rows(&HAND);
        let state = state_with(64, 64, &[(&hand, 4, 10), (&turned(&hand), 30, 10)]);
        let out = ok(&state, json!({ "x": 4, "y": 10, "w": 15, "h": 11, "angle": 0, "runs_at": -3, "run_colors": [SKIN] }));
        let lengths: Vec<f64> = out["runs"].as_array().unwrap().iter().map(|r| r["length"].as_f64().unwrap()).collect();
        assert_eq!(lengths, vec![3.0, 4.0, 3.0, 2.0]);
        assert_eq!(out["runs"][0]["from_xy"], json!([3.5, 12.0]));
        assert_eq!(out["runs"][3]["to_xy"], json!([18.5, 12.0]));

        let out = ok(&state, json!({ "x": 30, "y": 10, "w": 11, "h": 15, "angle": 90, "runs_at": -3, "run_colors": [SKIN] }));
        let lengths: Vec<f64> = out["runs"].as_array().unwrap().iter().map(|r| r["length"].as_f64().unwrap()).collect();
        assert_eq!(lengths, vec![3.0, 4.0, 3.0, 2.0]);
    }

    /// An arm hanging down: same width left and right, a hand at the bottom.
    fn arm() -> Vec<Vec<char>> {
        let mut art = vec![".####."; 12];
        art.extend(["######", "#o####", "#o####", "######"]);
        rows(&art)
    }

    #[test]
    fn an_angle_read_from_the_shape_has_no_up_or_down() {
        let arm = arm();
        let state = state_with(64, 64, &[(&arm, 2, 2), (&turned(&turned(&arm)), 20, 2)]);
        let zone = json!({ "x": 2, "y": 2, "w": 6, "h": 16, "line_colors": [LINE] });
        let compare = |angle: Option<i32>, mut reference: Value| {
            let mut args = zone.clone();
            if let Some(a) = angle {
                args["angle"] = json!(a);
            }
            for (key, value) in [("y", 2), ("w", 6), ("h", 16)] {
                reference[key] = json!(value);
            }
            args["reference"] = reference;
            let out = ok(&state, args);
            (out["contour"].as_f64().unwrap(), out["lines"].as_f64().unwrap())
        };
        for (angle, reference) in [
            (None, json!({ "x": 2 })),
            (None, json!({ "x": 20 })),
            (Some(180), json!({ "x": 2 })),
            (None, json!({ "x": 2, "angle": 180 })),
            (Some(180), json!({ "x": 20, "angle": 0 })),
        ] {
            assert_eq!(compare(angle, reference.clone()), (100.0, 100.0), "{:?} {}", angle, reference);
        }
        // Angles that were given are trusted.
        assert!(compare(Some(180), json!({ "x": 2, "angle": 0 })).0 < 90.0);

        // The same arm a little above and a little below the horizontal.
        let state = state_with(64, 64, &[]);
        for (top, degrees) in [(0, 3.0), (32, -3.0)] {
            let (s, c) = f64::to_radians(degrees).sin_cos();
            for (x, y) in (0..64).flat_map(|x| (0..32).map(move |y| (x, y))) {
                let (dx, dy) = (x as f64 - 32.0, y as f64 - 16.0);
                let (u, w) = (dx * c + dy * s, dy * c - dx * s);
                if (-12.0..=12.0).contains(&u) && w.abs() <= 2.5 || (-20.0..-12.0).contains(&u) && w.abs() <= 4.5 {
                    state.lock().unwrap().doc.set_pixel(x, top + y, RgbaColor::WHITE);
                }
            }
        }
        // As good as with the right angles given by hand.
        let contour = |angles: Option<(f64, f64)>| {
            let mut args = json!({ "x": 0, "y": 0, "w": 64, "h": 32, "reference": { "x": 0, "y": 32, "w": 64, "h": 32 } });
            if let Some((piece, reference)) = angles {
                args["angle"] = json!(piece);
                args["reference"]["angle"] = json!(reference);
            }
            ok(&state, args)["contour"].as_f64().unwrap()
        };
        let (read, right, opposite) = (contour(None), contour(Some((-87.2, -92.8))), contour(Some((-87.2, 87.2))));
        assert!((read - right).abs() < 1.0 && read > opposite + 10.0, "{} {} {}", read, right, opposite);
    }

    #[test]
    fn distances_along_the_axis_need_an_angle() {
        let state = state_with(64, 64, &[(&arm(), 2, 2)]);
        for args in [json!({ "from": 0 }), json!({ "to": 0 }), json!({ "runs_at": 0 })] {
            let (ok, text) = call(&state, args);
            assert!(!ok && text.contains("need 'angle'") && !text.contains("reference"), "{}", text);
        }
        for args in [json!({ "angle": 0, "from": 0, "reference": {} }), json!({ "reference": { "to": 0 } })] {
            let (ok, text) = call(&state, args);
            assert!(!ok && text.starts_with("reference:") && text.contains("need 'angle'"), "{}", text);
        }
        ok(&state, json!({ "angle": 0, "runs_at": 0, "reference": {} }));
    }

    #[test]
    fn a_tilt_limit_ignores_the_direction_of_a_read_angle() {
        let state = state_with(64, 64, &[(&arm(), 2, 2)]);
        for (limit, read, given) in [([179, 181], true, false), ([-1, 1], true, true), ([89, 91], false, false)] {
            assert_eq!(ok(&state, json!({ "limits": { "tilt": limit } }))["ok"], read, "{:?}", limit);
            assert_eq!(ok(&state, json!({ "angle": 0, "limits": { "tilt": limit } }))["ok"], given, "{:?}", limit);
        }
    }

    #[test]
    fn origin_goes_with_both_pieces_or_neither() {
        let state = state_with(64, 64, &[(&arm(), 2, 2)]);
        for args in [json!({ "origin": [4, 3], "reference": {} }), json!({ "reference": { "origin": [4, 3] } })] {
            let (ok, text) = call(&state, args);
            assert!(!ok && text.contains("'origin'"), "{}", text);
        }
        // The shift is told on the piece's own axes, mirrored or not.
        for (mirror, shift) in [(false, [1.0, 0.0]), (true, [-1.0, 0.0])] {
            let out = ok(&state, json!({ "angle": 0, "origin": [4.5, 3], "reference": { "angle": 0, "origin": [5.5, 3], "mirror": mirror } }));
            assert_eq!((&out["contour"], &out["shift"]), (&json!(100.0), &json!(shift)));
        }
        // Turned to match: the piece is still 1px to the same side.
        let out = ok(&state, json!({ "origin": [4.5, 9.5], "reference": { "angle": 180, "origin": [5.5, 9.5] } }));
        assert_eq!((&out["contour"], &out["shift"]), (&json!(100.0), &json!([1.0, 0.0])));
    }

    #[test]
    fn a_stretch_past_the_piece_does_not_thin_it() {
        let block = rows(&["####"; 10]);
        let state = state_with(64, 64, &[(&block, 2, 2), (&block, 20, 2), (&block, 20, 22)]);
        for (from, to) in [(-20, 20), (0, 20), (-20, 0)] {
            let out = ok(&state, json!({ "x": 2, "y": 2, "w": 4, "h": 10, "angle": 0, "from": from, "to": to }));
            for name in ["max", "min", "mean"] {
                assert_eq!(out["width"][name], 4.0, "{} to {}: {}", from, to, out);
            }
        }
        // A gap inside the piece does count.
        let out = ok(&state, json!({ "x": 20, "y": 2, "w": 4, "h": 30, "angle": 0, "from": -40, "to": 40 }));
        assert_eq!((&out["width"]["min"], &out["width"]["mean"]), (&json!(0.0), &json!(2.67)));
    }

    #[test]
    fn a_tilt_that_cannot_be_read_is_null() {
        // One pixel to the side every two rows: 26.6 degrees.
        let slanted: Vec<String> = (0..20).map(|y| format!("{}####", ".".repeat(10 - y / 2))).collect();
        let slanted: Vec<&str> = slanted.iter().map(String::as_str).collect();
        let state = state_with(64, 64, &[(&rows(&slanted), 2, 2)]);
        let limits = json!({ "tilt": [-5, 5] });
        let whole = ok(&state, json!({ "angle": 0 }));
        assert!((whole["tilt"].as_f64().unwrap() - 26.6).abs() < 1.0, "{}", whole);
        // A thick slice reads widths, not the tilt.
        assert_eq!(ok(&state, json!({ "angle": 0, "slice": 100 }))["tilt"], whole["tilt"]);
        for stretch in [(-1.0, 1.0), (-1.9, 2.0), (8.0, 50.0)] {
            let out = ok(&state, json!({ "angle": 0, "from": stretch.0, "to": stretch.1, "limits": limits }));
            assert!(out["tilt"].is_null() && out["notes"].to_string().contains("tilt"), "{}", out);
            assert_eq!((&out["ok"], &out["problems"]), (&json!(false), &json!(["tilt none, expected -5 to 5"])));
        }
        assert!(ok(&state, json!({ "angle": 0, "from": -2, "to": 2 }))["tilt"].is_number());
    }

    #[test]
    fn a_stretch_between_samples_cannot_be_compared() {
        let state = state_with(64, 64, &[(&arm(), 2, 2)]);
        let pose = |from: f64, to: f64| json!({ "angle": 0, "origin": [4.5, 9], "from": from, "to": to });
        let compare = |mut args: Value, reference: Value| {
            args["reference"] = reference;
            call(&state, args)
        };
        let (ok, text) = compare(pose(0.0, 0.1), pose(0.0, 2.0));
        assert!(!ok && text.contains("too thin") && !text.contains("reference"), "{}", text);
        let (ok, text) = compare(pose(0.0, 2.0), pose(0.0, 0.1));
        assert!(!ok && text.starts_with("reference:") && text.contains("too thin"), "{}", text);
        assert!(compare(pose(0.0, 0.2), pose(0.0, 0.2)).0);
    }

    #[test]
    fn limits_say_what_is_out() {
        let hand = rows(&HAND);
        let state = state_with(64, 64, &[(&hand, 4, 10)]);
        let args = json!({ "angle": 0, "runs_at": -3, "run_colors": [SKIN], "line_colors": [LINE], "reference": { "angle": 0 } });
        let plain = ok(&state, args.clone());
        assert!(plain.get("ok").is_none() && plain.get("problems").is_none());

        let limited = |limits: Value| {
            let mut args = args.clone();
            args["limits"] = limits;
            ok(&state, args)
        };
        let all = limited(json!({
            "pixels": [165, 165], "length": [11, 11], "width_max": [15, 15], "width_min": [15, 15], "width_mean": [15, 15],
            "tilt": [-1, 1], "runs": [4, 4], "run_min": [2, 2], "run_max": [4, 4], "contour": [100, 100], "lines": [100, 100]
        }));
        assert_eq!((&all["ok"], &all["problems"]), (&json!(true), &json!([])), "{}", all);

        for name in LIMITS {
            let out = limited(json!({ name: [500, 600] }));
            // Angles wrap, so 500 to 600 is 140 to 240.
            assert_eq!(out["ok"], false, "{}", name);
            let problem = out["problems"][0].as_str().unwrap();
            assert!(problem.starts_with(name) && problem.ends_with("expected 500 to 600"), "{}", problem);
        }
        assert_eq!(limited(json!({ "runs": [5, 6] }))["problems"][0], "runs 4, expected 5 to 6");
        let widest = limited(json!({ "width_max": [13, 14] }));
        let xy = pair(&widest["width"]["max_xy"]).unwrap();
        assert_eq!(widest["problems"][0], format!("width_max 15.0 at ({},{}), expected 13 to 14", xy[0], xy[1]));
        assert_eq!(limited(json!({ "tilt": [359, 361] }))["ok"], true);
        assert_eq!(limited(json!({ "tilt": [-361, -359] }))["ok"], true);
    }

    #[test]
    fn bad_requests_are_clear_errors() {
        let state = state_with(300, 40, &[(&rows(&HAND), 4, 10)]);
        let dir = std::env::temp_dir().join(format!("pivxel_measure_err_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let broken = dir.join("broken.pvx");
        std::fs::write(&broken, b"not a project").unwrap();
        let fails = |args: Value, needle: &str| {
            let (ok, text) = call(&state, args.clone());
            assert!(!ok && text.contains(needle), "{}: {}", args, text);
        };
        fails(json!({ "x": 100, "y": 0, "w": 5, "h": 5 }), "empty");
        fails(json!({ "colors": ["#123456"] }), "empty");
        fails(json!({ "x": 0, "y": 0, "w": 0, "h": 5 }), "at least 1");
        fails(json!({ "x": 0 }), "'y'");
        fails(json!({ "angle": 0, "from": 100, "to": 101 }), "empty stretch");
        fails(json!({ "angle": 0, "from": 100 }), "empty stretch");
        fails(json!({ "angle": 0, "from": 3, "to": 3 }), "less than");
        fails(json!({ "frame_index": 4 }), "out of range");
        fails(json!({ "frame_index": 4, "layer": "Layer 1" }), "out of range");
        fails(json!({ "layer": "nope" }), "not found");
        fails(json!({ "origin": [1e300, 0] }), "numbers up to");
        fails(json!({ "origin": [1] }), "origin");
        fails(json!({ "angle": 1e9 }), "numbers up to");
        fails(json!({ "angle": 0, "from": -1e9 }), "numbers up to");
        fails(json!({ "angle": 0, "runs_at": 1e9 }), "runs_at");
        fails(json!({ "slice": 0 }), "slice");
        fails(json!({ "slice": -1 }), "slice");
        fails(json!({ "slice": 1e-12 }), "slice");
        fails(json!({ "angle": 0, "from": 3, "to": 3.001 }), "at least 0.01");
        fails(json!({ "slice": 1e9 }), "slice");
        fails(json!({ "limits": { "girth": [1, 2] } }), "Unknown limit");
        fails(json!({ "limits": { "length": [1] } }), "[min, max]");
        fails(json!({ "limits": { "length": [2, 1] } }), "[min, max]");
        fails(json!({ "limits": { "contour": [1, 2] } }), "needs reference");
        fails(json!({ "limits": { "lines": [1, 2] }, "reference": {} }), "line_colors");
        fails(json!({ "limits": { "runs": [1, 2] } }), "needs runs_at");
        fails(json!({ "reference": { "line_colors": [LINE] } }), "line_colors");
        fails(json!({ "reference": { "path": broken.to_str().unwrap() } }), "reference:");
        fails(json!({ "reference": { "path": dir.join("missing.pvx").to_str().unwrap() } }), "reference:");
        fails(json!({ "reference": { "x": 100, "y": 0, "w": 5, "h": 5 } }), "empty");
        let _ = std::fs::remove_dir_all(&dir);

        // Extreme but legal values answer instead of hanging.
        ok(&state, json!({ "angle": 0, "from": -100000, "to": 100000, "slice": 0.01 }));

        state.lock().unwrap().doc.fill_rect(0, 30, 257, 2, RgbaColor::WHITE);
        fails(json!({ "y": 30, "x": 0, "w": 300, "h": 2, "reference": {} }), "too big");
        ok(&state, json!({ "y": 30, "x": 0, "w": 300, "h": 2 }));
    }

    #[test]
    fn measuring_through_mcp_changes_nothing() {
        let state = state_with(32, 32, &[(&rows(&FOOT), 4, 4)]);
        let dir = std::env::temp_dir().join(format!("pivxel_measure_ref_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("reference.pvx");
        let (before, revision, undo) = {
            let g = state.lock().unwrap();
            crate::project::save_project(&g.doc, &path).unwrap();
            (g.doc.composite_frame(0).unwrap(), g.revision, g.history.undo_len())
        };
        let request = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": "measure", "arguments": {
            "line_colors": [LINE], "reference": { "path": path.to_str().unwrap() }
        } } });
        let outcome = handle_jsonrpc_value_with_outcome(request, &state, None);
        let _ = std::fs::remove_dir_all(&dir);
        assert!(!outcome.mutated);
        let response = outcome.response.unwrap();
        assert_eq!(response["result"]["isError"], false, "{}", response);
        let out: Value = serde_json::from_str(response["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!((&out["contour"], &out["lines"]), (&json!(100.0), &json!(100.0)), "{}", out);

        let g = state.lock().unwrap();
        assert_eq!(g.doc.composite_frame(0).unwrap(), before);
        assert_eq!((g.revision, g.history.undo_len()), (revision, undo));
        assert!(g.selection.is_none() && g.last_mcp_tool.is_none());
    }
}
