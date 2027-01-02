//! Keyed transforms baked to editable pixel frames in a single document edit.
use super::{layer::with_opacity, CanvasDocument, RgbaColor};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Ease {
    #[default]
    Linear,
    EaseIn,
    EaseOut,
    EaseInOut,
    Bounce,
    Elastic,
    /// Two control points in percent, [x1,y1,x2,y2].
    Bezier([i16; 4]),
}
impl Ease {
    pub const ALL: [Self; 7] = [
        Self::Linear,
        Self::EaseIn,
        Self::EaseOut,
        Self::EaseInOut,
        Self::Bounce,
        Self::Elastic,
        Self::Bezier([30, 0, 70, 100]),
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::Linear => "Linear",
            Self::EaseIn => "Ease in",
            Self::EaseOut => "Ease out",
            Self::EaseInOut => "Ease in/out",
            Self::Bounce => "Bounce",
            Self::Elastic => "Elastic",
            Self::Bezier(_) => "Custom",
        }
    }
    pub(crate) fn sample(self, t: f64) -> f64 {
        if t <= 0. || t >= 1. {
            return t;
        }
        match self {
            Self::Bezier([x1, y1, x2, y2]) => {
                // Solve x(u) = elapsed time before sampling y(u).
                let cubic = |u: f64, a: i16, b: i16| {
                    let v = 1.0 - u;
                    0.03 * u * v * (v * a as f64 + u * b as f64) + u * u * u
                };
                let (mut lo, mut hi) = (0., 1.);
                for _ in 0..28 {
                    let u = (lo + hi) * 0.5;
                    if cubic(u, x1, x2) < t {
                        lo = u
                    } else {
                        hi = u
                    }
                }
                cubic((lo + hi) * 0.5, y1, y2)
            }
            Self::Linear => t,
            Self::EaseIn => t * t,
            Self::EaseOut => 1. - (1. - t).powi(2),
            Self::EaseInOut => t * t * (3. - 2. * t),
            Self::Bounce => {
                let q = t * 2.75;
                let (x, y) = if q < 1. {
                    (q, 0.)
                } else if q < 2. {
                    (q - 1.5, 0.75)
                } else if q < 2.5 {
                    (q - 2.25, 0.9375)
                } else {
                    (q - 2.625, 0.984375)
                };
                x * x + y
            }
            Self::Elastic => 1. - 2f64.powf(-10. * t) * (t * std::f64::consts::TAU / 0.3).cos(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Key {
    pub x: i32,
    pub y: i32,
    pub angle: i32,
    pub scale: i32,
    pub opacity: i32,
    pub easing: Ease,
}
impl Default for Key {
    fn default() -> Self {
        Self {
            x: 0,
            y: 0,
            angle: 0,
            scale: 100,
            opacity: 100,
            easing: Ease::Linear,
        }
    }
}
impl Key {
    fn validate(self) -> Result<(), String> {
        if let Ease::Bezier([x1, y1, x2, y2]) = self.easing {
            if ![x1, x2].iter().all(|v| (0..=100).contains(v))
                || ![y1, y2].iter().all(|v| (-50..=150).contains(v))
            {
                return Err("Curve handles out of range".into());
            }
        }
        if !(1..=1600).contains(&self.scale) {
            return Err("Scale must be 1-1600%".into());
        }
        if !(0..=100).contains(&self.opacity) {
            return Err("Opacity must be 0-100%".into());
        }
        if [self.x, self.y, self.angle]
            .iter()
            .any(|n| n.unsigned_abs() > 32767)
        {
            return Err("Offset or angle exceeds 32767".into());
        }
        Ok(())
    }
    fn between(self, b: Self, t: f64) -> Self {
        let t = b.easing.sample(t);
        let mix = |a: i32, b: i32| (a as f64 + (b as f64 - a as f64) * t).round() as i32;
        Self {
            x: mix(self.x, b.x),
            y: mix(self.y, b.y),
            angle: mix(self.angle, b.angle),
            scale: mix(self.scale, b.scale).max(1),
            opacity: mix(self.opacity, b.opacity).clamp(0, 100),
            easing: b.easing,
        }
    }
    fn render(self, src: &[RgbaColor], w: i32, h: i32, center: (f64, f64)) -> Vec<RgbaColor> {
        let (s, c) = (self.angle as f64).to_radians().sin_cos();
        let k = 100. / self.scale as f64;
        let (cx, cy) = center;
        let alpha = ((self.opacity * 255 + 50) / 100) as u8;
        let mut out = vec![RgbaColor::TRANSPARENT; src.len()];
        for y in 0..h {
            for x in 0..w {
                let dx = (x - self.x) as f64 - cx;
                let dy = (y - self.y) as f64 - cy;
                let u = (cx + k * (c * dx + s * dy)).round() as i32;
                let v = (cy + k * (-s * dx + c * dy)).round() as i32;
                if (0..w).contains(&u) && (0..h).contains(&v) {
                    out[(y * w + x) as usize] = with_opacity(src[(v * w + u) as usize], alpha)
                }
            }
        }
        out
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    #[default]
    Tween,
    Camera,
    Float,
    Bounce,
    Spin,
    Shake,
}
impl Mode {
    pub const ALL: [Self; 6] = [
        Self::Tween,
        Self::Camera,
        Self::Float,
        Self::Bounce,
        Self::Spin,
        Self::Shake,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::Tween => "Tween",
            Self::Camera => "Camera",
            Self::Float => "Float",
            Self::Bounce => "Bounce",
            Self::Spin => "Spin",
            Self::Shake => "Shake",
        }
    }
}
pub(crate) struct MotionPlan {
    from: usize,
    mode: Mode,
    pivot: (f64, f64),
    poses: Vec<Key>,
    pub starts: Vec<u64>,
}

impl MotionPlan {
    fn render(&self, d: &CanvasDocument, offset: usize, j: usize) -> Option<Vec<RgbaColor>> {
        let camera = self.mode == Mode::Camera;
        if offset == 0 || (!camera && j != d.active_layer) {
            return None;
        }
        let src = if camera {
            (self.from + offset).min(d.frames.len() - 1)
        } else {
            self.from
        };
        Some(self.poses[offset].render(
            &d.frames[src].layers[j].pixels,
            d.width as i32,
            d.height as i32,
            self.pivot,
        ))
    }

    pub fn preview(&self, d: &CanvasDocument, offset: usize) -> Vec<RgbaColor> {
        let mut frame = d.frames[(self.from + offset).min(d.frames.len() - 1)].clone();
        for (j, l) in frame.layers.iter_mut().enumerate() {
            if let Some(pixels) = self.render(d, offset, j) {
                l.pixels = pixels;
            }
        }
        d.composite_layers(&frame.layers)
    }
}

impl CanvasDocument {
    pub fn set_motion_key(&mut self, i: usize, key: Option<Key>) -> Result<(), String> {
        if let Some(k) = key {
            k.validate()?;
            self.extend_motion(i)?;
        }
        let l = self
            .frames
            .get_mut(i)
            .and_then(|f| f.layers.get_mut(self.active_layer))
            .ok_or("Frame out of range")?;
        if l.locked {
            return Err("Layer is locked".into());
        }
        if key.is_some() && (l.tiles.is_some() || l.text.is_some() || l.link_group.is_some()) {
            return Err("Use an unlinked pixel layer".into());
        }
        l.motion = key;
        Ok(())
    }
    /// Source artwork is sampled once, never from a resampled intermediate.
    pub(crate) fn plan_motion(
        &self,
        from: usize,
        to: usize,
        mode: Mode,
        end: Key,
        shake: u32,
    ) -> Result<MotionPlan, String> {
        end.validate()?;
        self.check_extension(to)?;
        if from >= to || from >= self.frames.len() {
            return Err("Choose a valid start and later end".into());
        }
        if shake > 512 {
            return Err("Shake must be 0-512 px".into());
        }
        let li = self.active_layer;
        let camera = mode == Mode::Camera;
        let source = &self.frames[from].layers[li];
        let (w, h) = (self.width as i32, self.height as i32);
        let mut bounds = (w, h, -1, -1);
        for (i, p) in source.pixels.iter().enumerate() {
            if p.a != 0 {
                let (x, y) = (i as i32 % w, i as i32 / w);
                bounds = (
                    bounds.0.min(x),
                    bounds.1.min(y),
                    bounds.2.max(x),
                    bounds.3.max(y),
                );
            }
        }
        if !camera && bounds.2 < 0 {
            return Err("First frame layer is empty".into());
        }
        let pivot = if camera {
            ((w - 1) as f64 / 2., (h - 1) as f64 / 2.)
        } else {
            (
                (bounds.0 + bounds.2) as f64 / 2.,
                (bounds.1 + bounds.3) as f64 / 2.,
            )
        };
        let last = self.frames.len() - 1;
        for f in &self.frames[from..=to.min(last)] {
            for (j, l) in f.layers.iter().enumerate() {
                if !camera && j != li {
                    continue;
                }
                if l.locked || l.tiles.is_some() || l.text.is_some() || l.link_group.is_some() {
                    return Err("Use unlocked, unlinked pixel layers".into());
                }
            }
        }
        let mut poses = vec![Key::default()];
        let mut times = vec![0u64];
        for i in from..to {
            times.push(times.last().unwrap() + self.frame_duration_ms(i.min(last)).max(1) as u64);
        }
        let total = *times.last().unwrap() as f64;
        let mut keys = vec![(0, Key::default())];
        if mode == Mode::Tween {
            for i in from + 1..to.min(self.frames.len()) {
                if let Some(key) = self.frames[i].layers[li].motion {
                    key.validate()?;
                    keys.push((i - from, key));
                }
            }
        }
        keys.push((to - from, end));
        let mut segment = 0;
        for i in 1..=to - from {
            while i > keys[segment + 1].0 {
                segment += 1
            }
            let (a, start) = keys[segment];
            let (b, finish) = keys[segment + 1];
            let t = times[i] as f64 / total;
            let phase = t * std::f64::consts::TAU;
            let amount = if end.y == 0 { -4 } else { end.y };
            let mut pose = match mode {
                Mode::Tween | Mode::Camera => start.between(
                    finish,
                    (times[i] - times[a]) as f64 / (times[b] - times[a]) as f64,
                ),
                Mode::Spin => Key {
                    angle: (360. * end.easing.sample(t)).round() as i32,
                    ..Key::default()
                },
                Mode::Float => Key {
                    y: (amount as f64 * phase.sin()).round() as i32,
                    ..Key::default()
                },
                Mode::Bounce => Key {
                    y: (amount as f64 * 4. * t * (1. - t)).round() as i32,
                    ..Key::default()
                },
                Mode::Shake => Key::default(),
            };
            if (camera || mode == Mode::Shake) && i < to - from {
                let r = if mode == Mode::Shake && shake == 0 {
                    2.
                } else {
                    shake as f64
                };
                pose.x += (r * (i as f64 * 2.4).sin()).round() as i32;
                pose.y += (r * (i as f64 * 3.7).cos()).round() as i32;
            }
            poses.push(pose);
        }
        times.push(times.last().unwrap() + self.frame_duration_ms(to.min(last)).max(1) as u64);
        Ok(MotionPlan {
            from,
            mode,
            pivot,
            poses,
            starts: times,
        })
    }

    pub fn apply_motion(
        &mut self,
        from: usize,
        to: usize,
        mode: Mode,
        end: Key,
        shake: u32,
    ) -> Result<(), String> {
        let plan = self.plan_motion(from, to, mode, end, shake)?;
        self.extend_motion(to)?;
        let li = self.active_layer;
        if mode == Mode::Tween {
            self.frames[from].layers[li].motion = Some(Key::default());
            self.frames[to].layers[li].motion = Some(end);
        }
        for i in from + 1..=to {
            for j in 0..self.frames[i].layers.len() {
                if let Some(pixels) = plan.render(self, i - from, j) {
                    let l = &mut self.frames[i].layers[j];
                    l.pixels = pixels;
                    if !matches!(mode, Mode::Tween | Mode::Camera) {
                        l.motion = None;
                    }
                }
            }
        }
        Ok(())
    }

    fn check_extension(&self, to: usize) -> Result<(), String> {
        if to >= self.frames.len() {
            let extra = to - (self.frames.len() - 1);
            let per = self.width as u64 * self.height as u64 * self.frames[0].layers.len() as u64;
            if extra > 240 || per.saturating_mul(extra as u64) > 16_777_216 {
                return Err("Too many new frames for one edit".into());
            }
        }
        Ok(())
    }

    fn extend_motion(&mut self, to: usize) -> Result<(), String> {
        self.check_extension(to)?;
        if to >= self.frames.len() {
            let extra = to + 1 - self.frames.len();
            let active = self.active_frame;
            self.active_frame = self.frames.len() - 1;
            for _ in 0..extra {
                self.duplicate_frame();
            }
            self.active_frame = active;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::StudioState;
    fn sprite() -> CanvasDocument {
        let mut d = CanvasDocument::new_canvas(12, 8, RgbaColor::TRANSPARENT).unwrap();
        d.set_pixel(1, 4, RgbaColor::WHITE);
        d
    }
    #[test]
    fn preview_matches_every_baked_frame() {
        let mut d = sprite();
        d.duplicate_frame();
        d.set_pixel(2, 4, RgbaColor::WHITE);
        d.set_frame_duration(0, 200).unwrap();
        d.set_frame_duration(1, 80).unwrap();
        d.set_motion_key(
            1,
            Some(Key {
                x: 3,
                ..Key::default()
            }),
        )
        .unwrap();
        let original = d.clone();
        let end = Key {
            x: 6,
            y: 2,
            angle: 25,
            easing: Ease::Bezier([30, -40, 70, 145]),
            ..Key::default()
        };
        for mode in Mode::ALL {
            let plan = d.plan_motion(0, 6, mode, end, 1).unwrap();
            assert_eq!(plan.starts, [0, 200, 280, 360, 440, 520, 600, 680]);
            let mut baked = d.clone();
            baked.apply_motion(0, 6, mode, end, 1).unwrap();
            for i in 0..=6 {
                assert_eq!(
                    plan.preview(&d, i),
                    baked.composite_frame(i).unwrap(),
                    "{mode:?} {i}"
                );
            }
            assert_eq!(d, original);
        }
    }

    #[test]
    fn custom_timing_roundtrips_and_uses_time_axis() {
        let curve = Ease::Bezier([10, 10, 85, 85]);
        for i in 1..100 {
            let t = i as f64 / 100.;
            assert!((curve.sample(t) - t).abs() < 1e-7);
        }
        assert!(Ease::Bezier([25, 150, 75, 150]).sample(0.5) > 1.);
        let key = Key {
            easing: curve,
            ..Key::default()
        };
        assert_eq!(
            serde_json::from_str::<Key>(&serde_json::to_string(&key).unwrap()).unwrap(),
            key
        );
        assert_eq!(
            serde_json::from_str::<Ease>(r#""ease_in""#).unwrap(),
            Ease::EaseIn
        );
        assert!(Key {
            easing: Ease::Bezier([101, 0, 90, 100]),
            ..key
        }
        .validate()
        .is_err());
    }

    #[test]
    fn set_future_key_and_bake() {
        let mut d = sprite();
        d.set_motion_key(
            4,
            Some(Key {
                x: 6,
                ..Key::default()
            }),
        )
        .unwrap();
        assert_eq!(d.frames.len(), 5);
        d.apply_motion(0, 8, Mode::Tween, Key::default(), 0)
            .unwrap();
        assert_eq!(d.composite_pixel(4, 7, 4), Some(RgbaColor::WHITE));
        assert_eq!(d.composite_pixel(8, 1, 4), Some(RgbaColor::WHITE));
        assert!(d.set_motion_key(usize::MAX, Some(Key::default())).is_err());
    }

    #[test]
    fn keyframes_and_timing() {
        let mut d = sprite();
        d.apply_motion(
            0,
            4,
            Mode::Tween,
            Key {
                x: 8,
                ..Default::default()
            },
            0,
        )
        .unwrap();
        assert_eq!(d.composite_pixel(2, 5, 4), Some(RgbaColor::WHITE));
        d.set_motion_key(
            2,
            Some(Key {
                x: 4,
                y: -2,
                ..Default::default()
            }),
        )
        .unwrap();
        d.set_frame_duration(0, Some(300)).unwrap();
        d.set_frame_duration(1, Some(100)).unwrap();
        d.apply_motion(
            0,
            4,
            Mode::Tween,
            Key {
                x: 8,
                opacity: 0,
                ..Default::default()
            },
            0,
        )
        .unwrap();
        assert_eq!(d.composite_pixel(1, 4, 2), Some(RgbaColor::WHITE));
        assert_eq!(d.composite_pixel(2, 5, 2), Some(RgbaColor::WHITE));
        assert_eq!(d.composite_pixel(4, 9, 4).unwrap().a, 0);
        let bytes = crate::project::encode_binary_project(&d).unwrap();
        assert_eq!(
            crate::project::decode_binary_project(&bytes)
                .unwrap()
                .frames,
            d.frames
        );
    }
    #[test]
    fn motion_undo_and_rejection() {
        let mut s = StudioState::default();
        s.doc = sprite();
        let orig = s.doc.clone();
        s.apply_doc_change(|d| d.apply_motion(0, 7, Mode::Spin, Key::default(), 0))
            .unwrap();
        assert!(s.undo());
        assert_eq!(orig, s.doc);
        s.doc.frames[0].layers[0].locked = true;
        assert!(s
            .apply_doc_change(|d| d.apply_motion(0, 4, Mode::Tween, Key::default(), 0))
            .is_err());
        assert_eq!(s.doc.frames.len(), 1);
    }
    #[test]
    fn camera_keeps_distinct_art() {
        let mut d = sprite();
        d.duplicate_frame();
        d.set_pixel(3, 4, RgbaColor::BLACK);
        d.apply_motion(
            0,
            1,
            Mode::Camera,
            Key {
                x: 1,
                ..Default::default()
            },
            0,
        )
        .unwrap();
        assert_eq!(d.composite_pixel(1, 4, 4), Some(RgbaColor::BLACK));
        for e in Ease::ALL {
            assert_eq!(e.sample(0.), 0.);
            assert_eq!(e.sample(1.), 1.);
        }
    }
}
