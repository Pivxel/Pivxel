//! MP4 export with the timeline's music. Frames are piped to ffmpeg at sprite
//! size and ffmpeg scales them up with nearest-neighbor, so pixels stay crisp
//! and the pipe stays small. ffmpeg is a separate program the user installs.

use std::collections::HashMap;
use std::io::{BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use crate::audio::AudioTrack;
use crate::canvas::{CanvasDocument, RgbaColor};

pub const VIDEO_SCALE_PRESETS: [u32; 4] = [4, 8, 16, 32];
pub const MAX_VIDEO_SCALE: u32 = 64;
/// Largest side most H.264 players and encoders accept.
pub const MAX_VIDEO_SIDE: u32 = 4096;
const VIDEO_FPS: u64 = 60;
const MAX_VIDEO_MS: u64 = 30 * 60 * 1000;
const MAX_FRAME_BYTES: usize = 2 * 1024 * 1024 * 1024 - 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VideoShape {
    /// The sprite itself, scaled up.
    Sprite,
    /// 1080x1920 for Shorts, TikTok and Reels.
    Vertical,
    /// 1920x1080.
    Wide,
    /// 1080x1080.
    Square,
}

impl VideoShape {
    pub fn parse(s: &str) -> Result<Self, String> {
        match s {
            "sprite" => Ok(Self::Sprite),
            "vertical" => Ok(Self::Vertical),
            "wide" => Ok(Self::Wide),
            "square" => Ok(Self::Square),
            o => Err(format!(
                "Unknown video shape '{}' (sprite, vertical, wide, square)",
                o
            )),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VideoLength {
    /// Play the animation this many times.
    Loops(u32),
    /// Loop the animation until the music ends.
    Song,
}

#[derive(Clone, Copy, Debug)]
pub struct VideoOptions {
    pub shape: VideoShape,
    /// Only used by `VideoShape::Sprite`; the others pick the largest that fits.
    pub scale: u32,
    pub length: VideoLength,
    /// Shows through transparent pixels and fills the borders (MP4 has no alpha).
    pub background: RgbaColor,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VideoLayout {
    pub scaled_w: u32,
    pub scaled_h: u32,
    pub out_w: u32,
    pub out_h: u32,
}

/// Output size for a sprite. H.264 needs even sides, so odd ones gain a pixel.
pub fn video_layout(w: u32, h: u32, shape: VideoShape, scale: u32) -> Result<VideoLayout, String> {
    if w == 0 || h == 0 {
        return Err("Dimensions must be >= 1".to_string());
    }
    let canvas = match shape {
        VideoShape::Sprite => None,
        VideoShape::Vertical => Some((1080, 1920)),
        VideoShape::Wide => Some((1920, 1080)),
        VideoShape::Square => Some((1080, 1080)),
    };
    let s = match canvas {
        None if !(1..=MAX_VIDEO_SCALE).contains(&scale) => {
            return Err(format!("Video scale must be 1..{}", MAX_VIDEO_SCALE));
        }
        None => scale,
        Some((cw, ch)) => (cw / w).min(ch / h),
    };
    if s == 0 {
        return Err("Sprite is too big for this video shape".to_string());
    }
    let scaled_w = w.checked_mul(s).ok_or("Video width overflow")?;
    let scaled_h = h.checked_mul(s).ok_or("Video height overflow")?;
    let (out_w, out_h) = canvas.unwrap_or((
        scaled_w.saturating_add(scaled_w % 2),
        scaled_h.saturating_add(scaled_h % 2),
    ));
    if out_w > MAX_VIDEO_SIDE || out_h > MAX_VIDEO_SIDE {
        return Err(format!(
            "Over {} px ({}x{}): lower the scale",
            MAX_VIDEO_SIDE, out_w, out_h
        ));
    }
    Ok(VideoLayout {
        scaled_w,
        scaled_h,
        out_w,
        out_h,
    })
}

#[derive(Clone, Debug)]
struct AudioClip {
    channels: u16,
    sample_rate: u32,
    samples: Vec<f32>,
}

/// Everything an export needs, copied out of the document so encoding can run
/// on another thread without holding the studio lock.
#[derive(Clone, Debug)]
pub struct VideoJob {
    src_w: u32,
    src_h: u32,
    layout: VideoLayout,
    background: RgbaColor,
    /// Flattened RGB24 pictures.
    pictures: Vec<Vec<u8>>,
    /// Picture shown at each step of one loop.
    order: Vec<usize>,
    /// When each step of one loop ends, in ms.
    ends_ms: Vec<u64>,
    total_ms: u64,
    audio: Option<AudioClip>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct VideoInfo {
    pub width: u32,
    pub height: u32,
    pub duration_secs: f64,
    pub has_audio: bool,
}

/// How long the video runs. `audio_secs` is the music left after its start point.
pub fn video_length_ms(
    one_loop_ms: u64,
    length: VideoLength,
    audio_secs: Option<f64>,
) -> Result<u64, String> {
    let ms = match length {
        VideoLength::Loops(n) => one_loop_ms.saturating_mul(n.max(1) as u64),
        VideoLength::Song => {
            let secs = audio_secs.ok_or("Matching the song needs music")?;
            (secs * 1000.0).ceil() as u64
        }
    };
    if ms == 0 {
        return Err("Nothing to export: the video would be empty".to_string());
    }
    if ms > MAX_VIDEO_MS {
        return Err("Videos can be up to 30 minutes long".to_string());
    }
    Ok(ms)
}

/// Copy what the export needs out of `doc`. `play` is the frame order;
/// `audio` is the music and the second in it where the video starts.
pub fn prepare_video(
    doc: &CanvasDocument,
    play: &[usize],
    opts: VideoOptions,
    audio: Option<(&AudioTrack, f64)>,
) -> Result<VideoJob, String> {
    if play.is_empty() {
        return Err("No frames to export".to_string());
    }
    let layout = video_layout(doc.width, doc.height, opts.shape, opts.scale)?;

    let mut ends_ms = Vec::with_capacity(play.len());
    let mut t = 0u64;
    for &f in play {
        t += doc.frame_duration_ms(f) as u64;
        ends_ms.push(t);
    }
    let audio_left = audio.map(|(track, start)| (track.duration_secs - start.max(0.0)).max(0.0));
    let total_ms = video_length_ms(t, opts.length, audio_left)?;

    let mut slots: HashMap<usize, usize> = HashMap::new();
    let mut pictures: Vec<Vec<u8>> = Vec::new();
    let mut order = Vec::with_capacity(play.len());
    let mut bytes = 0usize;
    for &f in play {
        let slot = match slots.get(&f) {
            Some(&s) => s,
            None => {
                let rgb = flatten_rgb(&doc.composite_frame(f)?, opts.background);
                bytes = bytes.saturating_add(rgb.len());
                if bytes > MAX_FRAME_BYTES {
                    return Err("Animation is too large to export as one video".to_string());
                }
                pictures.push(rgb);
                slots.insert(f, pictures.len() - 1);
                pictures.len() - 1
            }
        };
        order.push(slot);
    }

    let audio = audio.and_then(|(track, start)| clip_audio(track, start, total_ms));
    Ok(VideoJob {
        src_w: doc.width,
        src_h: doc.height,
        layout,
        background: opts.background,
        pictures,
        order,
        ends_ms,
        total_ms,
        audio,
    })
}

fn flatten_rgb(pixels: &[RgbaColor], bg: RgbaColor) -> Vec<u8> {
    let mix = |fg: u8, bg: u8, a: u8| -> u8 {
        let a = a as u32;
        ((fg as u32 * a + bg as u32 * (255 - a) + 127) / 255) as u8
    };
    let mut out = Vec::with_capacity(pixels.len() * 3);
    for p in pixels {
        out.push(mix(p.r, bg.r, p.a));
        out.push(mix(p.g, bg.g, p.a));
        out.push(mix(p.b, bg.b, p.a));
    }
    out
}

fn clip_audio(track: &AudioTrack, start_secs: f64, total_ms: u64) -> Option<AudioClip> {
    let ch = track.channels.max(1) as usize;
    let rate = track.sample_rate.max(1);
    let total = track.samples.len() / ch;
    let from = ((start_secs.max(0.0) * rate as f64).round() as usize).min(total);
    let want = (total_ms as f64 / 1000.0 * rate as f64).ceil() as usize;
    let to = from.saturating_add(want).min(total);
    if from >= to {
        return None;
    }
    Some(AudioClip {
        channels: ch as u16,
        sample_rate: rate,
        samples: track.samples[from * ch..to * ch].to_vec(),
    })
}

/// 32-bit float WAV, which ffmpeg reads without losing quality.
fn write_wav(path: &Path, clip: &AudioClip) -> std::io::Result<()> {
    let data_len = (clip.samples.len() * 4) as u32;
    let block = clip.channels as u32 * 4;
    let mut w = BufWriter::new(std::fs::File::create(path)?);
    w.write_all(b"RIFF")?;
    w.write_all(&(36 + data_len).to_le_bytes())?;
    w.write_all(b"WAVEfmt ")?;
    w.write_all(&16u32.to_le_bytes())?;
    w.write_all(&3u16.to_le_bytes())?; // IEEE float
    w.write_all(&clip.channels.to_le_bytes())?;
    w.write_all(&clip.sample_rate.to_le_bytes())?;
    w.write_all(&(clip.sample_rate * block).to_le_bytes())?;
    w.write_all(&(block as u16).to_le_bytes())?;
    w.write_all(&32u16.to_le_bytes())?;
    w.write_all(b"data")?;
    w.write_all(&data_len.to_le_bytes())?;
    for s in &clip.samples {
        w.write_all(&s.to_le_bytes())?;
    }
    w.flush()
}

impl VideoJob {
    fn output_frames(&self) -> u64 {
        ((self.total_ms * VIDEO_FPS + 500) / 1000).max(1)
    }

    /// Picture on screen at output frame `k`.
    fn picture_at(&self, k: u64) -> usize {
        let one_loop = self.ends_ms.last().copied().unwrap_or(1).max(1);
        let t = (k * 1000 / VIDEO_FPS) % one_loop;
        let step = self.ends_ms.partition_point(|&end| end <= t);
        self.order[step.min(self.order.len() - 1)]
    }

    /// Encode to `path`. Blocks until ffmpeg is done, so call it off the UI thread.
    /// The file only appears (or replaces an old one) once encoding succeeded.
    pub fn encode(&self, path: &Path) -> Result<VideoInfo, String> {
        static NEXT_ID: AtomicU32 = AtomicU32::new(0);
        let ffmpeg = find_ffmpeg().ok_or_else(missing_ffmpeg_message)?;
        let encoder = pick_encoder(&ffmpeg)?;
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)
                    .map_err(|e| format!("Failed to create output directory: {}", e))?;
            }
        }
        let id = format!(
            "{}-{}",
            std::process::id(),
            NEXT_ID.fetch_add(1, Ordering::Relaxed)
        );
        let part = path.with_file_name(format!(".pivxel-{}.part.mp4", id));
        let wav = std::env::temp_dir().join(format!("pivxel-{}.wav", id));

        let result = self
            .run_ffmpeg(&ffmpeg, encoder, &part, &wav)
            .and_then(|()| {
                std::fs::rename(&part, path).map_err(|e| format!("Failed to save video: {}", e))
            });
        let _ = std::fs::remove_file(&wav);
        if result.is_err() {
            let _ = std::fs::remove_file(&part);
        }
        result.map(|()| VideoInfo {
            width: self.layout.out_w,
            height: self.layout.out_h,
            duration_secs: self.total_ms as f64 / 1000.0,
            has_audio: self.audio.is_some(),
        })
    }

    fn run_ffmpeg(
        &self,
        ffmpeg: &Path,
        encoder: &str,
        out: &Path,
        wav: &Path,
    ) -> Result<(), String> {
        let l = self.layout;
        let bg = self.background;
        let mut cmd = quiet_command(ffmpeg);
        cmd.args(["-hide_banner", "-loglevel", "error", "-nostats", "-y"])
            .args(["-f", "rawvideo", "-pix_fmt", "rgb24"])
            .args(["-s", &format!("{}x{}", self.src_w, self.src_h)])
            .args(["-r", &VIDEO_FPS.to_string(), "-i", "pipe:0"]);
        if let Some(clip) = &self.audio {
            write_wav(wav, clip).map_err(|e| format!("Failed to write temporary audio: {}", e))?;
            cmd.arg("-i").arg(wav);
        }
        cmd.args(["-map", "0:v:0"]);
        if self.audio.is_some() {
            cmd.args(["-map", "1:a:0", "-c:a", "aac", "-b:a", "192k"]);
        }
        cmd.arg("-vf").arg(format!(
            "scale={}:{}:flags=neighbor,pad={}:{}:(ow-iw)/2:(oh-ih)/2:color=0x{:02X}{:02X}{:02X},\
             scale=out_color_matrix=bt709:out_range=tv,format=yuv420p",
            l.scaled_w, l.scaled_h, l.out_w, l.out_h, bg.r, bg.g, bg.b
        ));
        cmd.args(["-c:v", encoder]);
        if encoder == "libx264" {
            cmd.args(["-preset", "medium", "-crf", "14"]);
        } else {
            cmd.args(["-b:v", "16M"]);
        }
        cmd.args(["-colorspace", "bt709", "-color_primaries", "bt709"])
            .args(["-color_trc", "bt709", "-color_range", "tv"])
            .args(["-movflags", "+faststart", "-f", "mp4"])
            .arg(out)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped());

        let mut child = cmd
            .spawn()
            .map_err(|e| format!("Could not start ffmpeg: {}", e))?;
        // Read errors on another thread so a full pipe can never stall ffmpeg.
        let mut stderr = child.stderr.take().ok_or("ffmpeg has no error output")?;
        let errors = std::thread::spawn(move || {
            let mut text = Vec::new();
            let _ = stderr.read_to_end(&mut text);
            String::from_utf8_lossy(&text).into_owned()
        });
        let stdin = child.stdin.take().ok_or("ffmpeg has no input")?;
        let mut pipe = BufWriter::new(stdin);
        let mut written = Ok(());
        for k in 0..self.output_frames() {
            written = pipe.write_all(&self.pictures[self.picture_at(k)]);
            if written.is_err() {
                break; // ffmpeg quit early; its error message says why
            }
        }
        let written = written.and_then(|()| pipe.flush());
        drop(pipe);

        let status = child
            .wait()
            .map_err(|e| format!("ffmpeg did not finish: {}", e))?;
        let errors = errors.join().unwrap_or_default();
        if !status.success() {
            let why = errors
                .lines()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .last()
                .unwrap_or("unknown error");
            return Err(format!("ffmpeg failed: {}", why));
        }
        written.map_err(|e| format!("Failed to send frames to ffmpeg: {}", e))
    }
}

/// Where a background export leaves its result.
pub type VideoTask = Arc<Mutex<Option<Result<String, String>>>>;

pub fn spawn_encode(job: VideoJob, path: PathBuf) -> VideoTask {
    let task: VideoTask = Arc::new(Mutex::new(None));
    let slot = Arc::clone(&task);
    std::thread::spawn(move || {
        let run = std::panic::AssertUnwindSafe(|| job.encode(&path));
        let res = match std::panic::catch_unwind(run) {
            Ok(Ok(i)) => Ok(format!(
                "Saved {:.1}s{}: {}",
                i.duration_secs,
                if i.has_audio { " + music" } else { "" },
                path.display()
            )),
            Ok(Err(e)) => Err(e),
            Err(_) => Err("Video export crashed".to_string()),
        };
        if let Ok(mut s) = slot.lock() {
            *s = Some(res);
        }
    });
    task
}

fn quiet_command(program: &Path) -> Command {
    #[allow(unused_mut)]
    let mut cmd = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    cmd
}

/// `PIVXEL_FFMPEG`, then next to Pivxel, then PATH, then Homebrew.
pub fn find_ffmpeg() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("PIVXEL_FFMPEG").map(PathBuf::from) {
        if p.is_file() {
            return Some(p);
        }
    }
    let name = if cfg!(windows) { "ffmpeg.exe" } else { "ffmpeg" };
    let mut dirs: Vec<PathBuf> = Vec::new();
    if let Some(dir) = std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(Path::to_path_buf))
    {
        dirs.push(dir);
    }
    if let Some(path) = std::env::var_os("PATH") {
        dirs.extend(std::env::split_paths(&path));
    }
    if cfg!(target_os = "macos") {
        dirs.push("/opt/homebrew/bin".into());
        dirs.push("/usr/local/bin".into());
    }
    dirs.into_iter().map(|d| d.join(name)).find(|p| p.is_file())
}

pub fn missing_ffmpeg_message() -> String {
    let how = if cfg!(windows) {
        "Run: winget install ffmpeg\nthen restart Pivxel, or put ffmpeg.exe next to pivxel.exe."
    } else if cfg!(target_os = "macos") {
        "Run: brew install ffmpeg"
    } else {
        "Install the ffmpeg package, e.g. sudo apt install ffmpeg"
    };
    format!("MP4 export needs ffmpeg (free, not installed).\n{}", how)
}

fn pick_encoder(ffmpeg: &Path) -> Result<&'static str, String> {
    let out = quiet_command(ffmpeg)
        .args(["-hide_banner", "-encoders"])
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("Could not start ffmpeg: {}", e))?;
    choose_encoder(&String::from_utf8_lossy(&out.stdout))
        .ok_or_else(|| "This ffmpeg can't write H.264 video. Install a full build.".to_string())
}

fn choose_encoder(listing: &str) -> Option<&'static str> {
    ["libx264", "libopenh264", "h264_videotoolbox", "h264_mf", "h264_nvenc"]
        .into_iter()
        .find(|want| {
            listing
                .lines()
                .any(|l| l.split_whitespace().nth(1) == Some(*want))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn job(ends_ms: Vec<u64>, order: Vec<usize>, total_ms: u64) -> VideoJob {
        VideoJob {
            src_w: 1,
            src_h: 1,
            layout: video_layout(1, 1, VideoShape::Sprite, 2).unwrap(),
            background: RgbaColor::rgb(0, 0, 0),
            pictures: vec![vec![0; 3]; 3],
            order,
            ends_ms,
            total_ms,
            audio: None,
        }
    }

    #[test]
    fn layout_scales_by_whole_pixels() {
        let l = video_layout(32, 40, VideoShape::Vertical, 1).unwrap();
        assert_eq!((l.scaled_w, l.scaled_h), (32 * 33, 40 * 33));
        assert_eq!((l.out_w, l.out_h), (1080, 1920));
        let odd = video_layout(15, 15, VideoShape::Sprite, 1).unwrap();
        assert_eq!((odd.scaled_w, odd.out_w, odd.out_h), (15, 16, 16));
        assert!(video_layout(512, 512, VideoShape::Sprite, 16).is_err());
        assert!(video_layout(16, 16, VideoShape::Sprite, 0).is_err());
        for shape in [VideoShape::Vertical, VideoShape::Wide, VideoShape::Square] {
            assert!(video_layout(512, 512, shape, 1).is_ok());
        }
    }

    #[test]
    fn frames_keep_their_own_timing_and_loop() {
        // 100 ms, then 300 ms, played twice.
        let j = job(vec![100, 400], vec![0, 1], 800);
        assert_eq!(j.output_frames(), 48);
        assert_eq!(j.picture_at(0), 0);
        assert_eq!(j.picture_at(5), 0);
        assert_eq!(j.picture_at(6), 1);
        assert_eq!(j.picture_at(23), 1);
        assert_eq!(j.picture_at(24), 0);
        assert_eq!(j.picture_at(47), 1);
    }

    #[test]
    fn length_follows_loops_or_song() {
        assert_eq!(video_length_ms(500, VideoLength::Loops(4), None), Ok(2000));
        assert_eq!(
            video_length_ms(500, VideoLength::Song, Some(12.5)),
            Ok(12_500)
        );
        assert!(video_length_ms(500, VideoLength::Song, None).is_err());
        assert!(video_length_ms(60_000, VideoLength::Loops(31), None).is_err());
    }

    #[test]
    fn transparent_pixels_show_the_background() {
        let px = [
            RgbaColor::TRANSPARENT,
            RgbaColor::rgb(10, 20, 30),
            RgbaColor::new(255, 255, 255, 128),
        ];
        let out = flatten_rgb(&px, RgbaColor::rgb(0, 200, 0));
        assert_eq!(&out[0..3], &[0, 200, 0]);
        assert_eq!(&out[3..6], &[10, 20, 30]);
        assert_eq!(&out[6..9], &[128, 228, 128]);
    }

    #[test]
    fn audio_is_cut_to_the_video() {
        let track = AudioTrack {
            name: "t".into(),
            channels: 2,
            sample_rate: 1000,
            samples: (0..4000).map(|i| i as f32).collect(), // 2 s stereo
            duration_secs: 2.0,
            peaks: vec![],
            beats: vec![],
        };
        let c = clip_audio(&track, 0.5, 1000).unwrap();
        assert_eq!((c.samples.len(), c.samples[0]), (2000, 1000.0));
        assert_eq!(clip_audio(&track, 1.5, 9000).unwrap().samples.len(), 1000);
        assert!(clip_audio(&track, 5.0, 1000).is_none());
    }

    #[test]
    fn picks_a_real_encoder_from_the_list() {
        let list = " V....D libx264rgb  x\n V....D h264_nvenc  y\n";
        assert_eq!(choose_encoder(list), Some("h264_nvenc"));
        assert_eq!(
            choose_encoder(" V....D libx264  x\n V....D h264_nvenc y"),
            Some("libx264")
        );
        assert_eq!(choose_encoder(""), None);
    }
}
