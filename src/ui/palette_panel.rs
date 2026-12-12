use crate::canvas::SharedStudioState;

use super::menu_bar::MenuAction;
use super::pixui::{PixUi, Rect};
use super::skin::IconKind;

pub fn show_palette_panel(
    ui: &mut PixUi<'_>,
    rect: Rect,
    shared_state: &SharedStudioState,
    scroll_y: &mut i32,
) -> Option<MenuAction> {
    ui.panel(rect);
    let mut action = None;

    let (colors, primary) = {
        let guard = shared_state.lock().expect("studio state lock");
        (guard.doc.palette.colors.clone(), guard.primary_color)
    };

    ui.section_header(rect.x + 6, rect.y + 6, rect.w - 12, "PALETTE");

    let btn_y = rect.y + 17;
    let half_w = (rect.w - 14) / 2;
    if ui.button(
        Rect::new(rect.x + 5, btn_y, half_w, 15),
        "Add",
        Some(IconKind::Plus),
        false,
        true,
        Some("Add primary color"),
    ) {
        let mut guard = shared_state.lock().expect("studio state lock");
        let color = guard.primary_color;
        guard.apply_add_palette_color(color);
    }

    let selected_idx = colors.iter().position(|&c| c == primary);
    let can_remove = colors.len() > 1 && selected_idx.is_some();
    if ui.button(
        Rect::new(rect.x + 9 + half_w, btn_y, half_w, 15),
        "Del",
        None,
        false,
        can_remove,
        Some("Remove active color"),
    ) {
        if let Some(idx) = selected_idx {
            let mut guard = shared_state.lock().expect("studio state lock");
            let _ = guard.apply_remove_palette_color(idx);
        }
    }

    if ui.button(
        Rect::new(rect.x + 5, btn_y + 17, half_w, 15),
        "Load",
        None,
        false,
        true,
        Some("Load a palette (.gpl, .pal, .hex)"),
    ) {
        action = Some(MenuAction::LoadPalette);
    }
    if ui.button(
        Rect::new(rect.x + 9 + half_w, btn_y + 17, half_w, 15),
        "Save",
        None,
        false,
        true,
        Some("Save this palette (.gpl, .pal, .hex)"),
    ) {
        action = Some(MenuAction::SavePalette);
    }

    let well = Rect::new(rect.x + 5, btn_y + 36, rect.w - 10, rect.h - 59);
    ui.sunken(well);

    let inner = well.inset(3);
    let cols = 4i32;
    let gap = 2i32;
    let cell = ((inner.w - gap * (cols - 1)) / cols).max(10);
    let rows = ((colors.len() as i32) + cols - 1) / cols;
    let content_h = rows * (cell + gap);
    let max_scroll = (content_h - inner.h).max(0);

    if ui.hovered(well) && ui.input.scroll_y.abs() > 0.0 {
        *scroll_y = (*scroll_y - (ui.input.scroll_y * 12.0) as i32).clamp(0, max_scroll);
    }
    *scroll_y = (*scroll_y).clamp(0, max_scroll);

    let prev_clip = ui.buf.clip_rect();
    ui.buf.set_clip(inner.intersect(prev_clip));

    let mut select_primary = None;
    let mut select_secondary = None;
    let mut remove_idx = None;

    for (idx, &color) in colors.iter().enumerate() {
        let col = (idx as i32) % cols;
        let row = (idx as i32) / cols;
        let sx = inner.x + col * (cell + gap);
        let sy = inner.y + row * (cell + gap) - *scroll_y;
        let swatch_rect = Rect::new(sx, sy, cell, cell);
        if swatch_rect.bottom() < inner.y || swatch_rect.y > inner.bottom() {
            continue;
        }
        let is_active = color == primary;
        ui.draw_color_swatch(swatch_rect, color, is_active);

        if ui.hovered(swatch_rect) {
            ui.set_tooltip(format!("{}\nLMB: primary | Shift+LMB: secondary | RMB: del", color.to_hex()));
            if ui.input.left_pressed {
                if ui.input.shift {
                    select_secondary = Some(color);
                } else {
                    select_primary = Some(color);
                }
            } else if ui.input.right_pressed && colors.len() > 1 {
                remove_idx = Some(idx);
            }
        }
    }

    ui.buf.set_clip(prev_clip);

    if select_primary.is_some() || select_secondary.is_some() || remove_idx.is_some() {
        let mut guard = shared_state.lock().expect("studio state lock");
        if let Some(c) = select_primary {
            guard.primary_color = c;
        }
        if let Some(c) = select_secondary {
            guard.secondary_color = c;
        }
        if let Some(idx) = remove_idx {
            let _ = guard.apply_remove_palette_color(idx);
        }
    }
    action
}
