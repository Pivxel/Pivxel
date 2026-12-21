//! Opt-in installer for the CUDA libraries used by Turbo 2.

use super::font::{measure_text, GLYPH_H};
use super::pixui::{PixUi, Rect};
use super::skin::IconKind;

fn fit_text(text: &str, width: i32) -> String {
    let mut fitted = text.to_string();
    while !fitted.is_empty() && measure_text(&fitted) > width {
        fitted.pop();
    }
    if fitted != text && width >= measure_text("…") {
        while !fitted.is_empty() && measure_text(&format!("{fitted}…")) > width {
            fitted.pop();
        }
        fitted.push('…');
    }
    fitted
}

#[derive(Clone, Debug, Default)]
pub struct GpuSetupModalState {
    pub open: bool,
    pub downloading: bool,
    pub progress: u8,
    pub error: Option<String>,
}

pub enum GpuSetupAction {
    Download,
    Cancel,
}

pub fn show_gpu_setup_modal(ui: &mut PixUi<'_>, state: &mut GpuSetupModalState) -> Option<GpuSetupAction> {
    if !state.open { return None; }
    ui.draw_dim_overlay();
    let mw = 292;
    let mh = 116;
    let win = Rect::new((ui.buf.width as i32 - mw) / 2, (ui.buf.height as i32 - mh) / 2, mw, mh);
    ui.panel(win);
    let title = Rect::new(win.x + 2, win.y + 2, win.w - 4, 16);
    ui.titlebar(title, "SET UP TURBO 2 GPU");
    if !state.downloading && ui.button(Rect::new(title.right() - 15, title.y + 1, 14, 14), "", Some(IconKind::Close), false, true, Some("Close")) {
        state.open = false;
        return Some(GpuSetupAction::Cancel);
    }
    let left = win.x + 8;
    let th = ui.theme();
    let mut y = title.bottom() + 6;
    ui.buf.draw_text(left, y, "Download NVIDIA CUDA 12 + cuDNN 9 files", th.text);
    y += GLYPH_H + 4;
    ui.buf.draw_text(left, y, "About 1.7 GB download; 2.7 GB disk space", th.text_dim);
    y += GLYPH_H + 5;
    if state.downloading {
        ui.buf.draw_text(left, y, &format!("Downloading and checking files... {}%", state.progress), th.accent);
    } else if let Some(error) = &state.error {
        ui.buf.draw_text(left, y, &fit_text(error, win.w - 16), th.status_err);
    }
    let btn_y = win.bottom() - 22;
    if state.downloading {
        return None;
    }
    let download_w = measure_text("Download GPU files") + 18;
    let cancel_w = measure_text("Not now") + 16;
    if ui.button(Rect::new(left, btn_y, download_w, 16), "Download GPU files", None, true, true, None) {
        state.downloading = true;
        state.progress = 0;
        state.error = None;
        return Some(GpuSetupAction::Download);
    }
    if ui.button(Rect::new(left + download_w + 6, btn_y, cancel_w, 16), "Not now", None, false, true, None) {
        state.open = false;
        return Some(GpuSetupAction::Cancel);
    }
    None
}
