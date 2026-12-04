use super::document::CanvasDocument;
use super::palette::RgbaColor;
use super::StudioState;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToolKind {
    Pencil,
    Eraser,
    Eyedropper,
    BucketFill,
}

pub fn bresenham_line(x0: i32, y0: i32, x1: i32, y1: i32) -> Vec<(i32, i32)> {
    let mut points = Vec::new();
    let dx = (x1 as i64 - x0 as i64).abs();
    let dy = -(y1 as i64 - y0 as i64).abs();
    let sx: i64 = if x0 < x1 { 1 } else { -1 };
    let sy: i64 = if y0 < y1 { 1 } else { -1 };
    let mut err = dx + dy;
    let mut cx = x0 as i64;
    let mut cy = y0 as i64;
    let tx = x1 as i64;
    let ty = y1 as i64;

    loop {
        points.push((cx as i32, cy as i32));
        if cx == tx && cy == ty {
            break;
        }
        let e2 = 2 * err;
        if e2 >= dy {
            if cx == tx {
                break;
            }
            err += dy;
            cx += sx;
        }
        if e2 <= dx {
            if cy == ty {
                break;
            }
            err += dx;
            cy += sy;
        }
    }

    points
}

pub fn sample_eyedropper(state: &mut StudioState, x: i32, y: i32) -> Option<RgbaColor> {
    let composited = state.doc.composite_pixel(state.doc.active_frame, x, y)?;
    let sampled = if composited.a > 0 {
        composited
    } else {
        state.doc.get_pixel(x, y)?
    };
    if sampled.a > 0 {
        state.primary_color = sampled;
    }
    Some(sampled)
}

#[derive(Clone, Debug, Default)]
pub struct ToolController {
    pub stroke_snapshot: Option<CanvasDocument>,
    pub stroke_revision: u64,
    pub last_point: Option<(i32, i32)>,
    pub stroke_modified: bool,
}

impl ToolController {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_stroke_active(&self) -> bool {
        self.stroke_snapshot.is_some()
    }

    pub fn abort_stroke(&mut self) {
        self.stroke_snapshot = None;
        self.stroke_revision = 0;
        self.last_point = None;
        self.stroke_modified = false;
    }

    pub fn begin_stroke(
        &mut self,
        state: &mut StudioState,
        tool: ToolKind,
        x: i32,
        y: i32,
    ) -> bool {
        match tool {
            ToolKind::Eyedropper => {
                sample_eyedropper(state, x, y);
                false
            }
            ToolKind::BucketFill => {
                let snapshot = state.doc.clone();
                if let Ok(count) = state.doc.flood_fill(x, y, state.primary_color) {
                    if count > 0 {
                        state.history.push(snapshot);
                        state.revision += 1;
                        return true;
                    }
                }
                false
            }
            ToolKind::Pencil | ToolKind::Eraser => {
                let color = if tool == ToolKind::Pencil {
                    state.primary_color
                } else {
                    RgbaColor::TRANSPARENT
                };
                self.stroke_snapshot = Some(state.doc.clone());
                self.stroke_revision = state.revision;
                self.last_point = Some((x, y));
                self.stroke_modified = false;

                if let Some(prev) = state.doc.get_pixel(x, y) {
                    if prev != color && state.doc.set_pixel(x, y, color) {
                        self.stroke_modified = true;
                        state.revision += 1;
                        self.stroke_revision = state.revision;
                        return true;
                    }
                }
                false
            }
        }
    }

    pub fn continue_stroke(
        &mut self,
        state: &mut StudioState,
        tool: ToolKind,
        x: i32,
        y: i32,
    ) -> bool {
        if tool == ToolKind::Eyedropper {
            sample_eyedropper(state, x, y);
            return false;
        }
        if tool == ToolKind::BucketFill || self.stroke_snapshot.is_none() {
            return false;
        }

        // Abort active drag if an external mutation (e.g. MCP) changed revision mid-stroke.
        if state.revision != self.stroke_revision {
            self.abort_stroke();
            return false;
        }

        let color = if tool == ToolKind::Pencil {
            state.primary_color
        } else {
            RgbaColor::TRANSPARENT
        };

        let (x0, y0) = self.last_point.unwrap_or((x, y));
        let points = bresenham_line(x0, y0, x, y);
        let mut step_modified = false;

        for (px, py) in points {
            if let Some(prev) = state.doc.get_pixel(px, py) {
                if prev != color && state.doc.set_pixel(px, py, color) {
                    self.stroke_modified = true;
                    step_modified = true;
                }
            }
        }

        if step_modified {
            state.revision += 1;
            self.stroke_revision = state.revision;
        }
        self.last_point = Some((x, y));
        step_modified
    }

    pub fn end_stroke(&mut self, state: &mut StudioState) -> bool {
        let snapshot = self.stroke_snapshot.take();
        let modified = self.stroke_modified;
        let expected_revision = self.stroke_revision;
        self.last_point = None;
        self.stroke_modified = false;
        self.stroke_revision = 0;

        if let Some(snap) = snapshot {
            if state.revision == expected_revision && modified {
                state.history.push(snap);
                return true;
            }
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bresenham_and_stroke_abort_on_external_revision() {
        let line = bresenham_line(0, 0, 3, 2);
        assert_eq!(line.first(), Some(&(0, 0)));
        assert_eq!(line.last(), Some(&(3, 2)));
        assert_eq!(line.len(), 4);

        let mut state = StudioState::new();
        state.primary_color = RgbaColor::rgb(255, 0, 0);
        let mut tc = ToolController::new();
        assert!(tc.begin_stroke(&mut state, ToolKind::Pencil, 0, 0));
        assert!(tc.continue_stroke(&mut state, ToolKind::Pencil, 3, 0));
        assert!(tc.end_stroke(&mut state));
        assert!(state.history.can_undo());

        // External revision bump aborts active stroke cleanly.
        assert!(tc.begin_stroke(&mut state, ToolKind::Pencil, 5, 5));
        state.apply_fill_rect(10, 10, 2, 2, RgbaColor::WHITE);
        assert!(!tc.continue_stroke(&mut state, ToolKind::Pencil, 7, 5));
        assert!(!tc.is_stroke_active());
    }

    #[test]
    fn eyedropper_ignores_transparent_and_pushes_no_undo() {
        let mut state = StudioState::new();
        let initial = RgbaColor::rgb(12, 34, 56);
        state.primary_color = initial;
        let mut tc = ToolController::new();
        tc.begin_stroke(&mut state, ToolKind::Eyedropper, 0, 0);
        assert_eq!(state.primary_color, initial);
        assert!(!state.history.can_undo());

        let green = RgbaColor::rgb(0, 200, 100);
        state.doc.set_pixel(1, 1, green);
        tc.begin_stroke(&mut state, ToolKind::Eyedropper, 1, 1);
        assert_eq!(state.primary_color, green);
        assert!(!state.history.can_undo());
    }
}
