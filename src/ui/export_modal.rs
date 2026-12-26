use std::path::PathBuf;

use crate::audio::AudioTrack;
use crate::canvas::{RgbaColor, SharedStudioState, StackOptions};
use crate::export::{
    export_cur_file, export_frame_png_file, export_gif_file, export_sprite_sheet_png_file,
    export_stack_turntable_gif_file, export_stack_turntable_sheet_file, gif_delay_cs,
    parse_hotspot, EXPORT_SCALE_PRESETS,
};
use crate::video::{
    prepare_video, spawn_encode, video_layout, video_length_ms, VideoLength, VideoOptions,
    VideoShape, VIDEO_SCALE_PRESETS,
};

use super::font::{measure_text, GLYPH_H};
use super::pixui::{PixUi, Rect, SimpleKey};
use super::skin::IconKind;
use super::{ExportModalState, ExportMode};

/// Backgrounds the MP4 tab cycles through (MP4 has no transparency).
const VIDEO_BACKGROUNDS: [(&str, RgbaColor); 4] = [
    ("Black", RgbaColor::rgb(0, 0, 0)),
    ("White", RgbaColor::rgb(255, 255, 255)),
    ("Gray", RgbaColor::rgb(48, 48, 56)),
    ("Green", RgbaColor::rgb(0, 255, 0)),
];

pub fn show_export_modal(
    ui: &mut PixUi<'_>,
    shared_state: &SharedStudioState,
    modal: &mut ExportModalState,
    audio: Option<&AudioTrack>,
) {
    if !modal.open {
        return;
    }

    ui.modal_blocking = false;
    ui.draw_dim_overlay();

    let mw = 312;
    let mh = match modal.mode {
        ExportMode::Stack => 192,
        ExportMode::Video => 204,
        _ => 166,
    };
    let mx = (ui.buf.width as i32 - mw) / 2;
    let my = (ui.buf.height as i32 - mh) / 2;
    let win = Rect::new(mx, my, mw, mh);

    ui.panel(win);
    let title_r = Rect::new(win.x + 2, win.y + 2, win.w - 4, 16);
    ui.titlebar(
        title_r,
        match modal.mode {
            ExportMode::Gif => "EXPORT GIF",
            ExportMode::Video => "EXPORT MP4",
            ExportMode::Cursor => "EXPORT CURSOR",
            ExportMode::Tilemap => "EXPORT TILEMAP",
            ExportMode::Stack => "EXPORT 2.5D STACK",
            _ => "EXPORT PNG",
        },
    );

    if ui.button(
        Rect::new(title_r.right() - 15, title_r.y + 1, 14, 14),
        "",
        Some(IconKind::Close),
        false,
        true,
        Some("Close"),
    ) {
        *ui.focused_input = None;
        modal.open = false;
        return;
    }

    let left = win.x + 8;
    let mut y = title_r.bottom() + 7;

    let tab_w = (win.w - 16 - 18) / 7;
    let stack_def = if modal.stack_as_gif { "turntable.gif" } else { "turntable.png" };
    let stack_ext = if modal.stack_as_gif { "gif" } else { "png" };
    let tabs: [(ExportMode, &str, &str, &str, &str); 7] = [
        (ExportMode::SingleFrame, "Frame", "Current frame as PNG", "sprite.png", "png"),
        (ExportMode::SpriteSheet, "Sheet", "All frames as a PNG sprite sheet", "spritesheet.png", "png"),
        (ExportMode::Gif, "GIF", "Animated GIF of all frames", "animation.gif", "gif"),
        (ExportMode::Video, "MP4", "Video with the timeline's music", "animation.mp4", "mp4"),
        (ExportMode::Cursor, "Cursor", "Windows .cur mouse cursor", "cursor.cur", "cur"),
        (ExportMode::Tilemap, "Map", "Tileset PNG + Tiled .tmj map (Godot, Unity, MonoGame)", "level.tmj", "tmj"),
        (ExportMode::Stack, "Stack", "2.5D sprite stack turntable (layers = Z slices)", stack_def, stack_ext),
    ];
    for (i, (mode, label, tip, default, ext)) in tabs.into_iter().enumerate() {
        if ui.button(
            Rect::new(left + (tab_w + 3) * i as i32, y, tab_w, 16),
            label,
            None,
            modal.mode == mode,
            true,
            Some(tip),
        ) && modal.mode != mode
        {
            modal.mode = mode;
            if mode != ExportMode::SpriteSheet && *ui.focused_input == Some("exp_cols") {
                *ui.focused_input = None;
            }
            if mode != ExportMode::Cursor && *ui.focused_input == Some("exp_hot") {
                *ui.focused_input = None;
            }
            modal.path_input = swap_ext(&modal.path_input, default, ext);
            modal.status = None;
        }
    }
    y += 21;

    let th = ui.theme();
    // Nearest-neighbor scale presets
    ui.buf
        .draw_text(left, y + (15 - GLYPH_H) / 2, "Scale:", th.text);
    let mut sx = left + 42;
    let is_video = modal.mode == ExportMode::Video;
    let presets = if is_video { VIDEO_SCALE_PRESETS } else { EXPORT_SCALE_PRESETS };
    // Fixed-size videos pick the largest whole scale that fits.
    let auto_scale = is_video && modal.video_shape != VideoShape::Sprite;
    for preset in presets {
        let lbl = format!("{}x", preset);
        let current = if is_video { modal.video_scale } else { modal.scale };
        if ui.button(
            Rect::new(sx, y, 26, 15),
            &lbl,
            None,
            !auto_scale && current == preset,
            !auto_scale,
            Some(if auto_scale {
                "Picked for you at this shape"
            } else {
                "Nearest-neighbor integer scale"
            }),
        ) {
            if is_video {
                modal.video_scale = preset;
            } else {
                modal.scale = preset;
            }
        }
        sx += 29;
    }
    y += 20;

    let (doc_w, doc_h, active_frame, frame_count, fps) = {
        let guard = shared_state.lock().expect("studio state lock");
        (
            guard.doc.width,
            guard.doc.height,
            guard.doc.active_frame,
            guard.doc.frames.len(),
            guard.doc.fps,
        )
    };

    if modal.mode == ExportMode::Gif {
        let info = format!(
            "Out: {}x{}, {} frame{}, {}fps loop",
            doc_w.saturating_mul(modal.scale),
            doc_h.saturating_mul(modal.scale),
            frame_count,
            if frame_count == 1 { "" } else { "s" },
            fps
        );
        ui.buf.draw_text(left, y + 3, &info, th.text_dim);
        let r = Rect::new(left, y, win.w - 16, 15);
        if ui.hovered(r) {
            ui.set_tooltip(format!("Frame delay {}0 ms (set FPS in the timeline)
Exact colors up to 255; <50% alpha = transparent", gif_delay_cs(fps)));
        }
        y += 18;
    } else if modal.mode == ExportMode::Video {
        ui.buf.draw_text(left, y + (15 - GLYPH_H) / 2, "Shape:", th.text);
        let mut bx = left + 42;
        for (shape, label, tip) in [
            (VideoShape::Sprite, "Sprite", "Just the sprite, scaled up"),
            (VideoShape::Vertical, "Short", "1080x1920 for Shorts, TikTok and Reels"),
            (VideoShape::Wide, "Wide", "1920x1080 for YouTube"),
            (VideoShape::Square, "Square", "1080x1080"),
        ] {
            let bw = measure_text(label) + 10;
            if ui.button(Rect::new(bx, y, bw, 15), label, None, modal.video_shape == shape, true, Some(tip)) {
                modal.video_shape = shape;
            }
            bx += bw + 3;
        }
        y += 19;

        let music = audio.filter(|_| modal.video_music);
        if music.is_none() && modal.video_length == VideoLength::Song {
            modal.video_length = VideoLength::Loops(1);
        }
        ui.buf.draw_text(left, y + (15 - GLYPH_H) / 2, "Play:", th.text);
        let mut bx = left + 42;
        for (length, label, tip) in [
            (VideoLength::Loops(1), "1x", "Play the animation once"),
            (VideoLength::Loops(2), "2x", "Play the animation twice"),
            (VideoLength::Loops(4), "4x", "Play the animation 4 times"),
            (VideoLength::Loops(8), "8x", "Play the animation 8 times"),
            (VideoLength::Song, "Song", "Loop the animation until the music ends"),
        ] {
            let bw = measure_text(label) + 12;
            let usable = length != VideoLength::Song || music.is_some();
            if ui.button(Rect::new(bx, y, bw, 15), label, None, modal.video_length == length, usable, Some(tip)) {
                modal.video_length = length;
            }
            bx += bw + 3;
        }
        y += 19;

        let (bg_name, _) = VIDEO_BACKGROUNDS[modal.video_bg % VIDEO_BACKGROUNDS.len()];
        ui.buf.draw_text(left, y + (15 - GLYPH_H) / 2, "Back:", th.text);
        if ui.button(
            Rect::new(left + 42, y, 46, 15),
            bg_name,
            None,
            false,
            true,
            Some("Color behind transparent pixels (click to change)"),
        ) {
            modal.video_bg = (modal.video_bg + 1) % VIDEO_BACKGROUNDS.len();
        }
        let (music_lbl, music_tip) = match audio {
            Some(t) if modal.video_music => ("Music: on", t.name.clone()),
            Some(t) => ("Music: off", t.name.clone()),
            None => ("No music", "Add some with Frame > Load Audio".to_string()),
        };
        if ui.button(
            Rect::new(left + 92, y, 72, 15),
            music_lbl,
            None,
            music.is_some(),
            audio.is_some(),
            Some(&music_tip),
        ) {
            modal.video_music = !modal.video_music;
        }
        y += 19;

        let one_loop_ms: u64 = {
            let g = shared_state.lock().expect("studio state lock");
            (0..frame_count).map(|f| g.doc.frame_duration_ms(f) as u64).sum()
        };
        let size = video_layout(doc_w, doc_h, modal.video_shape, modal.video_scale);
        let length = video_length_ms(one_loop_ms, modal.video_length, music.map(|t| t.duration_secs));
        match (size, length) {
            (Ok(l), Ok(ms)) => {
                let s = format!("Out: {}x{}, {:.1}s", l.out_w, l.out_h, ms as f64 / 1000.0);
                ui.buf.draw_text(left, y, &s, th.text_dim);
            }
            (Err(e), _) | (_, Err(e)) => ui.buf.draw_text(left, y, &e, th.status_warn),
        }
        y += 13;
    } else if modal.mode == ExportMode::Cursor {
        ui.buf
            .draw_text(left, y + (15 - GLYPH_H) / 2, "Hotspot x,y:", th.text);
        ui.text_input(
            "exp_hot",
            Rect::new(left + 78, y, 48, 15),
            &mut modal.hotspot_input,
            "0,0",
            9,
        );
        let hot_r = Rect::new(left, y, 126, 15);
        if ui.hovered(hot_r) {
            ui.set_tooltip("The pixel that clicks (sprite pixels, 0,0 = top-left)".to_string());
        }
        y += 19;
        let (out_w, out_h) = (doc_w.saturating_mul(modal.scale), doc_h.saturating_mul(modal.scale));
        match parse_hotspot(&modal.hotspot_input) {
            None => ui.buf.draw_text(left, y, "Hotspot must look like 3,4", th.status_warn),
            Some((hx, hy)) if hx >= doc_w || hy >= doc_h => {
                ui.buf.draw_text(left, y, "Hotspot is outside the sprite", th.status_warn)
            }
            Some(_) if out_w > 256 || out_h > 256 => {
                ui.buf.draw_text(left, y, "Over 256 px: lower the scale", th.status_warn)
            }
            Some(_) => {
                let s = format!("Out: {}x{} .cur (F{}/{})", out_w, out_h, active_frame + 1, frame_count);
                ui.buf.draw_text(left, y, &s, th.text_dim);
            }
        }
        y += 13;
    } else if modal.mode == ExportMode::Tilemap {
        ui.buf.draw_text(left, y + 3, "Writes level.tmj + level.png (tileset)", th.text_dim);
        y += 18;
    } else if modal.mode == ExportMode::Stack {
        // Row 1: Format (GIF / Sheet) + Angles presets
        ui.buf.draw_text(left, y + (15 - GLYPH_H) / 2, "Out:", th.text);
        if ui.button(
            Rect::new(left + 32, y, 34, 15),
            "GIF",
            None,
            modal.stack_as_gif,
            true,
            Some("Spinning animated GIF"),
        ) && !modal.stack_as_gif
        {
            modal.stack_as_gif = true;
            modal.path_input = swap_ext(&modal.path_input, "turntable.gif", "gif");
        }
        if ui.button(
            Rect::new(left + 69, y, 42, 15),
            "Sheet",
            None,
            !modal.stack_as_gif,
            true,
            Some("Horizontal PNG turntable sprite sheet"),
        ) && modal.stack_as_gif
        {
            modal.stack_as_gif = false;
            modal.path_input = swap_ext(&modal.path_input, "turntable.png", "png");
        }

        ui.buf.draw_text(left + 118, y + (15 - GLYPH_H) / 2, "Ang:", th.text);
        let mut ax = left + 148;
        for ang in [8u32, 16, 24, 32] {
            let lbl = ang.to_string();
            if ui.button(
                Rect::new(ax, y, 22, 15),
                &lbl,
                None,
                modal.stack_angles == ang,
                true,
                Some("Number of turntable angles around 360 degrees"),
            ) {
                modal.stack_angles = ang;
            }
            ax += 24;
        }
        y += 19;

        // Row 2: Z-step, Shade, Crisp (RotSprite)
        let step_lbl = format!("Z-Step: {}", modal.stack_step);
        if ui.button(
            Rect::new(left, y, 68, 15),
            &step_lbl,
            None,
            modal.stack_step > 1,
            true,
            Some("Vertical thickness per layer (cycles 1-4)"),
        ) {
            modal.stack_step = if modal.stack_step >= 4 { 1 } else { modal.stack_step + 1 };
        }
        if ui.button(
            Rect::new(left + 72, y, 52, 15),
            "Shade",
            None,
            modal.stack_shade,
            true,
            Some("Subtly darken lower layers for 2.5D depth"),
        ) {
            modal.stack_shade = !modal.stack_shade;
        }
        if ui.button(
            Rect::new(left + 128, y, 66, 15),
            "RotSprite",
            None,
            modal.stack_rotsprite,
            true,
            Some("Scale2x-assisted rotation for cleaner diagonal edges"),
        ) {
            modal.stack_rotsprite = !modal.stack_rotsprite;
        }
        y += 19;

        let (sw, sh) = {
            let g = shared_state.lock().expect("studio state lock");
            crate::canvas::stack::stack_dimensions(&g.doc, g.doc.active_frame, modal.stack_step)
                .unwrap_or((doc_w, doc_h))
        };
        let info = if modal.stack_as_gif {
            format!(
                "GIF: {}x{} px, {} angles, {}fps",
                sw.saturating_mul(modal.scale),
                sh.saturating_mul(modal.scale),
                modal.stack_angles,
                fps
            )
        } else {
            format!(
                "Sheet: {}x{} ({}x{} x {} angles)",
                sw.saturating_mul(modal.scale).saturating_mul(modal.stack_angles),
                sh.saturating_mul(modal.scale),
                sw.saturating_mul(modal.scale),
                sh.saturating_mul(modal.scale),
                modal.stack_angles
            )
        };
        ui.buf.draw_text(left, y, &info, th.text_dim);
        y += 13;
    } else if modal.mode == ExportMode::SingleFrame {
        let info = format!(
            "Out: {}x{} px (F{}/{})",
            doc_w.saturating_mul(modal.scale),
            doc_h.saturating_mul(modal.scale),
            active_frame + 1,
            frame_count
        );
        ui.buf.draw_text(left, y + 3, &info, th.text_dim);
        y += 18;
    } else {
        ui.buf
            .draw_text(left, y + (15 - GLYPH_H) / 2, "Cols (blank=row):", th.text);
        ui.text_input(
            "exp_cols",
            Rect::new(left + 108, y, 48, 15),
            &mut modal.columns_input,
            "auto",
            4,
        );
        y += 19;

        let col_str = modal.columns_input.trim();
        let cols_preview = if col_str.is_empty() {
            Some(frame_count as u32)
        } else {
            col_str.parse::<u32>().ok().filter(|&c| c >= 1)
        };
        match cols_preview {
            None => {
                ui.buf
                    .draw_text(left, y, "Cols must be >= 1", th.status_warn);
            }
            Some(cols) => {
                let rows = (frame_count as u32).div_ceil(cols);
                let sw = doc_w.checked_mul(modal.scale).and_then(|v| v.checked_mul(cols));
                let sh = doc_h.checked_mul(modal.scale).and_then(|v| v.checked_mul(rows));
                match (sw, sh) {
                    (Some(w), Some(h)) => {
                        let s = format!("Sheet: {}x{} ({}x{}, {}f)", w, h, cols, rows, frame_count);
                        ui.buf.draw_text(left, y, &s, th.text_dim);
                    }
                    _ => {
                        ui.buf.draw_text(left, y, "Dimensions overflow", th.status_err);
                    }
                }
            }
        }
        y += 13;
    }

    ui.buf
        .draw_text(left, y + (15 - GLYPH_H) / 2, "Path:", th.text);
    let browse_w = 46;
    let path_w = win.w - 16 - 36 - browse_w - 4;
    ui.text_input(
        "exp_path",
        Rect::new(left + 36, y, path_w, 15),
        &mut modal.path_input,
        "sprite.png",
        200,
    );
    if ui.button(
        Rect::new(left + 36 + path_w + 4, y, browse_w, 15),
        "Browse",
        None,
        false,
        true,
        None,
    ) {
        let default_name = match modal.mode {
            ExportMode::SingleFrame => "sprite.png",
            ExportMode::SpriteSheet => "spritesheet.png",
            ExportMode::Gif => "animation.gif",
            ExportMode::Video => "animation.mp4",
            ExportMode::Cursor => "cursor.cur",
            ExportMode::Tilemap => "level.tmj",
            ExportMode::Stack => if modal.stack_as_gif { "turntable.gif" } else { "turntable.png" },
        };
        let (filter_name, ext) = match modal.mode {
            ExportMode::Gif => ("GIF Animation", "gif"),
            ExportMode::Video => ("MP4 Video", "mp4"),
            ExportMode::Cursor => ("Windows Cursor", "cur"),
            ExportMode::Tilemap => ("Tiled Map", "tmj"),
            ExportMode::Stack if modal.stack_as_gif => ("GIF Animation", "gif"),
            _ => ("PNG Image", "png"),
        };
        if let Some(picked) = rfd::FileDialog::new()
            .add_filter(filter_name, &[ext])
            .set_file_name(default_name)
            .save_file()
        {
            modal.path_input = picked.display().to_string();
            modal.status = None;
        }
    }
    y += 20;

    if let Some(status) = &modal.status {
        let prev = ui.buf.clip_rect();
        ui.buf.set_clip(win.inset(6));
        let (msg, color) = match status {
            Ok(msg) => (msg, th.status_ok),
            Err(err) => (err, th.status_err),
        };
        let first_line = msg.lines().next().unwrap_or("");
        ui.buf.draw_text(left, y, first_line, color);
        ui.buf.set_clip(prev);
        // Long messages get cut off, so hovering shows all of it.
        let cut = first_line.len() < msg.len() || measure_text(first_line) > win.w - 16;
        if cut && ui.hovered(Rect::new(left, y, win.w - 16, GLYPH_H + 2)) {
            ui.set_tooltip(msg.clone());
        }
    }

    // Enter exports (when no other input is mid-edit), so the dialog works from the keyboard.
    let encoding = modal.video_task.is_some();
    let enter_export = !encoding
        && ui.input.key_pressed(SimpleKey::Enter)
        && ui.focused_input.map_or(true, |f| f.starts_with("exp_"));
    let btn_y = win.bottom() - 22;
    let exp_w = measure_text("Export") + 22;
    let close_w = measure_text("Close") + 16;

    if ui.button(
        Rect::new(left, btn_y, exp_w, 16),
        "Export",
        Some(IconKind::Export),
        !encoding,
        !encoding,
        Some(if encoding { "Wait for the video to finish" } else { "Export (Enter)" }),
    ) || enter_export {
        let raw_path = modal.path_input.trim();
        if raw_path.is_empty() {
            modal.status = Some(Err("Output path cannot be empty".to_string()));
        } else {
            let mut path = PathBuf::from(raw_path);
            if path.extension().is_none() {
                path.set_extension(match modal.mode {
                    ExportMode::Gif => "gif",
                    ExportMode::Video => "mp4",
                    ExportMode::Cursor => "cur",
                    ExportMode::Tilemap => "tmj",
                    ExportMode::Stack if modal.stack_as_gif => "gif",
                    _ => "png",
                });
            }
            let columns = if modal.mode == ExportMode::SpriteSheet {
                let col_str = modal.columns_input.trim();
                if col_str.is_empty() {
                    Ok(None)
                } else {
                    match col_str.parse::<u32>() {
                        Ok(c) => Ok(Some(c)),
                        Err(_) => Err("Columns must be a positive integer".to_string()),
                    }
                }
            } else {
                Ok(None)
            };

            match columns {
                Err(e) => modal.status = Some(Err(e)),
                Ok(cols) => {
                    let mut gif_warning = false;
                    let guard = shared_state.lock().expect("studio state lock");
                    let res = match modal.mode {
                        ExportMode::SingleFrame => export_frame_png_file(
                            &guard.doc,
                            guard.doc.active_frame,
                            modal.scale,
                            &path,
                        ),
                        ExportMode::SpriteSheet => {
                            export_sprite_sheet_png_file(&guard.doc, modal.scale, cols, &path)
                        }
                        ExportMode::Gif => export_gif_file(&guard.doc, modal.scale, &path).map(|i| {
                            if !i.exact_colors {
                                gif_warning = true;
                            }
                        }),
                        ExportMode::Video => {
                            let play: Vec<usize> = (0..guard.doc.frames.len()).collect();
                            let opts = VideoOptions {
                                shape: modal.video_shape,
                                scale: modal.video_scale,
                                length: modal.video_length,
                                background: VIDEO_BACKGROUNDS[modal.video_bg % VIDEO_BACKGROUNDS.len()].1,
                            };
                            let music = audio.filter(|_| modal.video_music).map(|t| (t, 0.0));
                            prepare_video(&guard.doc, &play, opts, music).map(|job| {
                                modal.video_task = Some(spawn_encode(job, path.clone()));
                            })
                        }
                        ExportMode::Cursor => match parse_hotspot(&modal.hotspot_input) {
                            Some(hot) => export_cur_file(&guard.doc, guard.doc.active_frame, modal.scale, hot, &path),
                            None => Err("Hotspot must look like x,y (e.g. 0,0)".to_string()),
                        },
                        ExportMode::Tilemap => crate::export::export_tilemap_files(&guard.doc, guard.doc.active_frame, modal.scale, &path).map(|_| ()),
                        ExportMode::Stack => {
                            let opts = StackOptions {
                                angle_deg: 0.0,
                                step: modal.stack_step,
                                depth_shade: modal.stack_shade,
                                rotsprite: modal.stack_rotsprite,
                            };
                            if modal.stack_as_gif {
                                export_stack_turntable_gif_file(
                                    &guard.doc,
                                    guard.doc.active_frame,
                                    modal.stack_angles,
                                    0.0,
                                    opts,
                                    modal.scale,
                                    guard.doc.fps,
                                    &path,
                                )
                                .map(|i| {
                                    if !i.exact_colors {
                                        gif_warning = true;
                                    }
                                })
                            } else {
                                export_stack_turntable_sheet_file(
                                    &guard.doc,
                                    guard.doc.active_frame,
                                    modal.stack_angles,
                                    0.0,
                                    opts,
                                    modal.scale,
                                    None,
                                    &path,
                                )
                                .map(|_| ())
                            }
                        }
                    };
                    modal.status = Some(match res {
                        Ok(()) if modal.video_task.is_some() => Ok("Making the video...".to_string()),
                        Ok(()) if gif_warning => Ok(format!("Saved (>255 colors, reduced): {}", path.display())),
                        Ok(()) => Ok(format!("Saved: {}", path.display())),
                        Err(e) => Err(e),
                    });
                }
            }
        }
    }

    if ui.button(
        Rect::new(left + exp_w + 6, btn_y, close_w, 16),
        "Close",
        None,
        false,
        true,
        None,
    ) {
        *ui.focused_input = None;
        modal.open = false;
    }
}

/// Keep the user's file name but switch its extension; fall back to `default`.
fn swap_ext(path: &str, default: &str, ext: &str) -> String {
    let p = path.trim();
    if p.is_empty()
        || p == "sprite.png"
        || p == "spritesheet.png"
        || p == "animation.gif"
        || p == "animation.mp4"
        || p == "cursor.cur"
        || p == "level.tmj"
        || p == "turntable.gif"
        || p == "turntable.png"
    {
        return default.to_string();
    }
    let mut pb = std::path::PathBuf::from(p);
    pb.set_extension(ext);
    pb.display().to_string()
}
