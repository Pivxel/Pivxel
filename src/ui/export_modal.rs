use std::path::PathBuf;

use crate::canvas::SharedStudioState;
use crate::export::{
    export_cur_file, export_frame_png_file, export_gif_file, parse_hotspot, export_sprite_sheet_png_file, gif_delay_cs,
    EXPORT_SCALE_PRESETS,
};

use super::font::{measure_text, GLYPH_H};
use super::pixui::{PixUi, Rect, SimpleKey};
use super::skin::{IconKind, COL_STATUS_ERR, COL_STATUS_OK, COL_STATUS_WARN, COL_TEXT, COL_TEXT_DIM};
use super::{ExportModalState, ExportMode};

pub fn show_export_modal(
    ui: &mut PixUi<'_>,
    shared_state: &SharedStudioState,
    modal: &mut ExportModalState,
) {
    if !modal.open {
        return;
    }

    ui.modal_blocking = false;
    ui.draw_dim_overlay();

    let mw = 264;
    let mh = 166;
    let mx = (ui.buf.width as i32 - mw) / 2;
    let my = (ui.buf.height as i32 - mh) / 2;
    let win = Rect::new(mx, my, mw, mh);

    ui.panel(win);
    let title_r = Rect::new(win.x + 2, win.y + 2, win.w - 4, 16);
    ui.titlebar(
        title_r,
        match modal.mode {
            ExportMode::Gif => "EXPORT GIF",
            ExportMode::Cursor => "EXPORT CURSOR",
            ExportMode::Tilemap => "EXPORT TILEMAP",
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

    let tab_w = (win.w - 16 - 16) / 5;
    let tabs: [(ExportMode, &str, &str, &str, &str); 5] = [
        (ExportMode::SingleFrame, "Frame", "Current frame as PNG", "sprite.png", "png"),
        (ExportMode::SpriteSheet, "Sheet", "All frames as a PNG sprite sheet", "spritesheet.png", "png"),
        (ExportMode::Gif, "GIF", "Animated GIF of all frames", "animation.gif", "gif"),
        (ExportMode::Cursor, "Cursor", "Windows .cur mouse cursor", "cursor.cur", "cur"),
        (ExportMode::Tilemap, "Map", "Tileset PNG + Tiled .tmj map (Godot, Unity, MonoGame)", "level.tmj", "tmj"),
    ];
    for (i, (mode, label, tip, default, ext)) in tabs.into_iter().enumerate() {
        if ui.button(
            Rect::new(left + (tab_w + 4) * i as i32, y, tab_w, 16),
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

    // Nearest-neighbor scale presets
    ui.buf
        .draw_text(left, y + (15 - GLYPH_H) / 2, "Scale:", COL_TEXT);
    let mut sx = left + 42;
    for preset in EXPORT_SCALE_PRESETS {
        let lbl = format!("{}x", preset);
        if ui.button(
            Rect::new(sx, y, 26, 15),
            &lbl,
            None,
            modal.scale == preset,
            true,
            Some("Nearest-neighbor integer scale"),
        ) {
            modal.scale = preset;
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
        ui.buf.draw_text(left, y + 3, &info, COL_TEXT_DIM);
        let r = Rect::new(left, y, win.w - 16, 15);
        if ui.hovered(r) {
            ui.set_tooltip(format!("Frame delay {}0 ms (set FPS in the timeline)
Exact colors up to 255; <50% alpha = transparent", gif_delay_cs(fps)));
        }
        y += 18;
    } else if modal.mode == ExportMode::Cursor {
        ui.buf
            .draw_text(left, y + (15 - GLYPH_H) / 2, "Hotspot x,y:", COL_TEXT);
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
            None => ui.buf.draw_text(left, y, "Hotspot must look like 3,4", COL_STATUS_WARN),
            Some((hx, hy)) if hx >= doc_w || hy >= doc_h => {
                ui.buf.draw_text(left, y, "Hotspot is outside the sprite", COL_STATUS_WARN)
            }
            Some(_) if out_w > 256 || out_h > 256 => {
                ui.buf.draw_text(left, y, "Over 256 px: lower the scale", COL_STATUS_WARN)
            }
            Some(_) => {
                let s = format!("Out: {}x{} .cur (F{}/{})", out_w, out_h, active_frame + 1, frame_count);
                ui.buf.draw_text(left, y, &s, COL_TEXT_DIM);
            }
        }
        y += 13;
    } else if modal.mode == ExportMode::Tilemap {
        ui.buf.draw_text(left, y + 3, "Writes level.tmj + level.png (tileset)", COL_TEXT_DIM);
        y += 18;
    } else if modal.mode == ExportMode::SingleFrame {
        let info = format!(
            "Out: {}x{} px (F{}/{})",
            doc_w.saturating_mul(modal.scale),
            doc_h.saturating_mul(modal.scale),
            active_frame + 1,
            frame_count
        );
        ui.buf.draw_text(left, y + 3, &info, COL_TEXT_DIM);
        y += 18;
    } else {
        ui.buf
            .draw_text(left, y + (15 - GLYPH_H) / 2, "Cols (blank=row):", COL_TEXT);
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
                    .draw_text(left, y, "Cols must be >= 1", COL_STATUS_WARN);
            }
            Some(cols) => {
                let rows = (frame_count as u32).div_ceil(cols);
                let sw = doc_w.checked_mul(modal.scale).and_then(|v| v.checked_mul(cols));
                let sh = doc_h.checked_mul(modal.scale).and_then(|v| v.checked_mul(rows));
                match (sw, sh) {
                    (Some(w), Some(h)) => {
                        let s = format!("Sheet: {}x{} ({}x{}, {}f)", w, h, cols, rows, frame_count);
                        ui.buf.draw_text(left, y, &s, COL_TEXT_DIM);
                    }
                    _ => {
                        ui.buf.draw_text(left, y, "Dimensions overflow", COL_STATUS_ERR);
                    }
                }
            }
        }
        y += 13;
    }

    ui.buf
        .draw_text(left, y + (15 - GLYPH_H) / 2, "Path:", COL_TEXT);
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
            ExportMode::Cursor => "cursor.cur",
            ExportMode::Tilemap => "level.tmj",
        };
        let (filter_name, ext) = match modal.mode {
            ExportMode::Gif => ("GIF Animation", "gif"),
            ExportMode::Cursor => ("Windows Cursor", "cur"),
            ExportMode::Tilemap => ("Tiled Map", "tmj"),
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
        match status {
            Ok(msg) => ui.buf.draw_text(left, y, msg, COL_STATUS_OK),
            Err(err) => ui.buf.draw_text(left, y, err, COL_STATUS_ERR),
        }
        ui.buf.set_clip(prev);
    }

    // Enter exports (when no other input is mid-edit), so the dialog works from the keyboard.
    let enter_export = ui.input.key_pressed(SimpleKey::Enter)
        && ui.focused_input.map_or(true, |f| f.starts_with("exp_"));
    let btn_y = win.bottom() - 22;
    let exp_w = measure_text("Export") + 22;
    let close_w = measure_text("Close") + 16;

    if ui.button(
        Rect::new(left, btn_y, exp_w, 16),
        "Export",
        Some(IconKind::Export),
        true,
        true,
        Some("Export (Enter)"),
    ) || enter_export {
        let raw_path = modal.path_input.trim();
        if raw_path.is_empty() {
            modal.status = Some(Err("Output path cannot be empty".to_string()));
        } else {
            let mut path = PathBuf::from(raw_path);
            if path.extension().is_none() {
                path.set_extension(match modal.mode {
                    ExportMode::Gif => "gif",
                    ExportMode::Cursor => "cur",
                    ExportMode::Tilemap => "tmj",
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
                        ExportMode::Cursor => match parse_hotspot(&modal.hotspot_input) {
                            Some(hot) => export_cur_file(&guard.doc, guard.doc.active_frame, modal.scale, hot, &path),
                            None => Err("Hotspot must look like x,y (e.g. 0,0)".to_string()),
                        },
                        ExportMode::Tilemap => crate::export::export_tilemap_files(&guard.doc, guard.doc.active_frame, modal.scale, &path).map(|_| ()),
                    };
                    modal.status = Some(match res {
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
    if p.is_empty() || p == "sprite.png" || p == "spritesheet.png" || p == "animation.gif" || p == "cursor.cur" {
        return default.to_string();
    }
    let mut pb = std::path::PathBuf::from(p);
    pb.set_extension(ext);
    pb.display().to_string()
}
