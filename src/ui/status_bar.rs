use crate::canvas::{SharedStudioState, ToolKind};

use super::font::{measure_text, GLYPH_H};
use super::pixui::{PixUi, Rect};
use super::skin::{COL_STATUS_OK, COL_STATUS_WARN, COL_TEXT, COL_TEXT_DIM};
use super::{tool_label, CanvasViewportState, McpStatus};

pub const CLAUDE_TIER_NOTICE: &str =
    "Claude Free tier supported via MCP · Pro plan recommended for multi-pass sprite generation";

pub fn show_status_bar(
    ui: &mut PixUi<'_>,
    rect: Rect,
    shared_state: &SharedStudioState,
    active_tool: ToolKind,
    viewport: &CanvasViewportState,
    mcp_status: &McpStatus,
    notice: Option<&Result<String, String>>,
) {
    ui.panel(rect);
    let prev_clip = ui.buf.clip_rect();
    ui.buf.set_clip(rect.inset(2));

    let (width, height, mode) = {
        let guard = shared_state.lock().expect("studio state lock");
        (guard.doc.width, guard.doc.height, guard.doc.color_mode)
    };

    let ty = rect.y + (rect.h - GLYPH_H) / 2;
    let mut x = rect.x + 6;

    let dims = format!("{}x{}", width, height);
    ui.buf.draw_text(x, ty, &dims, COL_TEXT);
    x += measure_text(&dims) + 6;
    ui.separator_v(x, rect.y + 3, rect.h - 6);
    x += 6;

    ui.buf.draw_text(x, ty, mode.label(), COL_TEXT_DIM);
    x += measure_text(mode.label()) + 6;
    ui.separator_v(x, rect.y + 3, rect.h - 6);
    x += 6;

    let pos = match viewport.hovered_pixel {
        Some((px, py)) => format!("({},{})", px, py),
        None => "(-,-)".to_string(),
    };
    ui.buf.draw_text(x, ty, &pos, COL_TEXT);
    x += measure_text(&pos) + 6;
    ui.separator_v(x, rect.y + 3, rect.h - 6);
    x += 6;

    let tool_str = tool_label(active_tool);
    ui.buf.draw_text(x, ty, tool_str, COL_TEXT);
    x += measure_text(tool_str) + 6;
    ui.separator_v(x, rect.y + 3, rect.h - 6);
    x += 6;

    let zoom_str = format!("{}%", (viewport.zoom * 100.0).round() as i32);
    ui.buf.draw_text(x, ty, &zoom_str, COL_TEXT);
    x += measure_text(&zoom_str) + 6;
    ui.separator_v(x, rect.y + 3, rect.h - 6);
    x += 6;

    match mcp_status {
        McpStatus::Listening(port) => {
            let s = format!("MCP :{}", port);
            ui.buf.draw_text(x, ty, &s, COL_STATUS_OK);
            let r = Rect::new(x, rect.y + 2, measure_text(&s), rect.h - 4);
            if ui.hovered(r) {
                ui.set_tooltip(format!("MCP HTTP/SSE: http://127.0.0.1:{}", port));
            }
            x += measure_text(&s) + 8;
        }
        McpStatus::Off => {
            let s = "MCP: Off";
            ui.buf.draw_text(x, ty, s, COL_TEXT_DIM);
            x += measure_text(s) + 8;
        }
        McpStatus::Unavailable(reason) => {
            let s = "MCP: Err";
            ui.buf.draw_text(x, ty, s, COL_STATUS_WARN);
            let r = Rect::new(x, rect.y + 2, measure_text(s), rect.h - 4);
            if ui.hovered(r) {
                ui.set_tooltip(reason.clone());
            }
            x += measure_text(s) + 8;
        }
    }

    if let Some(n) = notice {
        let (t, c) = match n {
            Ok(m) => (m.as_str(), COL_STATUS_OK),
            Err(e) => (e.as_str(), super::skin::COL_STATUS_ERR),
        };
        let nx = (rect.right() - measure_text(t) - 6).max(x + 6);
        ui.buf.draw_text(nx, ty, t, c);
        ui.buf.set_clip(prev_clip);
        return;
    }

    // Right-aligned Claude Free/Pro tier notice (falls back to compact form on narrow widths)
    let notice_w = measure_text(CLAUDE_TIER_NOTICE);
    let right_x = rect.right() - notice_w - 6;
    if right_x >= x + 6 {
        ui.buf.draw_text(right_x, ty, CLAUDE_TIER_NOTICE, COL_TEXT_DIM);
    } else {
        let short = "Claude Free MCP · Pro recommended";
        let sw = measure_text(short);
        let sx = rect.right() - sw - 6;
        if sx >= x + 4 {
            ui.buf.draw_text(sx, ty, short, COL_TEXT_DIM);
            let r = Rect::new(sx, rect.y + 2, sw, rect.h - 4);
            if ui.hovered(r) {
                ui.set_tooltip(CLAUDE_TIER_NOTICE);
            }
        }
    }

    ui.buf.set_clip(prev_clip);
}
