//! Slices: named rectangles on a sprite with optional 9-slice inner bounds
//! and pivot points. Exported in sprite-sheet JSON (`meta.slices`) so game
//! engines (Godot, Unity, Phaser, MonoGame) read them directly.

use serde::{Deserialize, Serialize};

use super::document::CanvasDocument;
use super::StudioState;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SliceRect {
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Slice {
    pub name: String,
    pub bounds: SliceRect,
    /// Optional 9-slice center rectangle (relative to `bounds`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub center: Option<SliceRect>,
    /// Optional pivot point (relative to `bounds`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pivot: Option<(i32, i32)>,
}

impl CanvasDocument {
    pub fn slice(&self, name: &str) -> Option<&Slice> {
        self.slices.iter().find(|s| s.name == name)
    }

    pub fn set_slice(&mut self, slice: Slice) -> Result<(), String> {
        let name = slice.name.trim().to_string();
        if name.is_empty() {
            return Err("Slice name cannot be empty".to_string());
        }
        if slice.bounds.w == 0 || slice.bounds.h == 0 {
            return Err("Slice width and height must be at least 1".to_string());
        }
        let mut s = slice;
        s.name = name;
        if let Some(existing) = self.slices.iter_mut().find(|x| x.name == s.name) {
            *existing = s;
        } else {
            self.slices.push(s);
        }
        Ok(())
    }

    pub fn delete_slice(&mut self, name: &str) -> Result<(), String> {
        let before = self.slices.len();
        self.slices.retain(|s| s.name != name);
        if self.slices.len() == before {
            return Err(format!("Slice '{}' not found", name));
        }
        Ok(())
    }
}

impl StudioState {
    pub fn apply_set_slice(&mut self, slice: Slice) -> Result<(), String> {
        self.apply_doc_change(|doc| doc.set_slice(slice))
    }

    pub fn apply_delete_slice(&mut self, name: &str) -> Result<(), String> {
        self.apply_doc_change(|doc| doc.delete_slice(name))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slice_crud_and_validation() {
        let mut s = StudioState::default();
        assert!(s
            .apply_set_slice(Slice {
                name: "".into(),
                bounds: SliceRect { x: 0, y: 0, w: 8, h: 8 },
                center: None,
                pivot: None,
            })
            .is_err());
        assert!(s
            .apply_set_slice(Slice {
                name: "bad".into(),
                bounds: SliceRect { x: 0, y: 0, w: 0, h: 8 },
                center: None,
                pivot: None,
            })
            .is_err());
        s.apply_set_slice(Slice {
            name: "panel".into(),
            bounds: SliceRect { x: 2, y: 4, w: 16, h: 16 },
            center: Some(SliceRect { x: 4, y: 4, w: 8, h: 8 }),
            pivot: Some((8, 16)),
        })
        .unwrap();
        assert_eq!(s.doc.slices.len(), 1);
        assert_eq!(s.doc.slice("panel").unwrap().pivot, Some((8, 16)));
        // Replace updates in place.
        s.apply_set_slice(Slice {
            name: "panel".into(),
            bounds: SliceRect { x: 0, y: 0, w: 12, h: 12 },
            center: None,
            pivot: Some((6, 12)),
        })
        .unwrap();
        assert_eq!(s.doc.slices.len(), 1);
        assert_eq!(s.doc.slice("panel").unwrap().bounds.w, 12);
        s.apply_delete_slice("panel").unwrap();
        assert!(s.doc.slices.is_empty());
        assert!(s.undo());
        assert_eq!(s.doc.slices.len(), 1);
    }
}
