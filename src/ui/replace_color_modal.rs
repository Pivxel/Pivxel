//! Sprite > Replace Color...: swap one color for another (with a tolerance) on
//! the active layer or every layer, in the active frame or every frame.

use crate::canvas::draw::replace_color_scoped;
use crate::canvas::{parse_hex_color, RgbaColor, SharedStudioState, ToolController};

use super::font::GLYPH_H;
use super::pixui::{PixUi, Rect, SimpleKey};
use super::skin::IconKind;

#[derive(Clone, Debug, Default)]
pub struct ReplaceColorModalState {
    pub open: bool,
    pub from_hex: String,
    pub to_hex: String,
    /// Largest per-channel difference that still counts as a match (0 = exact).
    pub tolerance: u32,
    pub all_layers: bool,
    pub all_frames: bool,
    pub status: Option<Result<String, String>>,
}

impl ReplaceColorModalState {
    /// Open with "from" = primary and "to" = secondary color.
    pub fn open_with(&mut self, from: RgbaColor, to: RgbaColor) {
        self.from_hex = from.to_hex();
        self.to_hex = to.to_hex();
        self.status = None;
        self.open = true;
    }

    /// Text inputs this dialog owns (so the app can drop focus when it closes).
    pub fn owns_input(id: &str) -> bool {
        matches!(id, "rc_from" | "rc_to")
    }
}

pub fn show_replace_color_modal(
    ui: &mut PixUi<'_>,
    shared_state: &SharedStudioState,
    tool_ctrl: &mut ToolController,
    modal: &mut ReplaceColorModalState,
) {
    if !modal.open {
        return;
    }
    ui.modal_blocking = false;
    ui.draw_dim_overlay();

    let mw = 236;
    let mh = 158;
    let win = Rect::new((ui.buf.width as i32 - mw) / 2, (ui.buf.height as i32 - mh) / 2, mw, mh);
    ui.panel(win);
    let title_r = Rect::new(win.x + 2, win.y + 2, win.w - 4, 16);
    ui.titlebar(title_r, "REPLACE COLOR");
    if ui.button(
        Rect::new(title_r.right() - 15, title_r.y + 1, 14, 14),
        "",
        Some(IconKind::Close),
        false,
        true,
        Some("Close"),
    ) {
        close(ui, modal);
        return;
    }

    let (primary, secondary) = {
        let g = shared_state.lock().expect("studio state lock");
        (g.primary_color, g.secondary_color)
    };
    let th = ui.theme();
    let left = win.x + 8;
    let field_x = left + 58;
    let label_y = |y: i32| y + (15 - GLYPH_H) / 2;
    let mut y = title_r.bottom() + 7;

    // From / To rows: swatch, hex box, and buttons to take the primary or secondary color.
    for (label, id, is_from) in [("From:", "rc_from", true), ("To:", "rc_to", false)] {
        ui.buf.draw_text(left, label_y(y), label, th.text);
        let hex = if is_from { &mut modal.from_hex } else { &mut modal.to_hex };
        let parsed = parse_hex_color(hex.trim()).ok();
        ui.draw_color_swatch(Rect::new(field_x, y, 15, 15), parsed.unwrap_or(RgbaColor::TRANSPARENT), false);
        ui.text_input(id, Rect::new(field_x + 18, y, 64, 15), hex, "#000000", 9);
        let bx = field_x + 86;
        if ui.button(Rect::new(bx, y, 24, 15), "Pri", None, false, true, Some("Use the primary color")) {
            *hex = primary.to_hex();
        }
        if ui.button(Rect::new(bx + 26, y, 24, 15), "Sec", None, false, true, Some("Use the secondary color")) {
            *hex = secondary.to_hex();
        }
        y += 19;
    }

    ui.buf.draw_text(left, label_y(y), "Tolerance:", th.text);
    ui.slider_u32("rc_tolerance", Rect::new(field_x, y, 110, 15), &mut modal.tolerance, 0, 255);
    ui.buf.draw_text(field_x + 116, label_y(y), &modal.tolerance.to_string(), th.text_dim);
    y += 19;

    for (label, all, what) in [("Layers:", &mut modal.all_layers, "layer"), ("Frames:", &mut modal.all_frames, "frame")] {
        ui.buf.draw_text(left, label_y(y), label, th.text);
        let current_tip = format!("Only the active {}", what);
        let all_tip = format!("Every {} (locked and tilemap layers are skipped)", what);
        if ui.button(Rect::new(field_x, y, 50, 15), "Active", None, !*all, true, Some(&current_tip)) {
            *all = false;
        }
        if ui.button(Rect::new(field_x + 53, y, 50, 15), "All", None, *all, true, Some(&all_tip)) {
            *all = true;
        }
        y += 19;
    }
    let _ = y;

    let by = win.bottom() - 8 - 15;
    match &modal.status {
        Some(Ok(msg)) => ui.buf.draw_text(left, by - GLYPH_H - 5, msg, th.status_ok),
        Some(Err(msg)) => ui.buf.draw_text(left, by - GLYPH_H - 5, msg, th.status_err),
        None => {}
    }
    if ui.button(Rect::new(left, by, 50, 15), "Swap", None, false, true, Some("Swap From and To")) {
        std::mem::swap(&mut modal.from_hex, &mut modal.to_hex);
    }
    let apply = ui.button(Rect::new(win.right() - 8 - 64, by, 64, 15), "Replace", None, false, true, Some("Replace (Enter), one undo step"));
    if apply || ui.input.key_pressed(SimpleKey::Enter) {
        modal.status = Some(run(shared_state, tool_ctrl, modal));
    }
}

fn close(ui: &mut PixUi<'_>, modal: &mut ReplaceColorModalState) {
    if ui.focused_input.is_some_and(ReplaceColorModalState::owns_input) {
        *ui.focused_input = None;
    }
    modal.open = false;
}

fn run(shared_state: &SharedStudioState, tool_ctrl: &mut ToolController, modal: &ReplaceColorModalState) -> Result<String, String> {
    let from = parse_hex_color(modal.from_hex.trim()).map_err(|e| format!("From: {}", e))?;
    let to = parse_hex_color(modal.to_hex.trim()).map_err(|e| format!("To: {}", e))?;
    let tolerance = modal.tolerance.min(255) as u8;
    let (all_layers, all_frames) = (modal.all_layers, modal.all_frames);
    tool_ctrl.abort_stroke();
    let mut g = shared_state.lock().expect("studio state lock");
    if !all_layers {
        if g.doc.is_tile_layer() {
            return Err("Tilemap layers are recolored in their tiles".to_string());
        }
        if g.doc.active_layer_ref().locked {
            return Err("The active layer is locked".to_string());
        }
    }
    match g.apply_edit(|d| Ok(replace_color_scoped(d, from, to, tolerance, all_layers, all_frames)))? {
        0 => Ok("No matching pixels".to_string()),
        1 => Ok("Replaced 1 pixel".to_string()),
        n => Ok(format!("Replaced {} pixels", n)),
    }
}
