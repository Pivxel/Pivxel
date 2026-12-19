//! "What's New" newspaper, shown each time a new sprite is created.
//! For a new release, edit the constants below.

use crate::canvas::RgbaColor;

use super::font::{draw_text_into, measure_text, GLYPH_H};
use super::pixui::{PixUi, Rect, SimpleKey};
use super::skin::IconKind;

const MASTHEAD: &str = "THE PIVXEL PRESS";
const ISSUE: &str = "Issue No. 1";
const VERSION: &str = "Version 1.0";
const HEADLINE: &str = "PIVXEL TURNS 1.0";
const SUBHEAD: &str = "Now at home on Linux";
/// One story per column: title, text.
const STORIES: [(&str, &str); 2] = [
    (
        "Linux comes first",
        "Linux is now the long-term support platform. Windows still gets updates and bug fixes, but new features may come later or not at all.",
    ),
    (
        "One save format",
        "Projects now save as small .pvx files. Old .pivxel projects still open, and saving one makes a .pvx copy.",
    ),
];

const PAPER: RgbaColor = RgbaColor::new(240, 232, 212, 255);
const INK: RgbaColor = RgbaColor::new(38, 32, 30, 255);
const FADED_INK: RgbaColor = RgbaColor::new(112, 100, 88, 255);

const WIN_W: i32 = 324;
const WIN_H: i32 = 244;
const LINE_H: i32 = GLYPH_H + 3;
const COLUMN_GAP: i32 = 13;

#[derive(Clone, Debug, Default)]
pub struct WhatsNewState {
    pub open: bool,
}

/// Break text into lines at most `width` pixels wide.
fn wrap(text: &str, width: i32) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for word in text.split_whitespace() {
        match lines.last_mut() {
            Some(line) if measure_text(line) + measure_text(" ") + measure_text(word) + 2 <= width => {
                line.push(' ');
                line.push_str(word);
            }
            _ => lines.push(word.to_string()),
        }
    }
    lines
}

fn centered(ui: &mut PixUi<'_>, area: Rect, y: i32, text: &str, scale: i32, color: RgbaColor) {
    let x = area.x + (area.w - measure_text(text) * scale) / 2;
    draw_text_into(0, 0, text, color, |px, py, c| {
        ui.buf.fill_rect(Rect::new(x + px * scale, y + py * scale, scale, scale), c);
    });
}

pub fn show_whats_new(ui: &mut PixUi<'_>, state: &mut WhatsNewState) {
    if !state.open {
        return;
    }
    ui.modal_blocking = false;
    ui.draw_dim_overlay();

    let win = Rect::new((ui.buf.width as i32 - WIN_W) / 2, (ui.buf.height as i32 - WIN_H) / 2, WIN_W, WIN_H);
    ui.panel(win);
    let title_r = Rect::new(win.x + 2, win.y + 2, win.w - 4, 16);
    ui.titlebar(title_r, "WHAT'S NEW");
    let close = ui.button(
        Rect::new(title_r.right() - 15, title_r.y + 1, 14, 14),
        "",
        Some(IconKind::Close),
        false,
        true,
        Some("Close"),
    );

    let paper = Rect::new(win.x + 6, title_r.bottom() + 4, win.w - 12, win.h - 50);
    ui.buf.fill_rect(paper, PAPER);
    ui.buf.stroke_rect(paper, INK);
    let page = paper.inset(8);

    let mut y = page.y;
    centered(ui, page, y, MASTHEAD, 3, INK);
    y += GLYPH_H * 3 + 5;
    ui.buf.fill_rect(Rect::new(page.x, y, page.w, 1), INK);
    y += 4;
    ui.buf.draw_text(page.x, y, ISSUE, FADED_INK);
    ui.buf.draw_text(page.right() - measure_text(VERSION), y, VERSION, FADED_INK);
    y += GLYPH_H + 3;
    ui.buf.fill_rect(Rect::new(page.x, y, page.w, 1), INK);
    y += 8;
    centered(ui, page, y, HEADLINE, 2, INK);
    y += GLYPH_H * 2 + 5;
    centered(ui, page, y, SUBHEAD, 1, FADED_INK);
    y += GLYPH_H + 8;

    let col_w = (page.w - COLUMN_GAP) / 2;
    for (i, (title, text)) in STORIES.iter().enumerate() {
        let x = page.x + i as i32 * (col_w + COLUMN_GAP);
        ui.buf.draw_text(x, y, title, INK);
        ui.buf.fill_rect(Rect::new(x, y + GLYPH_H + 2, measure_text(title), 1), INK);
        for (n, line) in wrap(text, col_w).iter().enumerate() {
            ui.buf.draw_text(x, y + GLYPH_H + 7 + n as i32 * LINE_H, line, INK);
        }
    }
    ui.buf.fill_rect(Rect::new(page.x + col_w + COLUMN_GAP / 2, y, 1, page.bottom() - y), FADED_INK);

    let ok = ui.button(Rect::new(win.right() - 8 - 60, win.bottom() - 22, 60, 16), "Close", None, true, true, None);
    if close || ok || ui.input.key_pressed(SimpleKey::Enter) {
        state.open = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stories_fit_the_page() {
        let page_w = WIN_W - 12 - 16;
        let col_w = (page_w - COLUMN_GAP) / 2;
        assert!(measure_text(MASTHEAD) * 3 <= page_w);
        assert!(measure_text(HEADLINE) * 2 <= page_w);
        // Height left for story text under the headline block.
        let used = (GLYPH_H * 3 + 5) + 4 + (GLYPH_H + 3) + 8 + (GLYPH_H * 2 + 5) + (GLYPH_H + 8) + (GLYPH_H + 7);
        let room = WIN_H - 50 - 16 - used;
        for (title, text) in STORIES {
            assert!(measure_text(title) <= col_w, "{title}");
            let lines = wrap(text, col_w);
            assert!(lines.iter().all(|l| measure_text(l) <= col_w), "{title}");
            assert!(lines.len() as i32 * LINE_H <= room, "{title}: {} lines", lines.len());
        }
    }
}
