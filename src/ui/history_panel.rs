//! Floating undo history list (View > Undo History). Click a step to jump
//! the sprite back or forward to it.

use crate::canvas::{SharedStudioState, MAX_HISTORY};

use super::font::GLYPH_H;
use super::pixui::{PixUi, Rect};
use super::skin::IconKind;

const PANEL_W: i32 = 124;
const PANEL_H: i32 = 148;
const MARGIN: i32 = 6;
const ROW_H: i32 = 11;

#[derive(Clone, Debug, Default)]
pub struct HistoryPanelState {
    pub open: bool,
    scroll: i32,
    /// (current step, total steps) last shown; the list scrolls to the
    /// current step when this changes.
    seen: Option<(usize, usize)>,
}

impl HistoryPanelState {
    /// Anchored to the top-left corner of the canvas viewport; the preview
    /// panels use the right side.
    pub fn panel_rect(canvas_rect: Rect) -> Rect {
        let w = PANEL_W.min((canvas_rect.w - MARGIN * 2).max(90));
        let h = PANEL_H.min((canvas_rect.h - MARGIN * 2).max(60));
        Rect::new(canvas_rect.x + MARGIN, canvas_rect.y + MARGIN, w, h)
    }

    pub fn blocks_canvas(&self, canvas_rect: Rect, mouse_x: i32, mouse_y: i32) -> bool {
        self.open && Self::panel_rect(canvas_rect).contains(mouse_x, mouse_y)
    }
}

/// Returns the number of steps that should be applied when a row was clicked.
pub fn show_history_panel(
    ui: &mut PixUi<'_>,
    canvas_rect: Rect,
    shared_state: &SharedStudioState,
    st: &mut HistoryPanelState,
) -> Option<usize> {
    if !st.open {
        st.seen = None;
        return None;
    }

    let win = HistoryPanelState::panel_rect(canvas_rect);
    ui.panel(win);
    let title_r = Rect::new(win.x + 2, win.y + 2, win.w - 4, 15);
    ui.titlebar(title_r, "HISTORY");
    if ui.button(
        Rect::new(title_r.right() - 14, title_r.y + 1, 13, 13),
        "",
        Some(IconKind::Close),
        false,
        true,
        Some("Close Undo History"),
    ) {
        st.open = false;
        return None;
    }

    let (current, labels) = {
        let mut g = shared_state.lock().expect("studio state lock");
        (g.history.undo_len(), g.history_labels())
    };

    let well = Rect::new(win.x + 4, title_r.bottom() + 3, win.w - 8, win.bottom() - title_r.bottom() - 7);
    ui.sunken(well);
    let inner = well.inset(2);

    // Row 0 is the state before the oldest step.
    let rows = labels.len() as i32 + 1;
    let max_scroll = (rows * ROW_H - inner.h).max(0);
    if st.seen != Some((current, labels.len())) {
        st.seen = Some((current, labels.len()));
        let row_y = current as i32 * ROW_H;
        st.scroll = st.scroll.clamp((row_y + ROW_H - inner.h).max(0), row_y);
    }
    if ui.hovered(well) && ui.input.scroll_y.abs() > 0.0 {
        st.scroll -= (ui.input.scroll_y * 12.0) as i32;
    }
    st.scroll = st.scroll.clamp(0, max_scroll);

    let th = ui.theme();
    let prev_clip = ui.buf.clip_rect();
    ui.buf.set_clip(inner.intersect(prev_clip));
    let mut clicked = None;
    for i in 0..rows {
        let row = Rect::new(inner.x, inner.y + i * ROW_H - st.scroll, inner.w, ROW_H);
        if row.bottom() <= inner.y || row.y >= inner.bottom() {
            continue;
        }
        let step = i as usize;
        let text = if step > 0 {
            labels[step - 1].as_str()
        } else if labels.len() >= MAX_HISTORY {
            "Oldest kept"
        } else {
            "Start"
        };
        let hovered = ui.hovered(row);
        if step == current {
            ui.buf.stroke_rect(row, th.accent);
        } else if hovered {
            ui.buf.stroke_rect(row, th.text_dim);
        }
        let color = if step <= current { th.text } else { th.text_dim };
        ui.buf.draw_text(row.x + 4, row.y + (ROW_H - GLYPH_H) / 2, text, color);
        if hovered && ui.input.left_pressed && step != current {
            clicked = Some(step);
        }
    }
    ui.buf.set_clip(prev_clip);
    clicked
}
