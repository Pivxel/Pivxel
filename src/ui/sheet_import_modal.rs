//! File > Import Sprite Sheet...: cut a PNG into frames by cell size (or
//! columns x rows), offset and padding, or by the frame rects in a JSON
//! (Aseprite / TexturePacker) next to it. Makes a new sprite.

use std::path::{Path, PathBuf};

use crate::canvas::CanvasDocument;
use crate::project;
use crate::sheet_import::{build_document, count_frames, find_sheet_json, parse_pair, GridSpec, SheetImage, SheetLayout};

use super::font::{measure_text, GLYPH_H};
use super::pixui::{PixUi, Rect, SimpleKey};
use super::skin::IconKind;

#[derive(Clone, Debug, Default)]
pub struct SheetImportModalState {
    pub open: bool,
    pub path: Option<PathBuf>,
    image: Option<SheetImage>,
    /// JSON found next to the PNG, and whether to use it.
    json: Option<(PathBuf, SheetLayout)>,
    pub use_json: bool,
    /// Split by columns x rows instead of by cell size.
    pub by_cells: bool,
    pub w_input: String,
    pub h_input: String,
    pub cols_input: String,
    pub rows_input: String,
    pub offset_input: String,
    pub padding_input: String,
    pub skip_empty: bool,
    pub status: Option<Result<String, String>>,
    /// (layout key, frames, empty frames) so the count isn't redone every frame.
    count_cache: Option<(String, usize, usize)>,
}

impl SheetImportModalState {
    /// Load the PNG (and any JSON beside it) and open the dialog.
    pub fn open_path(&mut self, path: &Path) -> Result<(), String> {
        let img = SheetImage::load(path)?;
        // Guess square cells along the shorter side (a strip), else the whole image.
        let side = img.width.min(img.height);
        let (cw, ch) = if img.width % side == 0 && img.height % side == 0 { (side, side) } else { (img.width, img.height) };
        self.w_input = cw.to_string();
        self.h_input = ch.to_string();
        self.cols_input = (img.width / cw).to_string();
        self.rows_input = (img.height / ch).to_string();
        self.offset_input = "0,0".into();
        self.padding_input = "0,0".into();
        self.json = find_sheet_json(path);
        self.use_json = self.json.is_some();
        self.by_cells = false;
        self.skip_empty = true;
        self.status = None;
        self.count_cache = None;
        self.image = Some(img);
        self.path = Some(path.to_path_buf());
        self.open = true;
        Ok(())
    }

    pub fn owns_input(id: &str) -> bool {
        id.starts_with("si_")
    }

    /// The layout the current inputs describe, or why there is none.
    fn layout(&self) -> Result<SheetLayout, String> {
        let img = self.image.as_ref().ok_or("No image loaded")?;
        if self.use_json {
            if let Some((_, l)) = &self.json {
                return Ok(l.clone());
            }
        }
        let offset = parse_pair(&self.offset_input).ok_or("Offset must look like 0,0")?;
        let pad = parse_pair(&self.padding_input).ok_or("Padding must look like 0,0")?;
        let spec = if self.by_cells {
            let n = |s: &str| s.trim().parse::<u32>().ok().filter(|&v| v >= 1);
            let (Some(c), Some(r)) = (n(&self.cols_input), n(&self.rows_input)) else {
                return Err("Columns and rows must be 1 or more".into());
            };
            GridSpec::from_cells(img.width, img.height, c, r, offset, pad).ok_or("That grid doesn't fit the image")?
        } else {
            let n = |s: &str| s.trim().parse::<u32>().ok().filter(|&v| v >= 1);
            let (Some(w), Some(h)) = (n(&self.w_input), n(&self.h_input)) else {
                return Err("Cell width and height must be 1 or more".into());
            };
            GridSpec { frame_w: w, frame_h: h, offset_x: offset.0, offset_y: offset.1, pad_x: pad.0, pad_y: pad.1 }
        };
        Ok(spec.layout(img.width, img.height))
    }
}

/// Draws the dialog; returns the new sprite and a message when Import is pressed.
pub fn show_sheet_import_modal(ui: &mut PixUi<'_>, modal: &mut SheetImportModalState) -> Option<(CanvasDocument, String)> {
    if !modal.open {
        return None;
    }
    ui.modal_blocking = false;
    ui.draw_dim_overlay();

    let mw = 270;
    let mh = 182;
    let win = Rect::new((ui.buf.width as i32 - mw) / 2, (ui.buf.height as i32 - mh) / 2, mw, mh);
    ui.panel(win);
    let title_r = Rect::new(win.x + 2, win.y + 2, win.w - 4, 16);
    ui.titlebar(title_r, "IMPORT SPRITE SHEET");
    let mut close = ui.button(Rect::new(title_r.right() - 15, title_r.y + 1, 14, 14), "", Some(IconKind::Close), false, true, Some("Close"));

    let th = ui.theme();
    let left = win.x + 8;
    let mut y = title_r.bottom() + 6;
    let (iw, ih) = modal.image.as_ref().map_or((0, 0), |i| (i.width, i.height));
    let name = project::display_name(modal.path.as_deref());
    ui.buf.draw_text(left, y, &format!("{}  {}x{} px", name, iw, ih), th.text_dim);
    y += GLYPH_H + 6;

    if let Some((jp, jl)) = &modal.json {
        let label = format!(
            "Use {} ({} frames{})",
            project::display_name(Some(jp)),
            jl.frames.len(),
            if jl.tags.is_empty() { String::new() } else { format!(", {} tags", jl.tags.len()) }
        );
        let r = Rect::new(left, y, win.w - 16, 13);
        ui.checkbox(r, &mut modal.use_json, &label);
        if ui.hovered(r) {
            ui.set_tooltip("Take frame rects, durations and tags from the sheet's JSON\n(Aseprite or TexturePacker, array or hash)".to_string());
        }
        y += 17;
    }

    let grid = !(modal.use_json && modal.json.is_some());
    if grid {
        let tab_w = (win.w - 16 - 4) / 2;
        for (i, (cells, label, tip)) in [(false, "Cell size", "Split by cell width x height"), (true, "Columns x Rows", "Split into this many columns and rows")]
            .into_iter()
            .enumerate()
        {
            if ui.button(Rect::new(left + (tab_w + 4) * i as i32, y, tab_w, 15), label, None, modal.by_cells == cells, true, Some(tip)) {
                modal.by_cells = cells;
            }
        }
        y += 20;
        let ty = |y: i32| y + (15 - GLYPH_H) / 2;
        if modal.by_cells {
            ui.buf.draw_text(left, ty(y), "Grid:", th.text);
            ui.text_input("si_cols", Rect::new(left + 54, y, 40, 15), &mut modal.cols_input, "cols", 4);
            ui.buf.draw_text(left + 98, ty(y), "x", th.text_dim);
            ui.text_input("si_rows", Rect::new(left + 107, y, 40, 15), &mut modal.rows_input, "rows", 4);
        } else {
            ui.buf.draw_text(left, ty(y), "Cell:", th.text);
            ui.text_input("si_w", Rect::new(left + 54, y, 40, 15), &mut modal.w_input, "w", 4);
            ui.buf.draw_text(left + 98, ty(y), "x", th.text_dim);
            ui.text_input("si_h", Rect::new(left + 107, y, 40, 15), &mut modal.h_input, "h", 4);
        }
        y += 19;
        ui.buf.draw_text(left, ty(y), "Offset:", th.text);
        ui.text_input("si_off", Rect::new(left + 54, y, 50, 15), &mut modal.offset_input, "0,0", 9);
        ui.buf.draw_text(left + 114, ty(y), "Padding:", th.text);
        ui.text_input("si_pad", Rect::new(left + 168, y, 50, 15), &mut modal.padding_input, "0,0", 9);
        let r = Rect::new(left, y, win.w - 16, 15);
        if ui.hovered(r) {
            ui.set_tooltip("Offset: x,y of the first cell. Padding: x,y gap between cells.\nOne number sets both.".to_string());
        }
        y += 20;
    }

    ui.checkbox(Rect::new(left, y, win.w - 16, 13), &mut modal.skip_empty, "Skip fully transparent cells");
    y += 18;

    // Live frame count.
    let layout = modal.layout();
    let key = format!(
        "{} {} {} {} {} {} {} {} {}",
        modal.use_json, modal.by_cells, modal.w_input, modal.h_input, modal.cols_input, modal.rows_input, modal.offset_input, modal.padding_input, grid
    );
    let info = match &layout {
        Err(e) => Err(e.clone()),
        Ok(l) => {
            if modal.count_cache.as_ref().map_or(true, |(k, _, _)| *k != key) {
                let (n, empty) = modal.image.as_ref().map_or((0, 0), |img| count_frames(img, l));
                modal.count_cache = Some((key, n, empty));
                // Inputs changed: drop the error from a failed import.
                modal.status = None;
            }
            let (n, empty) = modal.count_cache.as_ref().map_or((0, 0), |(_, n, e)| (*n, *e));
            let (fw, fh) = crate::sheet_import::frame_size(l);
            if n == 0 {
                Err("No whole cells fit in the image".to_string())
            } else {
                let kept = if modal.skip_empty { n - empty } else { n };
                let mut s = format!("{} frame{} of {}x{}", kept, if kept == 1 { "" } else { "s" }, fw, fh);
                if empty > 0 {
                    let what = if modal.skip_empty { "empty skipped" } else { "empty" };
                    s.push_str(&format!(" ({} {})", empty, what));
                }
                Ok(s)
            }
        }
    };
    let prev = ui.buf.clip_rect();
    ui.buf.set_clip(win.inset(6));
    match (&modal.status, &info) {
        (Some(Err(e)), _) => ui.buf.draw_text(left, y, e, th.status_err),
        (_, Ok(s)) => ui.buf.draw_text(left, y, s, th.text),
        (_, Err(e)) => ui.buf.draw_text(left, y, e, th.status_warn),
    }
    ui.buf.set_clip(prev);

    let btn_y = win.bottom() - 22;
    let imp_w = measure_text("Import") + 16;
    let cancel_w = measure_text("Cancel") + 16;
    let enter = ui.input.key_pressed(SimpleKey::Enter) && ui.focused_input.map_or(true, SheetImportModalState::owns_input);
    let mut result = None;
    if ui.button(Rect::new(left, btn_y, imp_w, 16), "Import", None, true, info.is_ok(), Some("Make a new sprite with one frame per cell (Enter)"))
        || (enter && info.is_ok())
    {
        let built = match (&layout, &modal.image) {
            (Ok(l), Some(img)) => build_document(img, l, modal.skip_empty),
            _ => Err("Nothing to import".to_string()),
        };
        match built {
            Ok((doc, report)) => {
                result = Some((doc, format!("Imported {}: {}", name, report.summary())));
                close = true;
            }
            Err(e) => modal.status = Some(Err(e)),
        }
    }
    if ui.button(Rect::new(left + imp_w + 6, btn_y, cancel_w, 16), "Cancel", None, false, true, None) {
        close = true;
    }
    if close {
        if ui.focused_input.is_some_and(SheetImportModalState::owns_input) {
            *ui.focused_input = None;
        }
        modal.open = false;
        modal.image = None;
        modal.count_cache = None;
    }
    result
}
