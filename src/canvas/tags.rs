//! Animation tags (named frame ranges such as "idle" or "walk") and per-frame
//! durations. Tags follow their frames when frames are added or deleted.

use serde::{Deserialize, Serialize};

use super::document::CanvasDocument;

/// Shortest and longest frame time a frame may override the FPS with.
pub const MIN_FRAME_MS: u32 = 10;
pub const MAX_FRAME_MS: u32 = 10_000;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TagDirection {
    #[default]
    Forward,
    Reverse,
    PingPong,
}

impl TagDirection {
    pub fn parse(s: &str) -> Result<Self, String> {
        match s {
            "forward" => Ok(Self::Forward),
            "reverse" => Ok(Self::Reverse),
            "ping_pong" | "pingpong" => Ok(Self::PingPong),
            other => Err(format!("Unknown direction '{}' (forward, reverse, ping_pong)", other)),
        }
    }

    /// Name as Aseprite's JSON writes it.
    pub fn aseprite_name(self) -> &'static str {
        match self {
            Self::Forward => "forward",
            Self::Reverse => "reverse",
            Self::PingPong => "pingpong",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnimationTag {
    pub name: String,
    /// First frame, inclusive.
    pub from: usize,
    /// Last frame, inclusive.
    pub to: usize,
    #[serde(default)]
    pub direction: TagDirection,
}

impl AnimationTag {
    pub fn len(&self) -> usize {
        self.to - self.from + 1
    }

    /// Frames in timeline order (what a sprite sheet holds).
    pub fn range(&self) -> Vec<usize> {
        (self.from..=self.to).collect()
    }

    /// One loop of the animation in play order (what a GIF or the player shows).
    pub fn play_order(&self) -> Vec<usize> {
        match self.direction {
            TagDirection::Forward => self.range(),
            TagDirection::Reverse => (self.from..=self.to).rev().collect(),
            TagDirection::PingPong => {
                let mut v = self.range();
                if self.to > self.from + 1 {
                    v.extend((self.from + 1..self.to).rev());
                }
                v
            }
        }
    }
}

impl CanvasDocument {
    pub fn tag(&self, name: &str) -> Result<&AnimationTag, String> {
        self.tags.iter().find(|t| t.name == name).ok_or_else(|| {
            let names: Vec<&str> = self.tags.iter().map(|t| t.name.as_str()).collect();
            if names.is_empty() {
                format!("Tag '{}' not found (the sprite has no tags)", name)
            } else {
                format!("Tag '{}' not found (tags: {})", name, names.join(", "))
            }
        })
    }

    /// Create a tag or redefine the one with this name.
    pub fn set_tag(&mut self, name: &str, from: usize, to: usize, direction: TagDirection) -> Result<(), String> {
        let name = name.trim();
        if name.is_empty() {
            return Err("Tag name cannot be empty".into());
        }
        if from > to {
            return Err(format!("Tag start {} is after its end {}", from, to));
        }
        if to >= self.frames.len() {
            let n = self.frames.len();
            return Err(format!(
                "Frame {} doesn't exist: the sprite has {} frame{} (0-{})",
                to,
                n,
                if n == 1 { "" } else { "s" },
                n - 1
            ));
        }
        let tag = AnimationTag { name: name.to_string(), from, to, direction };
        match self.tags.iter_mut().find(|t| t.name == name) {
            Some(t) => *t = tag,
            None => {
                self.tags.push(tag);
                self.tags.sort_by_key(|t| (t.from, t.to));
            }
        }
        Ok(())
    }

    pub fn delete_tag(&mut self, name: &str) -> Result<(), String> {
        let before = self.tags.len();
        self.tags.retain(|t| t.name != name);
        if self.tags.len() == before {
            return Err(self.tag(name).err().unwrap_or_default());
        }
        Ok(())
    }

    pub fn rename_tag(&mut self, name: &str, new_name: &str) -> Result<(), String> {
        let new_name = new_name.trim();
        if new_name.is_empty() {
            return Err("Tag name cannot be empty".into());
        }
        if new_name != name && self.tags.iter().any(|t| t.name == new_name) {
            return Err(format!("A tag named '{}' already exists", new_name));
        }
        self.tag(name)?;
        if let Some(t) = self.tags.iter_mut().find(|t| t.name == name) {
            t.name = new_name.to_string();
        }
        Ok(())
    }

    /// Tags the frame belongs to.
    pub fn tags_at(&self, frame: usize) -> Vec<&AnimationTag> {
        self.tags.iter().filter(|t| t.from <= frame && frame <= t.to).collect()
    }

    /// How long a frame shows: its own duration, else 1/FPS.
    pub fn frame_duration_ms(&self, frame: usize) -> u32 {
        self.frames
            .get(frame)
            .and_then(|f| f.duration_ms)
            .unwrap_or_else(|| (1000 / self.fps.max(1)).max(1))
    }

    /// Override one frame's duration; None goes back to the FPS.
    pub fn set_frame_duration(&mut self, frame: usize, ms: Option<u32>) -> Result<(), String> {
        if let Some(ms) = ms {
            if !(MIN_FRAME_MS..=MAX_FRAME_MS).contains(&ms) {
                return Err(format!("Frame duration must be {}..={} ms", MIN_FRAME_MS, MAX_FRAME_MS));
            }
        }
        let len = self.frames.len();
        let f = self.frames.get_mut(frame).ok_or_else(|| format!("Frame index {} out of range (0..{})", frame, len))?;
        f.duration_ms = ms;
        Ok(())
    }

    /// A frame was inserted right after `after`: tags containing `after` grow,
    /// tags further right move along.
    pub(super) fn tags_frame_inserted_after(&mut self, after: usize) {
        for t in &mut self.tags {
            if t.from > after {
                t.from += 1;
            }
            if t.to >= after {
                t.to += 1;
            }
        }
    }

    /// Frame `idx` was removed: tags shrink or move left; a tag that held only
    /// that frame is dropped.
    pub(super) fn tags_frame_deleted(&mut self, idx: usize) {
        self.tags.retain(|t| !(t.from == idx && t.to == idx));
        for t in &mut self.tags {
            if t.from > idx {
                t.from -= 1;
            }
            if t.to >= idx {
                t.to -= 1;
            }
        }
    }

    /// Drop tags that point outside the timeline and bad durations (after loading a file).
    pub fn normalize_tags(&mut self) {
        let len = self.frames.len();
        self.tags.retain(|t| !t.name.trim().is_empty() && t.from <= t.to && t.to < len);
        let mut seen = std::collections::HashSet::new();
        self.tags.retain(|t| seen.insert(t.name.clone()));
        for f in &mut self.frames {
            if let Some(ms) = f.duration_ms {
                f.duration_ms = Some(ms.clamp(MIN_FRAME_MS, MAX_FRAME_MS));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::RgbaColor;

    fn doc_with_frames(n: usize) -> CanvasDocument {
        let mut d = CanvasDocument::new_canvas(4, 4, RgbaColor::TRANSPARENT).unwrap();
        for _ in 1..n {
            d.add_frame();
        }
        d
    }

    #[test]
    fn play_order_by_direction() {
        let mut t = AnimationTag { name: "a".into(), from: 2, to: 5, direction: TagDirection::Forward };
        assert_eq!(t.play_order(), vec![2, 3, 4, 5]);
        t.direction = TagDirection::Reverse;
        assert_eq!(t.play_order(), vec![5, 4, 3, 2]);
        t.direction = TagDirection::PingPong;
        assert_eq!(t.play_order(), vec![2, 3, 4, 5, 4, 3]);
        t.to = 3;
        assert_eq!(t.play_order(), vec![2, 3]);
    }

    #[test]
    fn tags_follow_inserted_and_deleted_frames() {
        let mut d = doc_with_frames(6);
        d.set_tag("idle", 0, 1, TagDirection::Forward).unwrap();
        d.set_tag("walk", 2, 5, TagDirection::Forward).unwrap();

        // Add a frame after frame 1 (end of idle): idle grows, walk moves right.
        d.active_frame = 1;
        d.add_frame();
        assert_eq!((d.tag("idle").unwrap().from, d.tag("idle").unwrap().to), (0, 2));
        assert_eq!((d.tag("walk").unwrap().from, d.tag("walk").unwrap().to), (3, 6));

        // Delete frame 0: both move left.
        d.active_frame = 0;
        d.delete_frame().unwrap();
        assert_eq!((d.tag("idle").unwrap().from, d.tag("idle").unwrap().to), (0, 1));
        assert_eq!((d.tag("walk").unwrap().from, d.tag("walk").unwrap().to), (2, 5));
    }

    #[test]
    fn single_frame_tag_is_dropped_with_its_frame() {
        let mut d = doc_with_frames(3);
        d.set_tag("hit", 1, 1, TagDirection::Forward).unwrap();
        d.active_frame = 1;
        d.delete_frame().unwrap();
        assert!(d.tags.is_empty());
    }

    #[test]
    fn set_tag_validates_and_replaces() {
        let mut d = doc_with_frames(4);
        assert!(d.set_tag("x", 2, 1, TagDirection::Forward).is_err());
        assert!(d.set_tag("x", 0, 4, TagDirection::Forward).is_err());
        assert!(d.set_tag(" ", 0, 1, TagDirection::Forward).is_err());
        d.set_tag("x", 0, 1, TagDirection::Forward).unwrap();
        d.set_tag("x", 1, 3, TagDirection::PingPong).unwrap();
        assert_eq!(d.tags.len(), 1);
        assert_eq!(d.tag("x").unwrap().from, 1);
    }

    #[test]
    fn frame_duration_defaults_to_fps() {
        let mut d = doc_with_frames(2);
        d.set_fps(10);
        assert_eq!(d.frame_duration_ms(0), 100);
        d.set_frame_duration(1, Some(250)).unwrap();
        assert_eq!(d.frame_duration_ms(1), 250);
        assert!(d.set_frame_duration(1, Some(5)).is_err());
        d.set_frame_duration(1, None).unwrap();
        assert_eq!(d.frame_duration_ms(1), 100);
    }

    #[test]
    fn old_projects_without_tags_still_load() {
        let d = doc_with_frames(2);
        let mut v = serde_json::to_value(&d).unwrap();
        v.as_object_mut().unwrap().remove("tags");
        for f in v["frames"].as_array_mut().unwrap() {
            f.as_object_mut().unwrap().remove("duration_ms");
        }
        let back: CanvasDocument = serde_json::from_value(v).unwrap();
        assert!(back.tags.is_empty());
        assert_eq!(back.frames[1].duration_ms, None);
    }
}
