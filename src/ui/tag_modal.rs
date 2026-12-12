//! Animation tag dialog: name a frame range ("idle", "walk"), pick its play
//! direction, or rename / delete an existing tag. Frames are shown 1-based
//! like the timeline tabs (F1 = frame 0).

use crate::canvas::{AnimationTag, RgbaColor, SharedStudioState, TagDirection, ToolController};

use super::font::GLYPH_H;
use super::pixui::{PixUi, Rect};
use super::skin::IconKind;

/// Colors tags cycle through in the timeline.
pub const TAG_COLORS: [RgbaColor; 6] = [
    RgbaColor::new(242, 196, 48, 255),
    RgbaColor::new(92, 186, 255, 255),
    RgbaColor::new(255, 120, 140, 255),
    RgbaColor::new(110, 214, 120, 255),
    RgbaColor::new(196, 140, 255, 255),
    RgbaColor::new(255, 160, 80, 255),
];

pub fn tag_color(index: usize) -> RgbaColor {
    TAG_COLORS[index % TAG_COLORS.len()]
}

#[derive(Clone, Debug, Default)]
pub struct TagModalState {
    pub open: bool,
    /// Name of the tag being edited; None when creating one.
    pub editing: Option<String>,
    pub name: String,
    pub from_input: String,
    pub to_input: String,
    pub direction: TagDirection,
    pub status: Option<String>,
    /// First frame of a Shift+click range in the timeline.
    pub range_anchor: Option<usize>,
}

impl TagModalState {
    pub fn open_new(&mut self, from: usize, to: usize, name: String) {
        self.editing = None;
        self.name = name;
        self.from_input = (from + 1).to_string();
        self.to_input = (to + 1).to_string();
        self.direction = TagDirection::Forward;
        self.status = None;
        self.open = true;
    }

    pub fn open_edit(&mut self, tag: &AnimationTag) {
        self.editing = Some(tag.name.clone());
        self.name = tag.name.clone();
        self.from_input = (tag.from + 1).to_string();
        self.to_input = (tag.to + 1).to_string();
        self.direction = tag.direction;
        self.status = None;
        self.open = true;
    }

    /// Text inputs this dialog owns (so the app can drop focus when it closes).
    pub fn owns_input(id: &str) -> bool {
        matches!(id, "tag_name" | "tag_from" | "tag_to")
    }
}

/// First "Tag N" name that isn't taken.
pub fn next_tag_name(tags: &[AnimationTag]) -> String {
    (1..)
        .map(|n| format!("Tag {}", n))
        .find(|n| !tags.iter().any(|t| &t.name == n))
        .unwrap_or_else(|| "Tag".into())
}

pub fn show_tag_modal(
    ui: &mut PixUi<'_>,
    shared_state: &SharedStudioState,
    tool_ctrl: &mut ToolController,
    modal: &mut TagModalState,
) {
    if !modal.open {
        return;
    }
    ui.modal_blocking = false;
    ui.draw_dim_overlay();

    let mw = 220;
    let mh = 128;
    let win = Rect::new((ui.buf.width as i32 - mw) / 2, (ui.buf.height as i32 - mh) / 2, mw, mh);
    ui.panel(win);
    let title_r = Rect::new(win.x + 2, win.y + 2, win.w - 4, 16);
    ui.titlebar(title_r, if modal.editing.is_some() { "EDIT TAG" } else { "NEW TAG" });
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

    let frame_count = shared_state.lock().expect("studio state lock").doc.frames.len();
    let th = ui.theme();
    let left = win.x + 8;
    let field_x = left + 44;
    let label_y = |y: i32| y + (15 - GLYPH_H) / 2;
    let mut y = title_r.bottom() + 7;

    ui.buf.draw_text(left, label_y(y), "Name:", th.text);
    ui.text_input("tag_name", Rect::new(field_x, y, win.right() - 8 - field_x, 15), &mut modal.name, "walk", 24);
    y += 20;

    ui.buf.draw_text(left, label_y(y), "Frames:", th.text);
    ui.text_input("tag_from", Rect::new(field_x, y, 32, 15), &mut modal.from_input, "1", 4);
    ui.buf.draw_text(field_x + 37, label_y(y), "to", th.text_dim);
    ui.text_input("tag_to", Rect::new(field_x + 52, y, 32, 15), &mut modal.to_input, "1", 4);
    ui.buf.draw_text(field_x + 90, label_y(y), &format!("of {}", frame_count), th.text_dim);
    y += 20;

    ui.buf.draw_text(left, label_y(y), "Play:", th.text);
    let dirs = [
        (TagDirection::Forward, "Fwd", "Play forward and loop"),
        (TagDirection::Reverse, "Rev", "Play backward and loop"),
        (TagDirection::PingPong, "Ping-pong", "Play forward, then back (no repeated end frames)"),
    ];
    let mut bx = field_x;
    for (dir, label, tip) in dirs {
        let bw = ui.measure(label) + 10;
        if ui.button(Rect::new(bx, y, bw, 15), label, None, modal.direction == dir, true, Some(tip)) {
            modal.direction = dir;
        }
        bx += bw + 3;
    }
    y += 22;

    let by = win.bottom() - 8 - 15;
    if let Some(msg) = &modal.status {
        ui.buf.draw_text(left, by - GLYPH_H - 5, msg, th.status_err);
    }
    if let Some(orig) = modal.editing.clone() {
        if ui.button(Rect::new(left, by, 56, 15), "Delete", Some(IconKind::Trash), false, true, Some("Remove the tag (frames stay)")) {
            tool_ctrl.abort_stroke();
            let mut g = shared_state.lock().expect("studio state lock");
            match g.apply_doc_change(|d| d.delete_tag(&orig)) {
                Ok(()) => {
                    drop(g);
                    close(ui, modal);
                    return;
                }
                Err(e) => modal.status = Some(e),
            }
        }
    }
    let _ = y;
    let save = ui.button(Rect::new(win.right() - 8 - 60, by, 60, 15), "Save", None, false, true, Some("Save the tag (Enter)"));
    if save || ui.input.key_pressed(super::pixui::SimpleKey::Enter) {
        match save_tag(shared_state, tool_ctrl, modal) {
            Ok(()) => close(ui, modal),
            Err(e) => modal.status = Some(e),
        }
    }
}

fn close(ui: &mut PixUi<'_>, modal: &mut TagModalState) {
    if ui.focused_input.is_some_and(TagModalState::owns_input) {
        *ui.focused_input = None;
    }
    modal.open = false;
    modal.range_anchor = None;
}

fn parse_frame(s: &str, what: &str) -> Result<usize, String> {
    match s.trim().parse::<usize>() {
        Ok(n) if n >= 1 => Ok(n - 1),
        _ => Err(format!("{} must be a frame number (1 or more)", what)),
    }
}

fn save_tag(shared_state: &SharedStudioState, tool_ctrl: &mut ToolController, modal: &TagModalState) -> Result<(), String> {
    let name = modal.name.trim().to_string();
    let from = parse_frame(&modal.from_input, "Start")?;
    let to = parse_frame(&modal.to_input, "End")?;
    let (from, to) = (from.min(to), from.max(to));
    tool_ctrl.abort_stroke();
    let mut g = shared_state.lock().expect("studio state lock");
    let editing = modal.editing.clone();
    let direction = modal.direction;
    g.apply_doc_change(|d| {
        match &editing {
            Some(orig) if *orig != name => d.rename_tag(orig, &name)?,
            None if d.tags.iter().any(|t| t.name == name) => {
                return Err(format!("A tag named '{}' already exists", name));
            }
            _ => {}
        }
        d.set_tag(&name, from, to, direction)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn next_name_skips_taken() {
        let t = |n: &str| AnimationTag { name: n.into(), from: 0, to: 0, direction: TagDirection::Forward };
        assert_eq!(next_tag_name(&[]), "Tag 1");
        assert_eq!(next_tag_name(&[t("Tag 1"), t("Tag 3")]), "Tag 2");
    }

    #[test]
    fn frames_are_one_based_in_the_dialog() {
        assert_eq!(parse_frame("1", "x").unwrap(), 0);
        assert!(parse_frame("0", "x").is_err());
        assert!(parse_frame("abc", "x").is_err());
    }
}
