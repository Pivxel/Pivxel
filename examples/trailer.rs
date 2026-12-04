//! Renders the Pivxel trailer (silent MP4) from project snapshots saved after each
//! MCP call. Uses the real editor UI, rendered headlessly, and pipes frames to ffmpeg.
//! Usage: cargo run --release --example trailer -- <steps_dir> <out.mp4>
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use pivxel::app::PivxelApp;
use pivxel::canvas::icon::generate_icon_rgba;
use pivxel::canvas::{CanvasDocument, RgbaColor, SharedStudioState, StudioState};
use pivxel::preview::{render_preview, PreviewOptions, ReferenceMode};
use pivxel::ui::font::{draw_text_into, measure_text};
use pivxel::ui::McpStatus;

const W: i32 = 1920;
const H: i32 = 1080;
const FPS: u32 = 30;

const BG: [u8; 3] = [0x1B, 0x1A, 0x24];
const NAVY: [u8; 3] = [0x2B, 0x2D, 0x42];
const YELLOW: [u8; 3] = [0xFF, 0xD9, 0x3D];
const CREAM: [u8; 3] = [0xF4, 0xF1, 0xEA];
const DIM: [u8; 3] = [0x96, 0x92, 0xA6];

struct Img {
    px: Vec<u8>,
}

impl Img {
    fn new(c: [u8; 3]) -> Self {
        let mut px = vec![255u8; (W * H * 4) as usize];
        for p in px.chunks_exact_mut(4) {
            p[..3].copy_from_slice(&c);
        }
        Self { px }
    }
    fn put(&mut self, x: i32, y: i32, c: [u8; 3], a: f32) {
        if x < 0 || y < 0 || x >= W || y >= H || a <= 0.0 {
            return;
        }
        let i = ((y * W + x) * 4) as usize;
        for k in 0..3 {
            let d = self.px[i + k] as f32;
            self.px[i + k] = (d + (c[k] as f32 - d) * a.min(1.0)).round() as u8;
        }
    }
    fn rect(&mut self, x: i32, y: i32, w: i32, h: i32, c: [u8; 3], a: f32) {
        for yy in y.max(0)..(y + h).min(H) {
            for xx in x.max(0)..(x + w).min(W) {
                self.put(xx, yy, c, a);
            }
        }
    }
    fn frame(&mut self, x: i32, y: i32, w: i32, h: i32, t: i32, c: [u8; 3]) {
        self.rect(x, y, w, t, c, 1.0);
        self.rect(x, y + h - t, w, t, c, 1.0);
        self.rect(x, y, t, h, c, 1.0);
        self.rect(x + w - t, y, t, h, c, 1.0);
    }
    fn text(&mut self, x: i32, y: i32, s: &str, scale: i32, c: [u8; 3], a: f32) {
        let mut pts = Vec::new();
        draw_text_into(0, 0, s, RgbaColor::WHITE, |gx, gy, _| pts.push((gx, gy)));
        for (gx, gy) in pts {
            self.rect(x + gx * scale, y + gy * scale, scale, scale, c, a);
        }
    }
    fn text_c(&mut self, cy: i32, s: &str, scale: i32, c: [u8; 3], a: f32) {
        let x = (W - measure_text(s) * scale) / 2;
        self.text(x, cy, s, scale, c, a);
    }
    /// Nearest-neighbour blit of RGBA pixels at an integer scale.
    fn sprite(&mut self, x: i32, y: i32, w: u32, h: u32, rgba: &[RgbaColor], s: i32) {
        for py in 0..h as i32 {
            for px in 0..w as i32 {
                let c = rgba[(py as u32 * w + px as u32) as usize];
                if c.a > 0 {
                    self.rect(x + px * s, y + py * s, s, s, [c.r, c.g, c.b], c.a as f32 / 255.0);
                }
            }
        }
    }
    fn blit_rgba(&mut self, x: i32, y: i32, w: u32, h: u32, rgba: &[u8], s: i32) {
        for py in 0..h as i32 {
            for px in 0..w as i32 {
                let i = ((py as u32 * w + px as u32) * 4) as usize;
                let c = [rgba[i], rgba[i + 1], rgba[i + 2]];
                self.rect(x + px * s, y + py * s, s, s, c, rgba[i + 3] as f32 / 255.0);
            }
        }
    }
}

fn ease_out(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}

fn back_out(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0) - 1.0;
    1.0 + 2.7 * t * t * t + 1.7 * t * t
}

fn icon16() -> Vec<RgbaColor> {
    let (w, _, rgba) = generate_icon_rgba();
    let step = (w / 16) as usize;
    let mut out = Vec::with_capacity(256);
    for y in 0..16 {
        for x in 0..16 {
            let i = ((y * step) * w as usize + x * step) * 4;
            out.push(RgbaColor::new(rgba[i], rgba[i + 1], rgba[i + 2], rgba[i + 3]));
        }
    }
    out
}

fn load(p: &Path) -> CanvasDocument {
    pivxel::project::open_any(p).unwrap_or_else(|e| panic!("{}: {}", p.display(), e))
}

struct Out {
    ff: std::process::Child,
    frames: u32,
}

impl Out {
    fn push(&mut self, img: &Img) {
        self.ff.stdin.as_mut().unwrap().write_all(&img.px).unwrap();
        self.frames += 1;
    }
    fn hold(&mut self, img: &Img, n: u32) {
        for _ in 0..n {
            self.push(img);
        }
    }
}

struct Editor {
    app: PivxelApp,
    state: SharedStudioState,
}

impl Editor {
    fn new() -> Self {
        let state = StudioState::new_shared();
        let app = PivxelApp::new(state.clone(), McpStatus::Listening(3847), None);
        Self { app, state }
    }
    fn set_doc(&mut self, doc: CanvasDocument, tool: Option<&str>) {
        let mut g = self.state.lock().unwrap();
        g.doc = doc;
        g.last_mcp_tool = tool.map(str::to_string);
        g.revision += 1;
    }
    fn frame(&mut self) -> Img {
        self.app.render_ui_frame(W as u32, H as u32);
        let fb = self.app.framebuffer();
        let s = (W as u32 / fb.width).max(1) as i32;
        let mut img = Img::new(BG);
        img.blit_rgba(0, 0, fb.width, fb.height, &fb.pixels, s);
        img
    }
}

/// Caption card over the editor's canvas area: tool call + note.
fn caption(img: &mut Img, call: &str, note: &str, a: f32) {
    // Left edge of the canvas, so the top-centre (where the flower floats) stays visible.
    let s = 4;
    let w = (measure_text(call) * s).max(measure_text(note) * 3) + 56;
    let x = 552;
    let y = 124;
    img.rect(x, y, w, 92, NAVY, 0.94 * a);
    img.rect(x, y, 8, 92, YELLOW, a);
    img.text(x + 28, y + 16, call, s, YELLOW, a);
    img.text(x + 28, y + 58, note, 3, CREAM, a);
}

fn logo(img: &mut Img, icon: &[RgbaColor], cx: i32, top: i32, scale: i32, t: f32, word_scale: i32, word_t: f32) {
    // Icon pixels pop in along a diagonal sweep.
    let x0 = cx - 8 * scale;
    for y in 0..16 {
        for x in 0..16 {
            let c = icon[y * 16 + x];
            if c.a == 0 {
                continue;
            }
            let start = (x + y) as f32 / 30.0 * 0.7;
            let k = back_out((t - start) / 0.3);
            if k <= 0.0 {
                continue;
            }
            let sz = (scale as f32 * k).round() as i32;
            let (px, py) = (x0 + x as i32 * scale, top + y as i32 * scale);
            let off = (scale - sz) / 2;
            img.rect(px + off, py + off, sz, sz, [c.r, c.g, c.b], 1.0);
        }
    }
    // Wordmark letters drop in one by one.
    let word = "Pivxel";
    let ww = measure_text(word) * word_scale;
    let wy = top + 16 * scale + word_scale * 6;
    for (i, ch) in word.chars().enumerate() {
        let lt = (word_t - i as f32 * 0.12) / 0.35;
        if lt <= 0.0 {
            continue;
        }
        let dy = ((1.0 - back_out(lt)) * -word_scale as f32 * 8.0) as i32;
        let x = cx - ww / 2 + i as i32 * 6 * word_scale;
        img.text(x, wy + dy, &ch.to_string(), word_scale, CREAM, lt.min(1.0));
    }
}

// ---------------------------------------------------------------------------
// Music: a small chiptune synth. One beat = 13 video frames (138.46 BPM), so
// every cut in the trailer lands on a beat.
// ---------------------------------------------------------------------------

const SR: u32 = 44100;
const BEAT_FRAMES: u32 = 13;
const BEAT: f64 = BEAT_FRAMES as f64 / FPS as f64;

#[derive(Clone, Copy)]
enum Voice {
    Pulse(f64),
    Tri,
    Kick,
    Snare,
    Hat,
    Crash,
}

struct Note {
    t: f64,
    dur: f64,
    midi: f64,
    vol: f64,
    v: Voice,
}

fn hz(m: f64) -> f64 {
    440.0 * 2f64.powf((m - 69.0) / 12.0)
}

struct Song {
    notes: Vec<Note>,
}

impl Song {
    fn n(&mut self, beat: f64, beats: f64, midi: f64, vol: f64, v: Voice) {
        self.notes.push(Note { t: beat * BEAT, dur: beats * BEAT, midi, vol, v });
    }
}

/// Bar chords (A minor: Am F C G): bass root, arpeggio tones.
const CHORDS: [(f64, [f64; 4]); 4] = [
    (45.0, [69.0, 72.0, 76.0, 81.0]),
    (41.0, [65.0, 69.0, 72.0, 77.0]),
    (48.0, [64.0, 67.0, 72.0, 76.0]),
    (43.0, [67.0, 71.0, 74.0, 79.0]),
];

/// Lead hook, eighth notes per bar (0 = rest, -1 = hold).
const LEAD: [[f64; 8]; 4] = [
    [76.0, -1.0, 76.0, 79.0, 81.0, -1.0, 79.0, 76.0],
    [72.0, -1.0, 72.0, 76.0, 77.0, -1.0, 76.0, 72.0],
    [79.0, -1.0, 79.0, 76.0, 84.0, -1.0, 83.0, 79.0],
    [74.0, -1.0, 79.0, -1.0, 83.0, 81.0, 79.0, -1.0],
];

/// Beat where each trailer section starts (must match main()).
const B_WORDS: f64 = 10.0;
const B_EDIT: f64 = 14.0;
const B_LOOK: f64 = 28.0;
const B_FIX: f64 = 36.0;
const B_GALLERY: f64 = 54.0;
const B_END: f64 = 62.0;
const B_TOTAL: f64 = 71.0;

fn compose() -> Song {
    let mut s = Song { notes: Vec::new() };
    let chord_at = |beat: f64| CHORDS[(((beat - B_EDIT).max(0.0) / 4.0) as usize) % 4];

    // Intro under the logo: arpeggio fading in, bass from beat 4.
    for i in 0..40 {
        let beat = i as f64 * 0.25;
        let ch = CHORDS[[0, 0, 1, 3][(beat / 2.5) as usize % 4]];
        let vol = 0.05 + 0.07 * (beat / 10.0);
        s.n(beat, 0.22, ch.1[i % 4], vol, Voice::Pulse(0.125));
        if beat >= 4.0 && i % 2 == 0 {
            s.n(beat, 0.45, ch.0 + if i % 4 == 0 { 0.0 } else { 12.0 }, 0.20, Voice::Tri);
        }
    }
    s.n(9.0, 1.0, 0.0, 0.10, Voice::Snare);
    s.n(9.5, 0.5, 0.0, 0.14, Voice::Snare);

    // DRAW / LOOK / FIX / REPEAT: a power-chord stab per card.
    for (i, root) in [57.0, 60.0, 62.0, 64.0].iter().enumerate() {
        let b = B_WORDS + i as f64;
        for m in [*root, root + 7.0, root + 12.0] {
            s.n(b, 0.7, m, 0.10, Voice::Pulse(0.5));
        }
        s.n(b, 0.8, root - 24.0, 0.28, Voice::Tri);
        s.n(b, 0.5, 0.0, 0.85, Voice::Kick);
        s.n(b, 0.5, 0.0, if i == 0 { 0.0 } else { 0.22 }, Voice::Snare);
    }
    s.n(B_WORDS, 2.0, 0.0, 0.22, Voice::Crash);
    s.n(B_EDIT - 0.5, 0.5, 0.0, 0.20, Voice::Snare);

    // Main groove from the editor to the end card.
    let mut b = B_EDIT;
    while b < B_END {
        let in_look = (B_LOOK..B_FIX).contains(&b);
        let ch = chord_at(b);
        let bar_beat = (b - B_EDIT) % 4.0;
        for k in 0..4 {
            let t = b + k as f64 * 0.25;
            s.n(t, 0.2, ch.1[(k + (bar_beat as usize) * 2) % 4], 0.06, Voice::Pulse(0.25));
        }
        if !in_look {
            s.n(b, 0.45, ch.0, 0.24, Voice::Tri);
            s.n(b + 0.5, 0.45, ch.0 + 12.0, 0.20, Voice::Tri);
            if bar_beat == 0.0 || bar_beat == 2.0 {
                s.n(b, 0.5, 0.0, 0.85, Voice::Kick);
            } else {
                s.n(b, 0.5, 0.0, 0.24, Voice::Snare);
            }
            if bar_beat == 3.0 && ((b - B_EDIT) as i64 / 4) % 4 == 3 {
                s.n(b + 0.5, 0.25, 0.0, 0.18, Voice::Snare);
                s.n(b + 0.75, 0.25, 0.0, 0.22, Voice::Snare);
            }
        } else {
            // Breakdown while Claude "looks": long bass notes, no drums.
            if bar_beat == 0.0 {
                s.n(b, 3.8, ch.0, 0.18, Voice::Tri);
            }
        }
        s.n(b, 0.1, 0.0, 0.07, Voice::Hat);
        s.n(b + 0.5, 0.1, 0.0, 0.10, Voice::Hat);
        // Lead hook (not in the breakdown, rests on the first editor bar).
        if !in_look && b >= B_EDIT + 4.0 {
            let bar = ((b - B_EDIT) / 4.0) as usize % 4;
            for e in 0..2 {
                let idx = bar_beat as usize * 2 + e;
                let m = LEAD[bar][idx];
                if m > 0.0 {
                    let mut len = 1;
                    while idx + len < 8 && LEAD[bar][idx + len] < 0.0 {
                        len += 1;
                    }
                    s.n(b + e as f64 * 0.5, len as f64 * 0.5 - 0.05, m, 0.13, Voice::Pulse(0.5));
                }
            }
        }
        b += 1.0;
    }
    s.n(B_FIX, 2.0, 0.0, 0.2, Voice::Crash);
    s.n(B_FIX - 0.5, 0.25, 0.0, 0.18, Voice::Snare);
    s.n(B_FIX - 0.25, 0.25, 0.0, 0.22, Voice::Snare);
    s.n(B_GALLERY, 2.0, 0.0, 0.2, Voice::Crash);

    // End card: final A minor chord rings out.
    s.n(B_END, 3.0, 0.0, 0.25, Voice::Crash);
    s.n(B_END, 0.6, 0.0, 0.9, Voice::Kick);
    s.n(B_END, 6.0, 33.0, 0.30, Voice::Tri);
    for m in [57.0, 64.0, 69.0, 72.0, 76.0] {
        s.n(B_END, 6.0, m, 0.07, Voice::Pulse(0.5));
    }
    for i in 0..24 {
        let t = B_END + i as f64 * 0.25;
        s.n(t, 0.2, CHORDS[0].1[i % 4] + 12.0, 0.05 * (1.0 - i as f64 / 24.0), Voice::Pulse(0.125));
    }
    s
}

fn render_song(song: &Song) -> Vec<f32> {
    let len = (B_TOTAL * BEAT * SR as f64) as usize + SR as usize;
    let mut lead = vec![0f32; len];
    let mut dry = vec![0f32; len];
    let mut rng: u32 = 0x1234_5678;
    for n in &song.notes {
        let start = (n.t * SR as f64) as usize;
        let tail = match n.v {
            Voice::Pulse(_) | Voice::Tri => 0.06,
            _ => 0.0,
        };
        let count = ((n.dur + tail) * SR as f64) as usize;
        let f = hz(n.midi);
        let mut phase = 0.0f64;
        let mut last_noise = 0.0f32;
        for i in 0..count {
            let idx = start + i;
            if idx >= len {
                break;
            }
            let t = i as f64 / SR as f64;
            let release = if t > n.dur { (1.0 - (t - n.dur) / tail.max(1e-6)).max(0.0) } else { 1.0 };
            let attack = (t / 0.004).min(1.0);
            let sample = match n.v {
                Voice::Pulse(duty) => {
                    let vib = if t > 0.15 { 1.0 + 0.004 * (t * 6.0 * std::f64::consts::TAU).sin() } else { 1.0 };
                    phase = (phase + f * vib / SR as f64).fract();
                    let env = 0.65 + 0.35 * (-t * 8.0).exp();
                    (if phase < duty { 1.0 } else { -1.0 }) * env * attack * release
                }
                Voice::Tri => {
                    phase = (phase + f / SR as f64).fract();
                    let tri = 4.0 * (phase - 0.5).abs() - 1.0;
                    // 4-bit-ish stepping like old sound chips.
                    (tri * 8.0).round() / 8.0 * attack * release
                }
                Voice::Kick => {
                    let fr = 45.0 + 110.0 * (-t * 30.0).exp();
                    phase = (phase + fr / SR as f64).fract();
                    (phase * std::f64::consts::TAU).sin() * (-t * 14.0).exp()
                }
                Voice::Snare | Voice::Hat | Voice::Crash => {
                    rng ^= rng << 13;
                    rng ^= rng >> 17;
                    rng ^= rng << 5;
                    let w = (rng as f32 / u32::MAX as f32) * 2.0 - 1.0;
                    let (decay, hp) = match n.v {
                        Voice::Snare => (22.0, false),
                        Voice::Hat => (60.0, true),
                        _ => (2.2, true),
                    };
                    let v = if hp { w - last_noise } else { w };
                    last_noise = w;
                    v as f64 * (-t * decay).exp()
                }
            };
            let target = if matches!(n.v, Voice::Pulse(0.5)) { &mut lead } else { &mut dry };
            target[idx] += (sample * n.vol) as f32;
        }
    }
    // Echo on the lead, then mix and soft-clip.
    let d = (BEAT * 0.75 * SR as f64) as usize;
    for i in d..len {
        lead[i] += lead[i - d] * 0.28;
    }
    dry.iter().zip(&lead).map(|(a, b)| ((a + b) * 1.1).tanh() * 0.9).collect()
}

fn write_wav(path: &Path, samples: &[f32]) {
    let mut b = Vec::with_capacity(44 + samples.len() * 2);
    let data_len = (samples.len() * 2) as u32;
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&(36 + data_len).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&SR.to_le_bytes());
    b.extend_from_slice(&(SR * 2).to_le_bytes());
    b.extend_from_slice(&2u16.to_le_bytes());
    b.extend_from_slice(&16u16.to_le_bytes());
    b.extend_from_slice(b"data");
    b.extend_from_slice(&data_len.to_le_bytes());
    for s in samples {
        b.extend_from_slice(&((s.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes());
    }
    std::fs::write(path, b).unwrap();
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let steps = PathBuf::from(a.get(1).expect("steps dir"));
    let out = a.get(2).cloned().unwrap_or_else(|| "pivxel-trailer.mp4".into());
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));

    let wav = PathBuf::from(format!("{}.music.wav", out));
    write_wav(&wav, &render_song(&compose()));

    let ff = Command::new("ffmpeg")
        .args(["-hide_banner", "-loglevel", "error", "-y", "-f", "rawvideo", "-pix_fmt", "rgba"])
        .args(["-s", &format!("{}x{}", W, H), "-r", &FPS.to_string(), "-i", "-"])
        .arg("-i")
        .arg(&wav)
        .args(["-c:v", "libx264", "-preset", "slow", "-crf", "16", "-pix_fmt", "yuv420p"])
        .args(["-c:a", "aac", "-b:a", "192k", "-shortest"])
        .args(["-tune", "animation", "-movflags", "+faststart", &out])
        .stdin(Stdio::piped())
        .spawn()
        .expect("ffmpeg not found");
    let mut o = Out { ff, frames: 0 };
    let icon = icon16();
    let still = |name: &str| steps.join(format!("{}.pivxel", name));

    // 1. Logo intro.
    for f in 0..130 {
        let mut img = Img::new(BG);
        let t = f as f32 / 50.0;
        logo(&mut img, &icon, W / 2, 170, 22, t, 16, (f as f32 - 38.0) / 40.0);
        let tag = "pixel-art studio with a built-in MCP server";
        let n = ((f as f32 - 80.0) * 1.4).clamp(0.0, tag.len() as f32) as usize;
        img.text_c(870, &tag[..n], 4, DIM, 1.0);
        o.push(&img);
    }

    // 2. Draw / look / fix / repeat.
    for (i, word) in ["DRAW", "LOOK", "FIX", "REPEAT"].iter().enumerate() {
        let (bg, fg) = if i % 2 == 0 { (YELLOW, NAVY) } else { (NAVY, YELLOW) };
        for f in 0..13 {
            let mut img = Img::new(bg);
            let s = 30 + ((1.0 - ease_out(f as f32 / 6.0)) * 10.0) as i32;
            img.text_c(H / 2 - 7 * s / 2, word, s, fg, 1.0);
            o.push(&img);
        }
    }

    // 3. Claude draws the frog through MCP (one snapshot per real tool call).
    let mut ed = Editor::new();
    let calls: [(&str, &str, &str); 7] = [
        ("00", "create_canvas 32x32", "Claude starts a sprite over MCP"),
        ("01", "draw_map  +81 px", "outline, top half"),
        ("02", "draw_map  +66 px", "outline, bottom half"),
        ("03", "draw_map  +164 px", "head and hat fills"),
        ("04", "draw_map  +238 px", "body and belly"),
        ("05", "draw_map  +123 px", "shading and cheeks"),
        ("06", "draw_map  +12 px", "a flower on the hat"),
    ];
    for (step, call, note) in calls.iter() {
        ed.set_doc(load(&still(step)), Some(call.split_whitespace().next().unwrap()));
        let n = 2 * BEAT_FRAMES; // two beats per MCP call
        for f in 0..n {
            let mut img = ed.frame();
            caption(&mut img, call, note, ease_out(f as f32 / 4.0));
            o.push(&img);
        }
    }

    // 4. Look: the preview image Claude gets back, flower floating.
    {
        let mut st = StudioState::new();
        st.doc = load(&still("06"));
        let opts = PreviewOptions {
            frames: vec![0],
            scale: Some(26),
            grid: true,
            rulers: true,
            reference: ReferenceMode::Off,
            background: None,
            columns: 4,
            layer: None,
        };
        let p = render_preview(&st, &opts).unwrap();
        let rgba = image::load_from_memory(&p.png).unwrap().to_rgba8();
        let (pw, ph) = rgba.dimensions();
        let (px, py) = ((W - pw as i32) / 2 + 300, (H - ph as i32) / 2);
        let s = p.scale as i32;
        let (ix, iy) = (px + 35, py + 45);
        for f in 0..8 * BEAT_FRAMES {
            let mut img = Img::new(BG);
            let k = ease_out(f as f32 / 10.0);
            img.blit_rgba(px + ((1.0 - k) * 80.0) as i32, py, pw, ph, rgba.as_raw(), 1);
            img.text(110, 300, "preview", 8, YELLOW, 1.0);
            img.text(110, 400, "Claude gets the canvas", 4, CREAM, 1.0);
            img.text(110, 440, "back as an image, with", 4, CREAM, 1.0);
            img.text(110, 480, "a grid and rulers.", 4, CREAM, 1.0);
            if f >= 34 {
                let on = (f - 34) / 6 % 2 == 0 || f >= 58;
                if on {
                    let (bx, by) = (ix + 17 * s, iy - 1 * s);
                    img.frame(bx, by, 7 * s, 6 * s, 6, YELLOW);
                }
                img.text(110, 600, "the flower is floating", 4, YELLOW, 1.0);
                img.text(110, 640, "3 px above the hat.", 4, YELLOW, 1.0);
            }
            o.push(&img);
        }
    }

    // 5. Fix.
    for (step, call, note) in [
        ("07", "set_pixels  12 px", "erase the floating flower"),
        ("08", "draw_map  +10 px", "redraw it on the hat"),
    ] {
        ed.set_doc(load(&still(step)), Some(call.split_whitespace().next().unwrap()));
        for f in 0..2 * BEAT_FRAMES {
            let mut img = ed.frame();
            caption(&mut img, call, note, ease_out(f as f32 / 4.0));
            o.push(&img);
        }
    }
    {
        let mut img = ed.frame();
        caption(&mut img, "done", "32x32, 12 colors, every pixel on the grid", 1.0);
        o.hold(&img, 4 * BEAT_FRAMES);
    }

    // 6. Animation in the timeline.
    {
        let anim = load(&root.join("ExampleAssets/sprite.pivxel"));
        let frames = anim.frames.len();
        let per = (FPS / anim.fps.max(1)).max(1) as usize;
        for f in 0..(6 * BEAT_FRAMES) as usize {
            let mut d = anim.clone();
            d.select_frame((f / per) % frames).unwrap();
            ed.set_doc(d, None);
            let mut img = ed.frame();
            caption(&mut img, "frames + timeline", "animate, onion skin, play it back", 1.0);
            o.push(&img);
        }
    }

    // 7. Export.
    {
        ed.set_doc(load(&still("08")), None);
        ed.app.snapshot_scene("export");
        let mut img = ed.frame();
        caption(&mut img, "export", "PNG, sprite sheet, GIF, Windows cursor", 1.0);
        o.hold(&img, 4 * BEAT_FRAMES);
    }

    // 8. Gallery.
    {
        let docs = [
            load(&still("08")),
            load(&root.join("ExampleAssets/Koala.pivxel")),
            load(&root.join("ExampleAssets/Sloth.pivxel")),
        ];
        let s = 12;
        let gap = 90;
        let total = 3 * 32 * s + 2 * gap;
        for f in 0..8 * BEAT_FRAMES {
            let mut img = Img::new(BG);
            for (i, d) in docs.iter().enumerate() {
                let k = back_out((f as f32 - i as f32 * 8.0) / 12.0);
                if k <= 0.0 {
                    continue;
                }
                let px = d.composite_frame(0).unwrap();
                let x = (W - total) / 2 + i as i32 * (32 * s + gap);
                let y = 300 + ((1.0 - k) * 60.0) as i32;
                img.sprite(x, y, d.width, d.height, &px, s);
            }
            if f > 30 {
                img.text_c(780, "made in Pivxel", 6, CREAM, ease_out((f - 30) as f32 / 8.0));
            }
            o.push(&img);
        }
    }

    // 9. End card.
    for f in 0..9 * BEAT_FRAMES {
        let mut img = Img::new(BG);
        logo(&mut img, &icon, W / 2, 120, 16, 2.0, 12, 2.0);
        let a = ease_out((f as f32 - 6.0) / 10.0);
        img.text_c(700, "free and open source - MIT", 5, YELLOW, a);
        img.text_c(790, "github.com/Pivxel/Pivxel", 5, CREAM, ease_out((f as f32 - 16.0) / 10.0));
        img.text_c(860, "Windows build in Releases", 3, DIM, ease_out((f as f32 - 26.0) / 10.0));
        if f > 97 {
            img.rect(0, 0, W, H, BG, (f - 97) as f32 / 20.0);
        }
        o.push(&img);
    }

    drop(o.ff.stdin.take());
    let st = o.ff.wait().unwrap();
    println!("{} frames ({:.1}s) -> {} [{}]", o.frames, o.frames as f32 / FPS as f32, out, st);
}
