use crate::canvas::{
    motion::{Ease, Key, Mode, MotionPlan},
    CanvasDocument, RgbaColor, SharedStudioState,
};
use kiwiui::{KiwiUI, Rect};
use std::time::Instant;

#[derive(Default)]
pub struct Motion {
    pub open: bool,
    fields: [String; 8],
    mode: Mode,
    ease: Ease,
    error: String,
    preview: Preview,
    handle: Option<usize>,
    preview_page: bool,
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
        self.preview = Preview::default();
        self.handle = None;
        self.preview_page = false;
        self.open = true;
        self.error.clear();
    }
    fn params(&self, action: usize) -> Result<(usize, usize, Key, u32), String> {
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
            return Ok((0, to, Key::default(), 0));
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
        Ok((
            if action == 2 { frame(0)? } else { 0 },
            to,
            key,
            n(7)? as u32,
        ))
    }

    fn apply(&self, d: &mut CanvasDocument, action: usize) -> Result<(), String> {
        let (from, to, key, shake) = self.params(action)?;
        match action {
            0 => d.set_motion_key(to, Some(key)),
            1 => d.set_motion_key(to, None),
            _ => d.apply_motion(from, to, self.mode, key, shake),
        }
    }

    pub fn playing(&self) -> bool {
        self.open && self.preview.clock.is_some()
    }

    pub fn show(&mut self, ui: &mut KiwiUI, shared: &SharedStudioState) {
        if !self.open {
            return;
        }
        ui.modal_blocking = false;
        ui.draw_dim_overlay();
        let th = ui.theme();
        let wide = ui.buf.width >= 496;
        let width = if wide { 496 } else { 312 };
        let win = Rect::new(
            (ui.buf.width as i32 - width) / 2,
            (ui.buf.height as i32 - 200) / 2,
            width,
            200,
        );
        let x = win.x + 8;
        let y = win.y;
        ui.panel(win);
        ui.titlebar(
            Rect::new(win.x + 2, y + 2, width - 4, 16),
            "ANIMATION EDITOR",
        );
        if ui.button(
            Rect::new(x + width - 30, y + 3, 14, 14),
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
        if !wide
            && ui.button(
                Rect::new(x + 202, y + 3, 76, 14),
                if self.preview_page {
                    "Controls"
                } else {
                    "Preview"
                },
                None,
                false,
                true,
                None,
            )
        {
            self.preview_page = !self.preview_page;
            *ui.focused_input = None;
            self.preview.clock = None;
        }
        if !wide && self.preview_page {
            self.show_preview(ui, shared, x + 58, y);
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
        if matches!(self.mode, Mode::Spin | Mode::Camera | Mode::Tween) {
            if ui.button(
                Rect::new(x, y + 109, 108, 16),
                self.ease.label(),
                None,
                false,
                true,
                Some("Cycle timing presets"),
            ) {
                let i = Ease::ALL
                    .iter()
                    .position(|e| *e == self.ease)
                    .unwrap_or(Ease::ALL.len() - 1);
                self.ease = Ease::ALL[(i + 1) % Ease::ALL.len()];
            }
            if ui.button(
                Rect::new(x, y + 127, 108, 16),
                "Edit curve",
                None,
                matches!(self.ease, Ease::Bezier(_)),
                true,
                Some("Drag the two handles to shape timing"),
            ) {
                self.ease = Ease::Bezier([30, 0, 70, 100]);
            }
            ui.buf.draw_text(
                x,
                y + 148,
                if matches!(self.ease, Ease::Bezier(_)) {
                    "Drag handles"
                } else {
                    "Easing"
                },
                th.text_dim,
            );
            self.curve(ui, Rect::new(x + 112, y + 108, 182, 51));
        } else {
            ui.buf.draw_text(
                x,
                y + 118,
                match self.mode {
                    Mode::Shake => "Shake defaults to 2 px. Ends stay still.",
                    _ => "Y defaults to -4 px. Use at least 4 frames.",
                },
                th.text_dim,
            );
        }
        if wide {
            self.show_preview(ui, shared, x + 306, y);
        }
        let warning = if self.mode == Mode::Camera {
            "Bake replaces pixels on ALL layers."
        } else {
            "Bake replaces active layer pixels."
        };
        let msg = if self.error.is_empty() {
            warning
        } else {
            &self.error
        };
        ui.buf.draw_text(
            x,
            y + 163,
            msg,
            if self.error.is_empty() {
                th.accent
            } else {
                th.status_err
            },
        );
        for (i, label) in ["Set key", "Clear key", "Bake motion"].iter().enumerate() {
            if ui.button(
                Rect::new(x + i as i32 * 99, y + 176, 96, 18),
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

    fn show_preview(&mut self, ui: &mut KiwiUI, shared: &SharedStudioState, x: i32, y: i32) {
        let g = shared.lock().unwrap();
        let result = self.params(2).and_then(|(from, to, key, shake)| {
            self.preview.show(
                ui,
                x,
                y,
                &g.doc,
                Request {
                    revision: g.revision,
                    layer: g.doc.active_layer,
                    from,
                    to,
                    mode: self.mode,
                    key,
                    shake,
                },
            )
        });
        if let Err(e) = result {
            self.preview.clock = None;
            ui.buf
                .draw_text(x, y + 28, "Preview unavailable", ui.theme().text_dim);
            for (i, line) in e.as_bytes().chunks(24).enumerate() {
                ui.buf.draw_text(
                    x,
                    y + 46 + i as i32 * 11,
                    &String::from_utf8_lossy(line),
                    ui.theme().status_err,
                );
            }
        }
    }

    fn curve(&mut self, ui: &mut KiwiUI, r: Rect) {
        let th = ui.theme();
        ui.buf.fill_rect(r, th.well_bg);
        let (ox, oy) = (r.x + 6, r.y + 37);
        for dy in [0, 24] {
            ui.buf
                .fill_rect(Rect::new(ox, oy - dy, 170, 1), th.text_dim);
        }
        let (mx, my) = (ui.input.mouse_x, ui.input.mouse_y);
        let point = |a: i16, b: i16| {
            (
                ox + (a as i32 * 169 + 50) / 100,
                oy - (b as f64 * 0.24).round() as i32,
            )
        };
        if let Ease::Bezier(mut c) = self.ease {
            if ui.input.left_pressed && r.contains(mx, my) {
                self.handle = [0, 2].into_iter().min_by_key(|&i| {
                    let (x, y) = point(c[i], c[i + 1]);
                    (mx - x).pow(2) + (my - y).pow(2)
                });
                *ui.focused_input = None;
            }
            if let Some(i) = self.handle {
                c[i] = (((mx - ox) as f64 * 100. / 169.).round() as i32).clamp(0, 100) as i16;
                c[i + 1] = (((oy - my) as f64 / 0.24).round() as i32).clamp(-50, 150) as i16;
                self.ease = Ease::Bezier(c);
                if !ui.input.left_down {
                    self.handle = None;
                }
            }
            for i in [0, 2] {
                let (x, y) = point(c[i], c[i + 1]);
                let (a, b) = if i == 0 {
                    (ox, oy)
                } else {
                    (ox + 169, oy - 24)
                };
                for k in 0..=169 {
                    ui.buf
                        .put_pixel(a + (x - a) * k / 169, b + (y - b) * k / 169, th.text_dim);
                }
                ui.buf.fill_rect(Rect::new(x - 2, y - 2, 5, 5), th.text);
            }
        }
        let mut prev = oy;
        for dx in 0..170 {
            let y = oy - (self.ease.sample(dx as f64 / 169.) * 24.).round() as i32;
            ui.buf.fill_rect(
                Rect::new(ox + dx, y.min(prev), 1, (y - prev).abs() + 1),
                th.accent,
            );
            prev = y;
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Request {
    revision: u64,
    layer: usize,
    from: usize,
    to: usize,
    mode: Mode,
    key: Key,
    shake: u32,
}

#[derive(Default)]
struct Preview {
    plan: Option<(Request, MotionPlan)>,
    clock: Option<Instant>,
    elapsed: f64,
    slow: bool,
    onion: bool,
    scrubbing: bool,
    image: Option<(usize, bool, Vec<RgbaColor>)>,
}

impl Preview {
    fn show(
        &mut self,
        ui: &mut KiwiUI,
        x: i32,
        y: i32,
        d: &CanvasDocument,
        req: Request,
    ) -> Result<(), String> {
        if self.plan.as_ref().map(|p| p.0) != Some(req) {
            let plan = d.plan_motion(req.from, req.to, req.mode, req.key, req.shake)?;
            self.plan = Some((req, plan));
            self.image = None;
        }
        let plan = &self.plan.as_ref().unwrap().1;
        let times = &plan.starts;
        let n = times.len() - 1;
        let now = Instant::now();
        if let Some(t) = self.clock {
            self.elapsed +=
                now.duration_since(t).as_secs_f64() * if self.slow { 500. } else { 1000. };
            self.clock = Some(now);
        }
        self.elapsed %= times[n] as f64;
        let mut index = times.partition_point(|&v| v <= self.elapsed as u64) - 1;
        let th = ui.theme();
        let track = Rect::new(x, y + 149, 174, 10);
        let (mx, my) = (ui.input.mouse_x, ui.input.mouse_y);
        if ui.input.left_pressed && track.contains(mx, my) {
            self.scrubbing = true;
            *ui.focused_input = None;
        }
        if self.scrubbing {
            index = ((mx - x).clamp(0, 173) as usize * (n - 1) + 86) / 173;
            self.clock = None;
            self.elapsed = times[index] as f64;
            self.scrubbing = ui.input.left_down;
        }
        for (j, (dx, w, label, on)) in [
            (0, 22, "<", false),
            (24, 22, ">", false),
            (
                48,
                46,
                if self.clock.is_some() {
                    "Pause"
                } else {
                    "Play"
                },
                self.clock.is_some(),
            ),
            (96, 34, if self.slow { "0.5x" } else { "1x" }, self.slow),
            (132, 42, "Onion", self.onion),
        ]
        .into_iter()
        .enumerate()
        {
            if ui.button(
                Rect::new(x + dx, y + 176, w, 18),
                label,
                None,
                on,
                true,
                None,
            ) {
                *ui.focused_input = None;
                match j {
                    0 | 1 => {
                        index = if j == 0 {
                            (index + n - 1) % n
                        } else {
                            (index + 1) % n
                        };
                        self.clock = None;
                        self.elapsed = times[index] as f64;
                    }
                    2 => {
                        self.clock = if self.clock.is_some() {
                            None
                        } else {
                            Some(now)
                        }
                    }
                    3 => self.slow = !self.slow,
                    _ => self.onion = !self.onion,
                }
            }
        }
        ui.buf.fill_rect(track, th.well_bg);
        let pos = |i: usize| x + (i * 173 / (n - 1)) as i32;
        for i in 0..n {
            if i == 0
                || i == n - 1
                || (req.mode == Mode::Tween
                    && d.frames
                        .get(req.from + i)
                        .is_some_and(|f| f.layers[req.layer].motion.is_some()))
            {
                ui.buf
                    .fill_rect(Rect::new(pos(i), track.y + 3, 1, 4), th.text);
            }
        }
        ui.buf
            .fill_rect(Rect::new(pos(index) - 1, track.y, 3, 10), th.accent);
        ui.buf.draw_text(
            x,
            y + 163,
            &format!(
                "F{} / {}   {} ms",
                req.from + index + 1,
                req.to,
                times[index + 1] - times[index]
            ),
            th.text,
        );
        if !matches!(&self.image,Some((i,o,_)) if *i==index && *o==self.onion) {
            let mut pixels = plan.preview(d, index);
            if self.onion {
                for (other, red) in [
                    (index.checked_sub(1), true),
                    (Some(index + 1).filter(|&i| i < n), false),
                ] {
                    if let Some(i) = other {
                        for (p, ghost) in pixels.iter_mut().zip(plan.preview(d, i)) {
                            if ghost.a > 0 && *p != ghost {
                                let tint = if red {
                                    RgbaColor::new(255, 70, 100, ghost.a / 3)
                                } else {
                                    RgbaColor::new(60, 150, 255, ghost.a / 3)
                                };
                                *p = crate::canvas::blend_over(*p, tint);
                            }
                        }
                    }
                }
            }
            self.image = Some((index, self.onion, pixels));
        }
        let pixels = &self.image.as_ref().unwrap().2;
        let (w, h) = (d.width as i32, d.height as i32);
        let scale = (174. / w as f64).min(122. / h as f64);
        let scale = if scale >= 1. { scale.floor() } else { scale };
        let (dw, dh) = (
            ((w as f64 * scale) as i32).max(1),
            ((h as f64 * scale) as i32).max(1),
        );
        ui.buf.fill_rect(Rect::new(x, y + 23, 174, 122), th.well_bg);
        for py in 0..dh {
            for px in 0..dw {
                let (a, b) = (x + (174 - dw) / 2 + px, y + 23 + (122 - dh) / 2 + py);
                let v = if (px / 6 + py / 6) % 2 == 0 { 48 } else { 61 };
                ui.buf.put_pixel(a, b, RgbaColor::rgb(v, v, v));
                ui.buf
                    .put_pixel(a, b, pixels[((py * h / dh) * w + px * w / dw) as usize]);
            }
        }
        Ok(())
    }
}
