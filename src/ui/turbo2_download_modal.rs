//! First-run download dialog for the Turbo 2 release assets.

use super::font::{measure_text, GLYPH_H};
use super::pixui::{PixUi, Rect};
use super::skin::IconKind;

#[derive(Clone, Debug, Default)]
pub struct Turbo2DownloadModalState {
    pub open: bool,
    pub downloading: bool,
    pub progress: u8,
    pub error: Option<String>,
}

pub enum Turbo2DownloadAction {
    Download,
    Cancel,
}

pub fn show_turbo2_download_modal(
    ui: &mut PixUi<'_>,
    state: &mut Turbo2DownloadModalState,
) -> Option<Turbo2DownloadAction> {
    if !state.open { return None; }
    ui.draw_dim_overlay();
    let mw = 292;
    let mh = 116;
    let win = Rect::new((ui.buf.width as i32 - mw) / 2, (ui.buf.height as i32 - mh) / 2, mw, mh);
    ui.panel(win);
    let title = Rect::new(win.x + 2, win.y + 2, win.w - 4, 16);
    ui.titlebar(title, "DOWNLOAD TURBO 2");
    if !state.downloading && ui.button(Rect::new(title.right() - 15, title.y + 1, 14, 14), "", Some(IconKind::Close), false, true, Some("Close")) {
        state.open = false;
        return Some(Turbo2DownloadAction::Cancel);
    }
    let left = win.x + 8;
    let th = ui.theme();
    let mut y = title.bottom() + 6;
    ui.buf.draw_text(left, y, "Download Turbo 2 from the PivAi release", th.text);
    y += GLYPH_H + 4;
    ui.buf.draw_text(left, y, "About 138 MiB; stored locally after download", th.text_dim);
    y += GLYPH_H + 5;
    if state.downloading {
        ui.buf.draw_text(left, y, &format!("Downloading and verifying... {}%", state.progress), th.accent);
    } else if let Some(error) = &state.error {
        let mut line = error.clone();
        while measure_text(&line) > win.w - 16 && !line.is_empty() { line.pop(); }
        ui.buf.draw_text(left, y, &line, th.status_err);
    }
    if state.downloading { return None; }
    let btn_y = win.bottom() - 22;
    let download_w = measure_text("Download Turbo 2") + 18;
    let cancel_w = measure_text("Not now") + 16;
    if ui.button(Rect::new(left, btn_y, download_w, 16), "Download Turbo 2", None, true, true, None) {
        state.downloading = true;
        state.progress = 0;
        state.error = None;
        return Some(Turbo2DownloadAction::Download);
    }
    if ui.button(Rect::new(left + download_w + 6, btn_y, cancel_w, 16), "Not now", None, false, true, None) {
        state.open = false;
        return Some(Turbo2DownloadAction::Cancel);
    }
    None
}
