use std::collections::VecDeque;

use super::document::CanvasDocument;

pub const MAX_HISTORY: usize = 100;

#[derive(Clone, Debug, Default)]
pub struct History {
    pub undo_stack: VecDeque<CanvasDocument>,
    pub redo_stack: Vec<CanvasDocument>,
}

impl History {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push(&mut self, snapshot: CanvasDocument) {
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
