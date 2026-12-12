use std::collections::VecDeque;

use super::document::CanvasDocument;

pub const MAX_HISTORY: usize = 100;

#[derive(Clone, Debug, Default)]
pub struct History {
    pub undo_stack: VecDeque<CanvasDocument>,
    pub redo_stack: Vec<CanvasDocument>,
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
        }
        self.undo_stack.push_back(snapshot);
        self.redo_stack.clear();
    }

    pub fn undo(&mut self, doc: &mut CanvasDocument) -> bool {
        if let Some(prev) = self.undo_stack.pop_back() {
            let current = std::mem::replace(doc, prev);
            self.redo_stack.push(current);
            true
        } else {
            false
        }
    }

    pub fn redo(&mut self, doc: &mut CanvasDocument) -> bool {
        if let Some(next) = self.redo_stack.pop() {
            let current = std::mem::replace(doc, next);
            self.undo_stack.push_back(current);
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
    }
}
