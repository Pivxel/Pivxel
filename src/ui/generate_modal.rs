//! Prompt dialog for PivAi Turbo 2 sprite generation.

use super::font::{measure_text, GLYPH_H};
use super::pixui::{PixUi, Rect, SimpleKey};
use super::skin::IconKind;

#[derive(Clone, Debug, Default)]
pub struct GenerateSpriteModalState {
    pub open: bool,
    pub prompt: String,
}

impl GenerateSpriteModalState {
    pub fn owns_input(id: &str) -> bool {
        id == "gen_prompt"
    }
}

pub fn show_generate_sprite_modal(
    ui: &mut PixUi<'_>,
    modal: &mut GenerateSpriteModalState,
) -> Option<String> {
    if !modal.open {
        return None;
    }
    ui.draw_dim_overlay();
    let mw = 260;
    let mh = 104;
    let win = Rect::new(
        (ui.buf.width as i32 - mw) / 2,
        (ui.buf.height as i32 - mh) / 2,
        mw,
        mh,
    );
    ui.panel(win);
    let title = Rect::new(win.x + 2, win.y + 2, win.w - 4, 16);
    ui.titlebar(title, "GENERATE SPRITE · TURBO 2");
    let mut close = ui.button(
        Rect::new(title.right() - 15, title.y + 1, 14, 14),
        "",
        Some(IconKind::Close),
        false,
        true,
        Some("Close"),
    );
    let left = win.x + 8;
    let th = ui.theme();
    let mut y = title.bottom() + 7;
    ui.buf
        .draw_text(left, y, "Describe a 16×16 sprite", th.text_dim);
    y += GLYPH_H + 5;
    let field = Rect::new(left, y, win.w - 16, 17);
    ui.text_input(
        "gen_prompt",
        field,
        &mut modal.prompt,
        "e.g. blue slime",
        120,
    );
    let btn_y = win.bottom() - 22;
    let generate_w = measure_text("Generate") + 18;
    let cancel_w = measure_text("Cancel") + 16;
    let enter = ui.input.key_pressed(SimpleKey::Enter)
        && ui
            .focused_input
            .map_or(true, GenerateSpriteModalState::owns_input);
    let ready = !modal.prompt.trim().is_empty();
    if ui.button(
        Rect::new(left, btn_y, generate_w, 16),
        "Generate",
        None,
        true,
        ready,
        Some("Generate one sprite (Enter)"),
    ) || (enter && ready)
    {
        let prompt = modal.prompt.trim().to_string();
        if ui
            .focused_input
            .is_some_and(GenerateSpriteModalState::owns_input)
        {
            *ui.focused_input = None;
        }
        modal.open = false;
        return Some(prompt);
    }
    if ui.button(
        Rect::new(left + generate_w + 6, btn_y, cancel_w, 16),
        "Cancel",
        None,
        false,
        true,
        None,
    ) {
        close = true;
    }
    if close {
        if ui
            .focused_input
            .is_some_and(GenerateSpriteModalState::owns_input)
        {
            *ui.focused_input = None;
        }
        modal.open = false;
    }
    None
}
