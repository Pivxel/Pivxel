use crate::canvas::{
    motion::{Ease, Key, Mode},
    CanvasDocument, SharedStudioState,
};
use kiwiui::{KiwiUI, Rect};

#[derive(Default)]
pub struct Motion {
    pub open: bool,
    fields: [String; 8],
    mode: Mode,
    ease: Ease,
    error: String,
}
impl Motion {
    pub fn begin(&mut self, d: &CanvasDocument, anchor: Option<usize>) {
        let i = d.active_frame;
        let (a, b) = if let Some(j) = anchor.filter(|&j| j != i && j < d.frames.len()) {
            (j.min(i), j.max(i))
        } else {
            (
                0,
                if d.frames.len() == 1 {
                    7
                } else if i == 0 {
                    d.frames.len() - 1
                } else {
                    i
                },
            )
        };
        let k = d
            .frames
            .get(b)
            .and_then(|f| f.layers[d.active_layer].motion)
            .unwrap_or_default();
        self.fields = [
            a as i32 + 1,
            b as i32 + 1,
            k.x,
            k.y,
            k.angle,
            k.scale,
            k.opacity,
            0,
        ]
        .map(|n| n.to_string());
        self.ease = k.easing;
        self.mode = Mode::Tween;
        self.open = true;
        self.error.clear();
    }
    fn apply(&self, d: &mut CanvasDocument, action: usize) -> Result<(), String> {
        let n = |i: usize| {
            self.fields[i]
                .trim()
                .parse::<i32>()
                .map_err(|_| "Use whole numbers".to_string())
        };
        let frame = |i| {
            n(i).and_then(|v| {
                if v > 0 {
                    Ok((v - 1) as usize)
                } else {
                    Err("Frames start at 1".into())
                }
            })
        };
        let to = frame(1)?;
        if action == 1 {
            return d.set_motion_key(to, None);
        }
        let n = |i| match self.mode {
            Mode::Tween if i == 7 => Ok(0),
            Mode::Tween | Mode::Camera => n(i),
            Mode::Shake if i == 7 => n(i),
            Mode::Float | Mode::Bounce if i == 3 => n(i),
            _ => Ok(if i == 5 || i == 6 { 100 } else { 0 }),
        };
        let key = Key {
            x: n(2)?,
            y: n(3)?,
            angle: n(4)?,
            scale: n(5)?,
            opacity: n(6)?,
            easing: self.ease,
        };
        if action == 0 {
            return d.set_motion_key(to, Some(key));
        }
        d.apply_motion(frame(0)?, to, self.mode, key, n(7)? as u32)
    }
    pub fn show(&mut self, ui: &mut KiwiUI, shared: &SharedStudioState) {
        if !self.open {
            return;
        }
        ui.modal_blocking = false;
        ui.draw_dim_overlay();
        let th = ui.theme();
        let win = Rect::new(
            (ui.buf.width as i32 - 312) / 2,
            ((ui.buf.height as i32 - 212) / 2).max(0),
            312,
            212,
        );
        let x = win.x + 8;
        let y = win.y;
        ui.panel(win);
        ui.titlebar(Rect::new(win.x + 2, y + 2, 308, 16), "MOTION");
        if ui.button(
            Rect::new(x + 282, y + 3, 14, 14),
            "X",
            None,
            false,
            true,
            Some("Close"),
        ) {
            self.open = false;
            *ui.focused_input = None;
            return;
        }
        for (i, m) in Mode::ALL.iter().enumerate() {
            if ui.button(
                Rect::new(x + i as i32 * 49, y + 23, 48, 16),
                m.label(),
                None,
                self.mode == *m,
                true,
                None,
            ) {
                *ui.focused_input = None;
                self.mode = *m;
                self.error.clear()
            }
        }
        let label = [
            "From", "To / key", "X px", "Y px", "Degrees", "Scale %", "Alpha %", "Shake px",
        ];
        let ids = [
            "mo_from", "mo_to", "mo_x", "mo_y", "mo_angle", "mo_scale", "mo_alpha", "mo_shake",
        ];
        for i in 0..8 {
            let xx = x + (i % 4) as i32 * 74;
            let yy = y + 45 + (i / 4) as i32 * 32;
            let used = match self.mode {
                Mode::Tween => i != 7,
                Mode::Camera => true,
                Mode::Spin => i < 2,
                Mode::Float | Mode::Bounce => i < 2 || i == 3,
                Mode::Shake => i < 2 || i == 7,
            };
            if !used {
                continue;
            }
            ui.buf.draw_text(xx, yy, label[i], th.text_dim);
            ui.text_input(
                ids[i],
                Rect::new(xx, yy + 10, 70, 15),
                &mut self.fields[i],
                "0",
                7,
            );
        }
        if matches!(self.mode, Mode::Spin | Mode::Tween | Mode::Camera) {
            ui.buf.draw_text(x, y + 116, "Easing", th.text_dim);
            if ui.button(
                Rect::new(x + 46, y + 111, 100, 16),
                self.ease.label(),
                None,
                false,
                true,
                Some("Cycle easing into the target key"),
            ) {
                let i = Ease::ALL.iter().position(|e| *e == self.ease).unwrap();
                self.ease = Ease::ALL[(i + 1) % Ease::ALL.len()];
            }
            let plot = Rect::new(x + 156, y + 109, 136, 21);
            ui.buf.fill_rect(plot, th.well_bg);
            let mut prev = 0;
            for px in 0..132 {
                let v = (self.ease.sample(px as f64 / 131.0) * 12.0).round() as i32;
                ui.buf.fill_rect(
                    Rect::new(
                        plot.x + 2 + px,
                        plot.y + 18 - v.max(prev),
                        1,
                        (v - prev).abs() + 1,
                    ),
                    th.accent,
                );
                prev = v;
            }
        }
        let (hint, detail) = match self.mode {
            Mode::Tween => (
                "Tween from first cel through saved keys.",
                "Set key stores offsets at To without baking.",
            ),
            Mode::Camera => (
                "Pan / zoom all layers of each frame.",
                "Positive X moves artwork right. Shake in px.",
            ),
            Mode::Spin => (
                "One clockwise turn around the artwork.",
                "Easing controls rotation speed.",
            ),
            Mode::Shake => (
                "Shake the first cel. Default amplitude 2 px.",
                "First and last frames are steady.",
            ),
            Mode::Float | Mode::Bounce => (
                "Move first cel vertically by Y (default -4).",
                "Use at least 4 frames for visible motion.",
            ),
        };
        ui.buf.draw_text(x, y + 135, hint, th.text);
        ui.buf.draw_text(x, y + 146, detail, th.text_dim);
        ui.buf.draw_text(
            x,
            y + 158,
            if self.mode == Mode::Camera {
                "Bake replaces all layers. Undo available."
            } else {
                "Bake replaces layer pixels. Extends timeline."
            },
            th.accent,
        );
        ui.buf.draw_text(x, y + 170, &self.error, th.status_err);
        for (i, label) in ["Set key", "Clear key", "Bake motion"].iter().enumerate() {
            if ui.button(
                Rect::new(x + i as i32 * 99, y + 180, 96, 18),
                label,
                None,
                i == 2,
                i == 2 || self.mode == Mode::Tween,
                None,
            ) {
                let mut g = shared.lock().unwrap();
                match g.apply_doc_change(|d| self.apply(d, i)) {
                    Ok(()) => {
                        self.open = false;
                        *ui.focused_input = None;
                    }
                    Err(e) => self.error = e,
                }
            }
        }
    }
}
