use super::*;
use crate::{canvas::parse_hex_color, prefs::Preferences};

#[derive(Default)]
pub struct Commands {
    pub open: bool,
    pub about: bool,
    query: String,
    selected: usize,
}
fn entries(ctx: &MenuContext) -> Vec<(String, MenuAction)> {
    let mut out = Vec::new();
    for (title, items) in menus(ctx, &[]) {
        for entry in items {
            if let Entry::Item(item) = entry {
                if item.enabled && item.action != MenuAction::Commands {
                    out.push((format!("{} / {}", title, item.label), item.action));
                }
            }
        }
    }
    out
}
pub fn shortcut(ctx: &MenuContext, prefs: &Preferences, n: usize) -> Option<MenuAction> {
    entries(ctx)
        .into_iter()
        .find(|(label, _)| *label == prefs.quick_commands[n])
        .map(|(_, a)| a)
}
impl Commands {
    pub fn begin(&mut self, about: bool) {
        *self = Self {
            open: true,
            about,
            ..Default::default()
        }
    }
    pub fn show(
        &mut self,
        ui: &mut KiwiUI,
        ctx: &MenuContext,
        prefs: &mut Preferences,
        persist: bool,
    ) -> Option<MenuAction> {
        if !self.open {
            return None;
        }
        ui.draw_dim_overlay();
        let h = if self.about { 100 } else { 200 };
        let win = Rect::new(
            (ui.buf.width as i32 - 322) / 2,
            (ui.buf.height as i32 - h) / 2,
            322,
            h,
        );
        let (x, y) = (win.x + 8, win.y);
        let th = ui.theme();
        ui.panel(win);
        ui.titlebar(
            Rect::new(win.x + 2, y + 2, 318, 16),
            if self.about {
                "ABOUT PIVXEL"
            } else {
                "COMMAND PALETTE"
            },
        );
        let close = ui.button(
            Rect::new(x + 292, y + 3, 14, 14),
            "X",
            None,
            false,
            true,
            None,
        );
        if close || ui.input.key_pressed(SimpleKey::Escape) {
            self.open = false;
            *ui.focused_input = None;
            return None;
        }
        if self.about {
            ui.buf.draw_text(
                x + 6,
                y + 30,
                concat!("Pivxel ", env!("CARGO_PKG_VERSION")),
                th.accent,
            );
            ui.buf
                .draw_text(x + 6, y + 48, "Pixel art and animation studio", th.text);
            ui.buf.draw_text(
                x + 6,
                y + 70,
                "Powered by KiwiUI  |  MIT License",
                th.text_dim,
            );
            return None;
        }
        *ui.focused_input = Some("commands");
        let old = self.query.clone();
        ui.text_input(
            "commands",
            Rect::new(x, y + 24, 306, 17),
            &mut self.query,
            "Search commands",
            44,
        );
        if old != self.query {
            self.selected = 0;
        }
        let query = self.query.to_lowercase();
        let results: Vec<_> = entries(ctx)
            .into_iter()
            .filter(|(s, _)| s.to_lowercase().contains(&query))
            .collect();
        if ui.input.key_pressed(SimpleKey::Up) || ui.input.scroll_y > 0. {
            self.selected = self.selected.saturating_sub(1)
        }
        if ui.input.key_pressed(SimpleKey::Down) || ui.input.scroll_y < 0. {
            self.selected += 1
        }
        self.selected = self.selected.min(results.len().saturating_sub(1));
        if results.is_empty() {
            ui.buf
                .draw_text(x, y + 56, "No matching commands", th.text_dim);
        }
        for (i, (label, action)) in results
            .iter()
            .enumerate()
            .skip(self.selected.saturating_sub(7))
            .take(8)
        {
            let row = i - self.selected.saturating_sub(7);
            let r = Rect::new(x, y + 46 + row as i32 * 16, 306, 17);
            let current = i == self.selected;
            if current || ui.hovered(r) {
                ui.buf.fill_rect(r, th.btn_active_face)
            }
            ui.buf.draw_text(
                r.x + 5,
                r.y + 5,
                &label.chars().take(41).collect::<String>(),
                th.text,
            );
            if let Some(slot) = prefs.quick_commands.iter().position(|s| s == label) {
                ui.buf.draw_text(
                    r.right() - 44,
                    r.y + 5,
                    &format!("Ctrl+{}", slot + 1),
                    th.accent,
                )
            }
            if current && ui.input.ctrl {
                for n in 0..9 {
                    if ui
                        .input
                        .key_pressed(SimpleKey::Char((b'1' + n as u8) as char))
                    {
                        let clear = prefs.quick_commands[n] == *label;
                        for s in &mut prefs.quick_commands {
                            if s == label {
                                s.clear()
                            }
                        }
                        if !clear {
                            prefs.quick_commands[n] = label.clone()
                        }
                        if persist {
                            prefs.save()
                        }
                    }
                }
            }
            if (ui.hovered(r) && ui.input.left_pressed)
                || (current && ui.input.key_pressed(SimpleKey::Enter))
            {
                self.open = false;
                *ui.focused_input = None;
                return Some(*action);
            }
        }
        ui.buf.draw_text(
            x,
            y + 182,
            "Enter runs   Ctrl+1-9 binds / clears   Esc closes",
            th.text_dim,
        );
        None
    }
}

pub fn custom_theme(
    path: &std::path::Path,
) -> Result<std::collections::BTreeMap<String, crate::canvas::RgbaColor>, String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let raw: std::collections::BTreeMap<String, String> =
        serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    if raw.is_empty() {
        return Err("Empty theme".into());
    }
    raw.into_iter()
        .map(|(k, v)| {
            if !matches!(
                k.as_str(),
                "accent"
                    | "text"
                    | "text_dim"
                    | "workspace_bg"
                    | "selection"
                    | "status_ok"
                    | "status_warn"
                    | "status_err"
            ) {
                return Err(format!("Unknown theme color: {k}"));
            }
            Ok((k, parse_hex_color(&v)?))
        })
        .collect()
}
pub fn skin(prefs: &Preferences) -> kiwiui::SkinAtlas {
    let mut atlas = kiwiui::SkinAtlas::from_theme(prefs.theme);
    let c = &mut atlas.colors;
    for (k, &v) in &prefs.theme_colors {
        match k.as_str() {
            "accent" => c.accent = v,
            "text" => c.text = v,
            "text_dim" => c.text_dim = v,
            "workspace_bg" => c.workspace_bg = v,
            "selection" => c.selection = v,
            "status_ok" => c.status_ok = v,
            "status_warn" => c.status_warn = v,
            "status_err" => c.status_err = v,
            _ => {}
        }
    }
    atlas
}
