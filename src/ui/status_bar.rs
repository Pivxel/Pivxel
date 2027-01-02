use crate::canvas::{SharedStudioState, ToolKind};

use super::font::{measure_text, CHAR_ADVANCE, GLYPH_H};
use kiwiui::{KiwiUI, Rect};
use super::{tool_label, CanvasViewportState, McpStatus};

pub const CLAUDE_TIER_NOTICE: &str =
    "Claude Free tier supported via MCP · Pro plan recommended for multi-pass sprite generation";

/// Width a notice always gets at the end of the bar, over the sprite data if needed.
const NOTICE_ROOM: i32 = 160;

/// Breaks `text` into lines of `cols` characters, as tooltips don't wrap, and says
/// how many lines are left out after `rows`.
fn wrap_tooltip(text: &str, cols: usize, rows: usize) -> String {
    let (cols, rows) = (cols.max(1), rows.max(1));
    let mut lines: Vec<String> = Vec::new();
    for line in text.lines() {
        let chars: Vec<char> = line.chars().collect();
        let mut rest = chars.as_slice();
        while rest.len() > cols {
            let cut = rest[..=cols].iter().rposition(|c| *c == ' ').filter(|&i| i > 0).unwrap_or(cols);
            lines.push(rest[..cut].iter().collect());
            rest = &rest[cut..];
            if rest[0] == ' ' {
                rest = &rest[1..];
            }
        }
        lines.push(rest.iter().collect());
    }
    if lines.len() > rows {
        let hidden = lines.len() - (rows - 1);
        lines.truncate(rows - 1);
        lines.push(format!("... and {} more lines", hidden));
    }
    lines.join("\n")
}

pub fn show_status_bar(
    ui: &mut KiwiUI<'_>,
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

    let (width, height, mode, frame, frames, layer) = {
        let guard = shared_state.lock().expect("studio state lock");
        (
            guard.doc.width,
            guard.doc.height,
            guard.doc.color_mode,
            guard.doc.active_frame,
            guard.doc.frames.len(),
            guard.doc.active_layer_ref().name.clone(),
        )
    };
    let tile_pos = viewport.hovered_pixel.and_then(|(px, py)| {
        let g = shared_state.lock().expect("studio state lock");
        g.doc.tile_at(px, py)
    });

    let th = ui.theme();
    let ty = rect.y + (rect.h - GLYPH_H) / 2;
    let mut x = rect.x + 6;

    let dims = format!("{}x{}", width, height);
    ui.buf.draw_text(x, ty, &dims, th.text);
    x += measure_text(&dims) + 6;
    ui.separator_v(x, rect.y + 3, rect.h - 6);
    x += 6;

    ui.buf.draw_text(x, ty, mode.label(), th.text_dim);
    x += measure_text(mode.label()) + 6;
    ui.separator_v(x, rect.y + 3, rect.h - 6);
    x += 6;

    let pos = match (tile_pos, viewport.hovered_pixel) {
        (Some((c, r, 0)), _) => format!("Cell {},{} empty", c, r),
        (Some((c, r, id)), _) => format!("Cell {},{} tile {}", c, r, id),
        (None, hp) => match hp {
        Some((px, py)) => format!("({},{})", px, py),
        None => "(-,-)".to_string(),
        },
    };
    ui.buf.draw_text(x, ty, &pos, th.text);
    x += measure_text(&pos) + 6;
    ui.separator_v(x, rect.y + 3, rect.h - 6);
    x += 6;

    let frame_str = format!("Frame {}/{}", frame + 1, frames);
    ui.buf.draw_text(x, ty, &frame_str, th.text);
    x += measure_text(&frame_str) + 6;
    ui.separator_v(x, rect.y + 3, rect.h - 6);
    x += 6;

    ui.buf.draw_text(x, ty, &layer, th.text);
    x += measure_text(&layer) + 6;
    ui.separator_v(x, rect.y + 3, rect.h - 6);
    x += 6;

    let tool_str = tool_label(active_tool);
    ui.buf.draw_text(x, ty, tool_str, th.text);
    x += measure_text(tool_str) + 6;
    ui.separator_v(x, rect.y + 3, rect.h - 6);
    x += 6;

    let zoom_str = format!("{}%", (viewport.zoom * 100.0).round() as i32);
    ui.buf.draw_text(x, ty, &zoom_str, th.text);
    x += measure_text(&zoom_str) + 6;
    ui.separator_v(x, rect.y + 3, rect.h - 6);
    x += 6;

    match mcp_status {
        McpStatus::Listening(port) => {
            let s = format!("MCP :{}", port);
            ui.buf.draw_text(x, ty, &s, th.status_ok);
            let r = Rect::new(x, rect.y + 2, measure_text(&s), rect.h - 4);
            if ui.hovered(r) {
                ui.set_tooltip(format!("MCP HTTP/SSE: http://127.0.0.1:{}
{}", port, CLAUDE_TIER_NOTICE));
            }
            x += measure_text(&s) + 8;
        }
        McpStatus::Off => {
            let s = "MCP: Off";
            ui.buf.draw_text(x, ty, s, th.text_dim);
            x += measure_text(s) + 8;
        }
        McpStatus::Unavailable(reason) => {
            let s = "MCP: Err";
            ui.buf.draw_text(x, ty, s, th.status_warn);
            let r = Rect::new(x, rect.y + 2, measure_text(s), rect.h - 4);
            if ui.hovered(r) {
                ui.set_tooltip(reason.clone());
            }
            x += measure_text(s) + 8;
        }
    }

    if let Some(n) = notice {
        let (t, c) = match n {
            Ok(m) => (m.as_str(), th.status_ok),
            Err(e) => (e.as_str(), th.status_err),
        };
        let nx = (rect.right() - measure_text(t) - 6).max((x + 6).min(rect.right() - NOTICE_ROOM));
        if nx < x + 6 {
            // Paint the bar again over the data under the notice, and drop its tooltip.
            ui.buf.set_clip(Rect::new(nx - 6, rect.y, rect.right() - nx + 6, rect.h).intersect(rect.inset(2)));
            ui.panel(rect);
            if ui.hovered(rect) {
                ui.tooltip = None;
            }
        }
        ui.buf.draw_text(nx, ty, t, c);
        let cut_off = nx + measure_text(t) + 6 > rect.right();
        if cut_off && ui.hovered(Rect::new(nx, rect.y + 2, rect.right() - nx, rect.h - 4)) {
            // The room `draw_tooltip` has between its border and the screen edges.
            let cols = (ui.buf.width as i32 - 11) / CHAR_ADVANCE;
            let rows = (ui.buf.height as i32 - 10) / (GLYPH_H + 2);
            ui.set_tooltip(wrap_tooltip(t, cols.max(1) as usize, rows.max(1) as usize));
        }
        ui.buf.set_clip(prev_clip);
        return;
    }

    // Right side: keyboard hints.
    let hint = "Ctrl+N new  Ctrl+O open  Ctrl+S save  Ctrl+E export  Alt+click pick";
    let hx = rect.right() - measure_text(hint) - 6;
    if hx >= x + 6 {
        ui.buf.draw_text(hx, ty, hint, th.text_dim);
    }

    ui.buf.set_clip(prev_clip);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::StudioState;
    use crate::ui::skin::SkinAtlas;
    use kiwiui::{InputState, PixelBuffer};

    /// The tooltip with the mouse over the end of the bar, and the pixels of its last 160 columns.
    fn bar(notice: &str, width: i32, height: i32, layer: &str) -> (Option<String>, Vec<u8>) {
        let state = StudioState::new_shared();
        state.lock().unwrap().doc.active_layer_mut().name = layer.to_string();
        let mut buf = PixelBuffer::new(width as u32, height as u32);
        let mut ui = KiwiUI {
            buf: &mut buf,
            skin: &SkinAtlas::new(),
            input: &InputState { mouse_x: width - 20, mouse_y: height - 8, ..Default::default() },
            focused_input: &mut None,
            active_slider: &mut None,
            tooltip: None,
            modal_blocking: false,
            start_time: std::time::Instant::now(),
            text: &mut kiwiui::TextEditState::default(),
        };
        show_status_bar(
            &mut ui,
            Rect::new(0, height - 16, width, 16),
            &state,
            ToolKind::Pencil,
            &CanvasViewportState::default(),
            &McpStatus::Listening(3000),
            Some(&Ok(notice.to_string())),
        );
        let tip = ui.tooltip.take().map(|(_, _, text)| text);
        let rows = buf.pixels.chunks_exact(width as usize * 4).skip(height as usize - 16);
        let end = rows.flat_map(|row| row[row.len() - 160 * 4..].to_vec()).collect();
        (tip, end)
    }

    fn tooltip(notice: &str, width: i32, height: i32, layer: &str) -> Option<String> {
        bar(notice, width, height, layer).0
    }

    #[test]
    fn a_cut_off_notice_shows_whole_in_a_tooltip() {
        assert_eq!(tooltip("Saved a.pvx", 640, 400, "Layer 1"), None);
        let long = format!("Opened a.pxo (not imported: {})", "effects of layer 'Body', ".repeat(20));
        let tip = tooltip(&long, 640, 400, "Layer 1").unwrap();
        assert_eq!(tip.replace('\n', " "), long);
        assert!(tip.lines().all(|l| measure_text(l) + 8 <= 636), "{tip}");
        // More than a screen: the rest is counted, not dropped in silence.
        let tip = tooltip(&"word ".repeat(5000), 640, 400, "Layer 1").unwrap();
        assert!(tip.lines().count() as i32 * (GLYPH_H + 2) + 6 <= 396);
        assert!(tip.ends_with("more lines"), "{tip}");
    }

    #[test]
    fn a_notice_shows_over_data_that_fills_the_bar() {
        let long_name = "A layer name that fills the bar ".repeat(4);
        let long = format!("Opened a.pxo (not imported or changed: {})", "effects of layer 'Body', ".repeat(5));
        for (w, h, layer) in [(320, 210, "Layer 1"), (600, 380, long_name.as_str())] {
            let (tip, end) = bar(&long, w, h, layer);
            assert_eq!(tip.expect("a tooltip").replace('\n', " "), long, "{w}x{h}");
            // Nothing of the data is left under the notice.
            assert!(end == bar(&long, w, h, &long_name.repeat(2)).1, "{w}x{h}");
            // A short notice shows whole, so it has no tooltip.
            let (tip, saved) = bar("Saved a.pvx", w, h, layer);
            assert_eq!(tip, None, "{w}x{h}");
            assert!(saved != bar("Moved a.pvx", w, h, layer).1, "{w}x{h}");
        }
        // Wherever the MCP address falls, its tooltip doesn't show through the notice.
        for n in 1..60 {
            assert_eq!(tooltip("Saved a.pvx", 640, 400, &"x".repeat(n)), None, "{n}");
        }
    }

    #[test]
    fn tooltips_wrap_at_spaces_or_inside_long_words() {
        assert_eq!(wrap_tooltip("ab cd efghijk", 5, 9), "ab cd\nefghi\njk");
        assert_eq!(wrap_tooltip("a\nb\nc", 5, 2), "a\n... and 2 more lines");
    }
}
