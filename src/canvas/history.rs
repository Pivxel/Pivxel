use std::collections::VecDeque;

use super::document::CanvasDocument;

pub const MAX_HISTORY: usize = 100;

#[derive(Clone, Debug, Default)]
pub struct History {
    pub undo_stack: VecDeque<CanvasDocument>,
    pub redo_stack: Vec<CanvasDocument>,
    /// What each step did, one per snapshot in the stack above it. Worked out
    /// by comparing snapshots the first time the history list is shown.
    undo_labels: VecDeque<Option<String>>,
    redo_labels: Vec<Option<String>>,
    /// While a group is open (a mod command running), only the first snapshot
    /// is kept, so the whole command undoes in one step.
    group: Option<GroupState>,
}

#[derive(Clone, Copy, Debug)]
struct GroupState {
    pushed: bool,
}

impl History {
    pub fn new() -> Self {
        Self::default()
    }

    /// Start collecting every change into one undo step.
    pub fn begin_group(&mut self) {
        self.group = Some(GroupState { pushed: false });
    }

    /// Close the group: everything since `begin_group` is one undo step.
    pub fn end_group(&mut self) {
        self.group = None;
    }

    /// Close the group and throw its changes away, putting `doc` back to how
    /// it was at `begin_group`. Returns true if anything was rolled back.
    pub fn abort_group(&mut self, doc: &mut CanvasDocument) -> bool {
        let pushed = self.group.take().is_some_and(|g| g.pushed);
        if pushed {
            if let Some(before) = self.undo_stack.pop_back() {
                self.undo_labels.pop_back();
                *doc = before;
                return true;
            }
        }
        false
    }

    pub fn push(&mut self, snapshot: CanvasDocument) {
        if let Some(g) = &mut self.group {
            if g.pushed {
                return;
            }
            g.pushed = true;
        }
        if self.undo_stack.len() >= MAX_HISTORY {
            self.undo_stack.pop_front();
            self.undo_labels.pop_front();
        }
        self.undo_stack.push_back(snapshot);
        self.undo_labels.push_back(None);
        self.redo_stack.clear();
        self.redo_labels.clear();
    }

    pub fn undo(&mut self, doc: &mut CanvasDocument) -> bool {
        if let Some(prev) = self.undo_stack.pop_back() {
            let current = std::mem::replace(doc, prev);
            self.redo_stack.push(current);
            self.redo_labels.push(self.undo_labels.pop_back().flatten());
            true
        } else {
            false
        }
    }

    pub fn redo(&mut self, doc: &mut CanvasDocument) -> bool {
        if let Some(next) = self.redo_stack.pop() {
            let current = std::mem::replace(doc, next);
            self.undo_stack.push_back(current);
            self.undo_labels.push_back(self.redo_labels.pop().flatten());
            true
        } else {
            false
        }
    }

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    pub fn undo_len(&self) -> usize {
        self.undo_stack.len()
    }

    pub fn redo_len(&self) -> usize {
        self.redo_stack.len()
    }

    pub fn clear(&mut self) {
        self.undo_stack.clear();
        self.redo_stack.clear();
        self.undo_labels.clear();
        self.redo_labels.clear();
    }

    /// A mod command is running: its changes are still being collected.
    pub fn in_group(&self) -> bool {
        self.group.is_some()
    }

    /// Short labels for every step, oldest first: the undo steps, then the
    /// ones that can be redone. `doc` is the current document.
    pub fn labels(&mut self, doc: &CanvasDocument) -> Vec<String> {
        for i in 0..self.undo_stack.len() {
            if self.undo_labels[i].is_none() {
                let after = self.undo_stack.get(i + 1).unwrap_or(doc);
                self.undo_labels[i] = Some(describe_change(&self.undo_stack[i], after));
            }
        }
        // The redo stack's last entry is the next step.
        for i in 0..self.redo_stack.len() {
            if self.redo_labels[i].is_none() {
                let before = self.redo_stack.get(i + 1).unwrap_or(doc);
                self.redo_labels[i] = Some(describe_change(before, &self.redo_stack[i]));
            }
        }
        self.undo_labels.iter().chain(self.redo_labels.iter().rev()).flatten().cloned().collect()
    }
}

/// Name the edit that turned `a` into `b`.
fn describe_change(a: &CanvasDocument, b: &CanvasDocument) -> String {
    if (a.width, a.height) != (b.width, b.height) {
        let verb = if a.origin != b.origin { "Crop" } else { "Resize" };
        return format!("{} to {}x{}", verb, b.width, b.height);
    }
    if a.color_mode != b.color_mode {
        return "Color mode".into();
    }
    if a.frames.len() != b.frames.len() {
        return if b.frames.len() > a.frames.len() { "Add frame" } else { "Delete frame" }.into();
    }
    let names = |d: &CanvasDocument| -> Vec<String> {
        d.frames.first().map(|f| f.layers.iter().map(|l| l.name.clone()).collect()).unwrap_or_default()
    };
    let (an, bn) = (names(a), names(b));
    if an.len() != bn.len() {
        return if bn.len() > an.len() { "Add layer" } else { "Remove layer" }.into();
    }
    if an != bn {
        let reordered = an.iter().all(|n| bn.contains(n));
        return if reordered { "Reorder layers" } else { "Rename layer" }.into();
    }

    if a.frames != b.frames {
        if a.frames.len() > 1 && a.frames.iter().all(|f| b.frames.contains(f)) && b.frames.iter().all(|f| a.frames.contains(f)) {
            return "Reorder frames".into();
        }
        let (af, bf) = (&a.frames, &b.frames);
        let pairs = move || af.iter().zip(bf).flat_map(|(fa, fb)| fa.layers.iter().zip(&fb.layers));
        if pairs().any(|(x, y)| x.text != y.text) {
            return "Edit text".into();
        }
        if pairs().any(|(x, y)| x.tiles != y.tiles) {
            return "Paint tiles".into();
        }
        if a.tileset != b.tileset {
            return "Edit tiles".into();
        }
        let (mut cels, mut changed, mut erased) = (0usize, 0usize, 0usize);
        for (x, y) in pairs().filter(|(x, y)| x.pixels != y.pixels) {
            cels += 1;
            for (_, after) in x.pixels.iter().zip(&y.pixels).filter(|(p, q)| p != q) {
                changed += 1;
                erased += (after.a == 0) as usize;
            }
        }
        if cels > 0 {
            let verb = if erased == changed { "Erase" } else { "Draw" };
            return if cels == 1 { format!("{} {}px", verb, changed) } else { format!("Edit {} cels", cels) };
        }
        let layer_change = [
            (pairs().any(|(x, y)| x.link_group != y.link_group), "Link cels"),
            (pairs().any(|(x, y)| x.opacity != y.opacity), "Layer opacity"),
            (pairs().any(|(x, y)| x.blend != y.blend), "Blend mode"),
            (pairs().any(|(x, y)| x.visible != y.visible), "Layer visibility"),
            (pairs().any(|(x, y)| x.locked != y.locked), "Layer lock"),
            (pairs().any(|(x, y)| x.group != y.group), "Layer group"),
        ];
        if let Some((_, label)) = layer_change.iter().find(|(hit, _)| *hit) {
            return (*label).into();
        }
        return "Frame timing".into();
    }
    let doc_change = [
        (a.palette != b.palette, "Edit palette"),
        (a.tileset != b.tileset, "Edit tiles"),
        (a.layer_groups != b.layer_groups, "Edit groups"),
        (a.tags != b.tags, "Edit tags"),
        (a.slices != b.slices, "Edit slices"),
        (a.fps != b.fps, "Change FPS"),
    ];
    doc_change.iter().find(|(hit, _)| *hit).map_or("Edit", |(_, label)| *label).into()
}
