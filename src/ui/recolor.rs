use crate::canvas::{
    blend::blend_pixel,
    layer::with_opacity,
    parse_hex_color,
    recolor::{Ramp, PRESETS},
    CanvasDocument, ColorMode, RgbaColor, SharedStudioState,
};
use kiwiui::{KiwiUI, Rect};
use std::path::{Path, PathBuf};

#[derive(Default)]
pub struct Recolor {
    pub open: bool,
    from: String,
    to: String,
    width: u32,
    all: bool,
    frame: usize,
    status: String,
}
impl Recolor {
    pub fn begin(&mut self, d: &CanvasDocument, primary: RgbaColor) {
        *self = Self {
            open: true,
            from: primary.to_hex(),
            to: PRESETS[0].1.to_hex(),
            width: 30,
            frame: d.active_frame,
            ..Default::default()
        };
    }
    fn ramp(&self) -> Result<Ramp, String> {
        Ramp::new(
            parse_hex_color(&self.from).map_err(|_| "Invalid source hex")?,
            parse_hex_color(&self.to).map_err(|_| "Invalid target hex")?,
            self.width,
            self.all,
        )
    }
    fn preview(&mut self, ui: &mut KiwiUI, d: &CanvasDocument, area: Rect, after: bool) {
        let th = ui.theme();
        let ramp = self.ramp().ok();
        let f = &d.frames[self.frame];
        let w = d.width as i32;
        let h = d.height as i32;
        let fit = (area.w as f64 / w as f64).min(area.h as f64 / h as f64);
        let zoom = if fit >= 1. { fit.floor() } else { fit };
        let dw = ((w as f64 * zoom) as i32).max(1);
        let dh = ((h as f64 * zoom) as i32).max(1);
        let dest = Rect::new(
            area.x + (area.w - dw) / 2,
            area.y + (area.h - dh) / 2,
            dw,
            dh,
        );
        ui.sunken(area.inset(-2));
        let layers: Vec<_> = f
            .layers
            .iter()
            .enumerate()
            .filter(|(_, l)| d.effective_layer_visibility(l))
            .map(|(i, l)| (i, l, d.effective_layer_opacity(l)))
            .collect();
        let pick = !after && ui.hovered(dest);
        if pick {
            ui.set_tooltip("Click a midtone to pick the source color")
        }
        for y in 0..dh {
            for x in 0..dw {
                let index = ((y * h / dh) * w + x * w / dw) as usize;
                let (px, py) = (dest.x + x, dest.y + y);
                let mut out = RgbaColor::TRANSPARENT;
                let mut sample = None;
                for &(i, l, op) in &layers {
                    let mut p = l.pixels[index];
                    if p.a == 0 || op == 0 {
                        continue;
                    }
                    if (self.all || i == d.active_layer)
                        && !l.locked
                        && l.tiles.is_none()
                        && l.text.is_none()
                    {
                        sample = Some(p);
                        if after {
                            if let Some(r) = ramp {
                                p = r.map(p)
                            }
                        }
                    }
                    out = blend_pixel(out, with_opacity(p, op), l.blend);
                }
                if pick && ui.input.left_pressed && ui.input.mouse_x == px && ui.input.mouse_y == py
                {
                    if let Some(c) = sample {
                        self.from = c.to_hex();
                        self.status.clear()
                    }
                }
                ui.buf.put_pixel(
                    px,
                    py,
                    if (x / 5 + y / 5) % 2 == 0 {
                        th.panel_hi
                    } else {
                        th.panel_sh
                    },
                );
                ui.buf.put_pixel(px, py, out);
            }
        }
    }
    pub fn show(
        &mut self,
        ui: &mut KiwiUI,
        shared: &SharedStudioState,
    ) -> Option<Result<String, String>> {
        if !self.open {
            return None;
        }
        ui.modal_blocking = false;
        ui.draw_dim_overlay();
        let th = ui.theme();
        let win = Rect::new(
            (ui.buf.width as i32 - 316) / 2,
            (ui.buf.height as i32 - 200) / 2,
            316,
            200,
        );
        ui.panel(win);
        let x = win.x + 7;
        let y = win.y;
        ui.titlebar(Rect::new(win.x + 2, y + 2, 312, 16), "SMART RECOLOR");
        if ui.button(
            Rect::new(x + 287, y + 3, 14, 14),
            "X",
            None,
            false,
            true,
            Some("Cancel"),
        ) {
            self.open = false;
            *ui.focused_input = None;
            return None;
        }
        let mut g = shared.lock().unwrap();
        let d = &g.doc;
        let n = d.frames.len();
        self.frame = self.frame.min(n - 1);
        ui.buf.draw_text(x, y + 24, "Original", th.text_dim);
        ui.buf.draw_text(x + 111, y + 24, "Preview", th.text_dim);
        if ui.button(
            Rect::new(x + 52, y + 20, 16, 14),
            "<",
            None,
            false,
            n > 1,
            Some("Previous frame"),
        ) {
            self.frame = (self.frame + n - 1) % n;
        }
        if ui.button(
            Rect::new(x + 70, y + 20, 16, 14),
            ">",
            None,
            false,
            n > 1,
            Some("Next frame"),
        ) {
            self.frame = (self.frame + 1) % n;
        }
        ui.buf.draw_text(
            x + 161,
            y + 24,
            &format!("F{}", self.frame + 1),
            th.text_dim,
        );
        for (i, (name, c)) in PRESETS.iter().enumerate() {
            let row = y + 21 + i as i32 * 21;
            ui.draw_color_swatch(Rect::new(x + 218, row, 16, 16), *c, false);
            if ui.button(
                Rect::new(x + 237, row, 65, 16),
                name,
                None,
                self.to == c.to_hex(),
                true,
                Some("Preview this variant"),
            ) {
                self.to = c.to_hex();
                self.status.clear();
            }
        }
        for (i, (label, id, field)) in [
            ("From", "sr_from", &mut self.from),
            ("To", "sr_to", &mut self.to),
        ]
        .into_iter()
        .enumerate()
        {
            let left = x + i as i32 * 109;
            ui.buf.draw_text(left, y + 113, label, th.text);
            ui.draw_color_swatch(
                Rect::new(left + 26, y + 109, 14, 15),
                parse_hex_color(field).unwrap_or(RgbaColor::TRANSPARENT),
                false,
            );
            if ui
                .text_input(
                    id,
                    Rect::new(left + 42, y + 109, 64, 15),
                    field,
                    "#RRGGBB",
                    9,
                )
                .changed
            {
                self.status.clear()
            }
        }
        if ui.button(
            Rect::new(x + 218, y + 109, 84, 15),
            if self.all {
                "All layers"
            } else {
                "Active layer"
            },
            None,
            self.all,
            true,
            Some("Toggle scope. Skips locked, text and tilemap layers."),
        ) {
            self.all = !self.all;
            self.status.clear()
        }
        ui.buf.draw_text(x, y + 134, "Hue range", th.text);
        if ui.slider_u32(
            "sr_range",
            Rect::new(x + 60, y + 130, 121, 15),
            &mut self.width,
            0,
            180,
        ) {
            self.status.clear()
        }
        ui.buf.draw_text(
            x + 186,
            y + 134,
            &format!("{} deg", self.width),
            th.text_dim,
        );
        ui.buf.draw_text(x + 237, y + 134, "All frames", th.accent);
        self.preview(ui, d, Rect::new(x + 2, y + 38, 100, 64), false);
        self.preview(ui, d, Rect::new(x + 111, y + 38, 100, 64), true);
        let ramp = self.ramp().and_then(|r| {
            if d.color_mode == ColorMode::Grayscale {
                Err("Switch to RGBA to recolor grayscale art".into())
            } else if !self.all && !r.includes(d.active_layer_ref(), d.active_layer, d.active_layer)
            {
                Err("Pick an unlocked pixel layer or All layers".into())
            } else {
                Ok(r)
            }
        });
        if let Ok(r) = &ramp {
            for i in 0..9 {
                let c = r.sample_shade(i - 4);
                for (offset, color) in [(0, c), (156, r.map(c))] {
                    ui.buf
                        .fill_rect(Rect::new(x + offset + i * 16, y + 147, 16, 7), color);
                }
            }
            ui.buf.draw_text(x + 146, y + 147, ">", th.text_dim);
        }
        let msg = match &ramp {
            Err(e) => e.as_str(),
            Ok(_) if !self.status.is_empty() => &self.status,
            _ => "Click a midtone on the original to sample it.",
        };
        ui.buf.draw_text(
            x,
            y + 160,
            &msg.chars().take(50).collect::<String>(),
            if ramp.is_err() {
                th.status_err
            } else {
                th.text_dim
            },
        );
        let batch = ui.button(
            Rect::new(x, y + 175, 137, 18),
            "Export 4 variants",
            None,
            false,
            ramp.is_ok(),
            Some("Save four PNG sheets in a new folder. No project changes."),
        );
        let apply = ui.button(
            Rect::new(x + 220, y + 175, 82, 18),
            "Apply",
            None,
            true,
            ramp.is_ok(),
            Some("Apply across every frame in one undo step"),
        );
        if ui.button(
            Rect::new(x + 143, y + 175, 71, 18),
            "Cancel",
            None,
            false,
            true,
            None,
        ) {
            self.open = false;
            *ui.focused_input = None;
            return None;
        }
        let r = ramp.ok()?;
        if batch {
            let snapshot = d.clone();
            drop(g);
            let folder = rfd::FileDialog::new()
                .set_title("Choose parent folder for recolor sheets")
                .pick_folder()?;
            let result = export_variants(
                &snapshot,
                &folder,
                parse_hex_color(&self.from).ok()?,
                self.width,
                self.all,
            );
            return Some(match result {
                Ok(path) => {
                    self.open = false;
                    *ui.focused_input = None;
                    Ok(format!("Saved 4 sheets in {}", path.display()))
                }
                Err(e) => {
                    self.status = e.clone();
                    Err(e)
                }
            });
        }
        if apply {
            let mut count = 0;
            match g.apply_doc_change(|doc| {
                count = r.apply(doc)?;
                if count == 0 {
                    Err("No changes. Pick a different source or target.".into())
                } else {
                    Ok(())
                }
            }) {
                Ok(()) => {
                    self.open = false;
                    *ui.focused_input = None;
                    return Some(Ok(format!("Recolored {count} pixels across {n} frames")));
                }
                Err(e) => self.status = e,
            }
        }
        None
    }
}

fn export_variants(
    d: &CanvasDocument,
    parent: &Path,
    from: RgbaColor,
    width: u32,
    all: bool,
) -> Result<PathBuf, String> {
    let cols = (d.frames.len() as f64).sqrt().ceil() as u32;
    // Validate before creating files, including when one preset is the source.
    let test = Ramp::new(from, PRESETS[0].1, width, all)?;
    let other = Ramp::new(from, PRESETS[1].1, width, all)?;
    if !d.frames.iter().any(|f| {
        f.layers.iter().enumerate().any(|(i, l)| {
            test.includes(l, i, d.active_layer)
                && l.pixels
                    .iter()
                    .any(|&c| test.map(c) != c || other.map(c) != c)
        })
    }) {
        return Err("No matching pixels to export".into());
    }
    let frames: Vec<_> = (0..d.frames.len()).collect();
    let mut folder = None;
    for i in 1..=999 {
        let path = parent.join(format!("Pivxel-variants-{i:03}"));
        match std::fs::create_dir(&path) {
            Ok(()) => {
                folder = Some(path);
                break;
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e.to_string()),
        }
    }
    let dir = folder.ok_or("Choose another output folder")?;
    for (name, target) in PRESETS {
        let mut variant = d.clone();
        Ramp::new(from, target, width, all)?.apply(&mut variant)?;
        crate::export::export_sprite_sheet_frames_file(
            &variant,
            &frames,
            1,
            Some(cols),
            &dir.join(format!("{name}.png")),
            true,
        )?;
    }
    Ok(dir)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::StudioState;
    #[test]
    fn preview_then_apply() {
        let state = StudioState::new_shared();
        let source = RgbaColor::rgb(92, 174, 76);
        let mut modal = Recolor::default();
        let doc = crate::project::open_any(Path::new("ExampleAssets/sprite.pivxel")).unwrap();
        modal.begin(&doc, source);
        state.lock().unwrap().doc = doc.clone();
        let mut buf = kiwiui::PixelBuffer::new(320, 204);
        let mut us = kiwiui::UiState::default();
        let skin = kiwiui::SkinAtlas::new();
        let mut input = kiwiui::InputState::default();
        modal.show(&mut us.frame(&mut buf, &skin, &input), &state);
        assert_eq!(state.lock().unwrap().doc, doc);
        if std::env::var_os("PIVXEL_RECOLOR_CAPTURE").is_some() {
            let im = image::RgbaImage::from_raw(buf.width, buf.height, buf.pixels.clone()).unwrap();
            image::imageops::resize(&im, 960, 612, image::imageops::FilterType::Nearest)
                .save("target/recolor-preview.png")
                .unwrap();
        }
        input.left_pressed = true;
        input.mouse_x = 250;
        input.mouse_y = 185;
        assert!(modal
            .show(&mut us.frame(&mut buf, &skin, &input), &state)
            .unwrap()
            .is_ok());
        let mut s = state.lock().unwrap();
        assert_ne!(s.doc, doc);
        assert!(s.undo());
        assert_eq!(s.doc, doc);
    }
    #[test]
    fn batch_preserves_original_and_previous_exports() {
        let src = RgbaColor::rgb(255, 0, 0);
        let mut d = CanvasDocument::new_canvas(4, 4, src).unwrap();
        d.duplicate_frame();
        let root = std::env::temp_dir().join(format!(
            "pivxel-variants-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&root).unwrap();
        let first = export_variants(&d, &root, src, 20, false).unwrap();
        let second = export_variants(&d, &root, src, 20, false).unwrap();
        assert_ne!(first, second);
        for (name, c) in PRESETS {
            let img = image::open(first.join(format!("{name}.png")))
                .unwrap()
                .into_rgba8();
            assert_eq!(img.dimensions(), (8, 4));
            assert_eq!(img.get_pixel(6, 2).0, [c.r, c.g, c.b, c.a]);
            assert!(first.join(format!("{name}.json")).is_file());
        }
        assert_eq!(d.composite_pixel(0, 0, 0), Some(src));
        std::fs::remove_dir_all(root).unwrap();
    }
}
