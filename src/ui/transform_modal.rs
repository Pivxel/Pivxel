//! Transform > Rotate / Scale...: free rotation by an angle and scaling to an
//! exact size, applied to the selection (or the whole layer).

use crate::canvas::{SharedStudioState, ToolController, Transform};

use super::font::GLYPH_H;
use super::pixui::{PixUi, Rect};
use super::skin::{IconKind, COL_STATUS_ERR, COL_STATUS_OK, COL_TEXT, COL_TEXT_DIM};

#[derive(Clone, Debug)]
pub struct TransformModalState {
    pub open: bool,
    pub angle_input: String,
    pub width_input: String,
    pub height_input: String,
    pub status: Option<Result<String, String>>,
}

impl Default for TransformModalState {
    fn default() -> Self {
        Self {
            open: false,
            angle_input: "45".to_string(),
            width_input: String::new(),
            height_input: String::new(),
            status: None,
        }
    }
}

impl TransformModalState {
    /// Open the dialog with the size boxes showing the current selection.
    pub fn open_for(&mut self, w: u32, h: u32) {
        self.width_input = w.to_string();
        self.height_input = h.to_string();
        self.status = None;
        self.open = true;
    }
}

pub fn show_transform_modal(
    ui: &mut PixUi<'_>,
    shared_state: &SharedStudioState,
    tool_ctrl: &mut ToolController,
    modal: &mut TransformModalState,
) {
    if !modal.open {
        return;
    }
    ui.modal_blocking = false;
    ui.draw_dim_overlay();

    let mw = 236;
    let mh = 130;
    let win = Rect::new((ui.buf.width as i32 - mw) / 2, (ui.buf.height as i32 - mh) / 2, mw, mh);
    ui.panel(win);
    let title_r = Rect::new(win.x + 2, win.y + 2, win.w - 4, 16);
    ui.titlebar(title_r, "ROTATE / SCALE");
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

    let (target, can_edit) = {
        let g = shared_state.lock().expect("studio state lock");
        let target = match g.selection {
            Some(s) => format!("Selection {}x{}", s.w, s.h),
            None => format!("Whole layer {}x{}", g.doc.width, g.doc.height),
        };
        (target, !g.doc.is_tile_layer() && !g.doc.active_layer_ref().locked)
    };

    let left = win.x + 8;
    let mut y = title_r.bottom() + 7;
    ui.buf.draw_text(left, y, &target, COL_TEXT_DIM);
    y += GLYPH_H + 7;

    // Rotate
    ui.buf.draw_text(left, y + (15 - GLYPH_H) / 2, "Angle:", COL_TEXT);
    ui.text_input("tf_angle", Rect::new(left + 42, y, 48, 15), &mut modal.angle_input, "45", 7);
    ui.buf.draw_text(left + 93, y + (15 - GLYPH_H) / 2, "deg", COL_TEXT_DIM);
    let angle = modal.angle_input.trim().parse::<f32>().ok().filter(|a| a.is_finite());
    if ui.button(
        Rect::new(win.right() - 8 - 70, y, 70, 15),
        "Rotate",
        None,
        false,
        can_edit && angle.is_some(),
        Some("Rotate clockwise (negative = counter-clockwise). Keeps edges crisp and adds no new colors."),
    ) {
        if let Some(a) = angle {
            run(shared_state, tool_ctrl, modal, Transform::Rotate(a));
        }
    }
    y += 22;

    // Scale
    ui.buf.draw_text(left, y + (15 - GLYPH_H) / 2, "Size:", COL_TEXT);
    ui.text_input("tf_w", Rect::new(left + 42, y, 40, 15), &mut modal.width_input, "w", 5);
    ui.buf.draw_text(left + 86, y + (15 - GLYPH_H) / 2, "x", COL_TEXT_DIM);
    ui.text_input("tf_h", Rect::new(left + 95, y, 40, 15), &mut modal.height_input, "h", 5);
    let size = match (modal.width_input.trim().parse::<u32>(), modal.height_input.trim().parse::<u32>()) {
        (Ok(w), Ok(h)) if w >= 1 && h >= 1 => Some((w, h)),
        _ => None,
    };
    if ui.button(
        Rect::new(win.right() - 8 - 70, y, 70, 15),
        "Scale",
        None,
        false,
        can_edit && size.is_some(),
        Some("Resize to exactly this many pixels (nearest-neighbor)"),
    ) {
        if let Some((w, h)) = size {
            run(shared_state, tool_ctrl, modal, Transform::ScaleTo(w, h));
        }
    }
    y += 24;

    match &modal.status {
        Some(Ok(msg)) => ui.buf.draw_text(left, y, msg, COL_STATUS_OK),
        Some(Err(msg)) => ui.buf.draw_text(left, y, msg, COL_STATUS_ERR),
        None if !can_edit => ui.buf.draw_text(left, y, "Pick a pixel layer that isn't locked", COL_STATUS_ERR),
        None => {}
    }
}

fn run(shared_state: &SharedStudioState, tool_ctrl: &mut ToolController, modal: &mut TransformModalState, op: Transform) {
    tool_ctrl.abort_stroke();
    let mut g = shared_state.lock().expect("studio state lock");
    modal.status = Some(match g.transform_selection(op) {
        Ok(0) => Ok("Nothing changed".to_string()),
        Ok(_) => {
            let size = g.selection.map(|s| format!(" (now {}x{})", s.w, s.h)).unwrap_or_default();
            Ok(format!("Done{}", size))
        }
        Err(e) => Err(e),
    });
}
