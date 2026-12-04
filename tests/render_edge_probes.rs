use pivxel::ui::layout::*;
use std::time::Duration;

use pivxel::app::PivxelApp;
use pivxel::canvas::{bresenham_line, CanvasDocument, RgbaColor, StudioState, ToolKind};
use pivxel::ui::pixui::SimpleKey;
use pivxel::ui::renderer::WgpuBlitCore;
use pivxel::ui::{ExportMode, McpStatus};

const CHECKER_LIGHT: RgbaColor = RgbaColor::new(192, 188, 200, 255);
const CHECKER_DARK: RgbaColor = RgbaColor::new(144, 140, 154, 255);

fn make_app_with_canvas(w: u32, h: u32) -> PivxelApp {
    let state = StudioState::new_shared();
    {
        let mut guard = state.lock().expect("lock studio state");
        guard.doc =
            CanvasDocument::new_canvas(w, h, RgbaColor::TRANSPARENT).expect("create test canvas");
        guard.history.clear();
        guard.revision = 0;
    }
    PivxelApp::new(state, McpStatus::Off, None)
}

fn fb_pixel(app: &PivxelApp, x: i32, y: i32) -> RgbaColor {
    let fb = app.framebuffer();
    assert!(
        x >= 0 && y >= 0 && (x as u32) < fb.width && (y as u32) < fb.height,
        "fb_pixel out of bounds: ({}, {}) for {}x{}",
        x,
        y,
        fb.width,
        fb.height
    );
    let idx = ((y as u32 * fb.width + x as u32) * 4) as usize;
    RgbaColor::new(
        fb.pixels[idx],
        fb.pixels[idx + 1],
        fb.pixels[idx + 2],
        fb.pixels[idx + 3],
    )
}

fn is_checkerboard_color(c: RgbaColor) -> bool {
    c == CHECKER_LIGHT || c == CHECKER_DARK
}

fn canvas_avail_rect(app: &PivxelApp) -> (i32, i32, i32, i32) {
    let fb = app.framebuffer();
    let w = fb.width as i32;
    let h = fb.height as i32;
    use pivxel::ui::layout::*;
    let mid_h = (h - CONTENT_Y - TIMELINE_H - STATUS_H).max(16);
    let canvas_w = (w - LEFT_W - RIGHT_W).max(16);
    (LEFT_W, CONTENT_Y, canvas_w, mid_h)
}

fn canvas_origin_and_zoom(app: &PivxelApp) -> (f32, f32, f32) {
    let (doc_w, doc_h) = {
        let guard = app.shared_state.lock().expect("lock studio state");
        (guard.doc.width, guard.doc.height)
    };
    let (ax, ay, aw, ah) = canvas_avail_rect(app);
    let zoom = app.viewport.zoom;
    let center_x = ax as f32 + aw as f32 * 0.5;
    let center_y = ay as f32 + ah as f32 * 0.5;
    let canvas_x = (center_x + app.viewport.pan.x - (doc_w as f32 * zoom) * 0.5).floor();
    let canvas_y = (center_y + app.viewport.pan.y - (doc_h as f32 * zoom) * 0.5).floor();
    (canvas_x, canvas_y, zoom)
}

fn cell_center_logical(app: &PivxelApp, px: i32, py: i32) -> (i32, i32) {
    let (cx, cy, zoom) = canvas_origin_and_zoom(app);
    (
        (cx + (px as f32 + 0.5) * zoom).floor() as i32,
        (cy + (py as f32 + 0.5) * zoom).floor() as i32,
    )
}

fn click_logical(app: &mut PivxelApp, pw: u32, ph: u32, lx: i32, ly: i32) {
    app.input_mut().mouse_x = lx;
    app.input_mut().mouse_y = ly;
    app.input_mut().left_pressed = true;
    app.input_mut().left_down = false;
    app.input_mut().left_released = true;
    app.render_ui_frame(pw, ph);
}

fn tap_at_cell(app: &mut PivxelApp, pw: u32, ph: u32, px: i32, py: i32) -> (i32, i32) {
    let (sx, sy) = cell_center_logical(app, px, py);
    click_logical(app, pw, ph, sx, sy);
    (sx, sy)
}

fn press_at_cell(app: &mut PivxelApp, pw: u32, ph: u32, px: i32, py: i32) -> (i32, i32) {
    let (sx, sy) = cell_center_logical(app, px, py);
    app.input_mut().mouse_x = sx;
    app.input_mut().mouse_y = sy;
    app.input_mut().left_pressed = true;
    app.input_mut().left_down = true;
    app.input_mut().left_released = false;
    app.render_ui_frame(pw, ph);
    (sx, sy)
}

fn drag_to_cell(app: &mut PivxelApp, pw: u32, ph: u32, px: i32, py: i32) -> (i32, i32) {
    let (sx, sy) = cell_center_logical(app, px, py);
    app.input_mut().mouse_x = sx;
    app.input_mut().mouse_y = sy;
    app.input_mut().left_pressed = false;
    app.input_mut().left_down = true;
    app.input_mut().left_released = false;
    app.render_ui_frame(pw, ph);
    (sx, sy)
}

fn release_left(app: &mut PivxelApp, pw: u32, ph: u32) {
    app.input_mut().left_pressed = false;
    app.input_mut().left_down = false;
    app.input_mut().left_released = true;
    app.render_ui_frame(pw, ph);
}

#[test]
fn edge_pixels_0_0_and_w_minus_1_h_minus_1_and_1x1_canvas() {
    let (pw, ph) = (1200, 760);

    // 1. 1x1 canvas
    let mut app_1x1 = make_app_with_canvas(1, 1);
    app_1x1.viewport.show_grid = false;
    app_1x1.render_ui_frame(pw, ph);
    let red = RgbaColor::rgb(250, 40, 40);
    app_1x1.shared_state.lock().unwrap().primary_color = red;
    let (sx, sy) = tap_at_cell(&mut app_1x1, pw, ph, 0, 0);
    assert_eq!(
        app_1x1.shared_state.lock().unwrap().doc.get_pixel(0, 0),
        Some(red)
    );
    assert_eq!(fb_pixel(&app_1x1, sx, sy), red);

    // 2. 8x8 canvas corners (0,0) and (7,7)
    let mut app = make_app_with_canvas(8, 8);
    app.viewport.show_grid = false;
    app.render_ui_frame(pw, ph);
    let blue = RgbaColor::rgb(20, 120, 250);
    app.shared_state.lock().unwrap().primary_color = red;
    let (c0x, c0y) = tap_at_cell(&mut app, pw, ph, 0, 0);
    app.shared_state.lock().unwrap().primary_color = blue;
    let (c7x, c7y) = tap_at_cell(&mut app, pw, ph, 7, 7);
    assert_eq!(fb_pixel(&app, c0x, c0y), red);
    assert_eq!(fb_pixel(&app, c7x, c7y), blue);
    {
        let g = app.shared_state.lock().unwrap();
        assert_eq!(g.doc.get_pixel(0, 0), Some(red));
        assert_eq!(g.doc.get_pixel(7, 7), Some(blue));
    }

    // 3. 128x128 canvas at zoom = 2.0 (fits inside 404x316 avail_rect)
    let mut app_big = make_app_with_canvas(128, 128);
    app_big.viewport.show_grid = false;
    app_big.render_ui_frame(pw, ph);
    app_big.shared_state.lock().unwrap().primary_color = red;
    let (b0x, b0y) = tap_at_cell(&mut app_big, pw, ph, 0, 0);
    app_big.shared_state.lock().unwrap().primary_color = blue;
    let (bmx, bmy) = tap_at_cell(&mut app_big, pw, ph, 127, 127);
    // Move cursor to (64, 64) so the 2x2 hover reticle doesn't cover the 2x2 cell at (127, 127)
    let (midx, midy) = cell_center_logical(&app_big, 64, 64);
    app_big.input_mut().mouse_x = midx;
    app_big.input_mut().mouse_y = midy;
    app_big.render_ui_frame(pw, ph);
    assert_eq!(
        app_big.shared_state.lock().unwrap().doc.get_pixel(0, 0),
        Some(red)
    );
    assert_eq!(
        app_big.shared_state.lock().unwrap().doc.get_pixel(127, 127),
        Some(blue)
    );
    assert_eq!(fb_pixel(&app_big, b0x, b0y), red);
    assert_eq!(fb_pixel(&app_big, bmx, bmy), blue);
}

#[test]
fn out_of_bounds_drag_leaving_and_reentering_canvas_and_panel_release() {
    let (pw, ph) = (1200, 760);
    let mut app = make_app_with_canvas(8, 8);
    app.viewport.show_grid = false;
    app.render_ui_frame(pw, ph);

    let red = RgbaColor::rgb(230, 50, 50);
    app.shared_state.lock().unwrap().primary_color = red;

    // Start inside canvas at (1, 1), drag left out of canvas pixels into workspace (-2, 1),
    // move down to (-2, 5) while still in avail_rect, then re-enter at (1, 5), and release outside avail_rect.
    press_at_cell(&mut app, pw, ph, 1, 1);
    drag_to_cell(&mut app, pw, ph, -2, 1);
    drag_to_cell(&mut app, pw, ph, -2, 5);
    drag_to_cell(&mut app, pw, ph, 1, 5);

    // Move cursor over palette panel (x=10, y=100) and release mouse button there
    app.input_mut().mouse_x = 10;
    app.input_mut().mouse_y = 100;
    app.input_mut().left_pressed = false;
    app.input_mut().left_down = false;
    app.input_mut().left_released = true;
    app.render_ui_frame(pw, ph);

    assert!(!app.tool_ctrl.is_stroke_active());
    {
        let g = app.shared_state.lock().unwrap();
        assert_eq!(g.doc.get_pixel(1, 1), Some(red));
        assert_eq!(g.doc.get_pixel(0, 1), Some(red));
        assert_eq!(g.doc.get_pixel(0, 5), Some(red));
        assert_eq!(g.doc.get_pixel(1, 5), Some(red));
        // Cells along x=0 between y=2..=4 must NOT be painted!
        for y in 2..=4 {
            assert_eq!(
                g.doc.get_pixel(0, y),
                Some(RgbaColor::TRANSPARENT),
                "unexpected paint at (0, {})",
                y
            );
        }
        assert_eq!(g.history.undo_len(), 1);
    }

    // Verify framebuffer matches
    let (s05x, s05y) = cell_center_logical(&app, 0, 5);
    let (s03x, s03y) = cell_center_logical(&app, 0, 3);
    assert_eq!(fb_pixel(&app, s05x, s05y), red);
    assert!(is_checkerboard_color(fb_pixel(&app, s03x, s03y)));
}

#[test]
fn bucket_fill_transparent_opaque_and_transparent_erase() {
    let (pw, ph) = (1200, 760);
    let mut app = make_app_with_canvas(8, 8);
    app.viewport.show_grid = false;
    app.render_ui_frame(pw, ph);

    let wall = RgbaColor::rgb(200, 40, 40);
    let fill_blue = RgbaColor::rgb(30, 100, 230);
    let ring_green = RgbaColor::rgb(30, 210, 90);

    // Build a hollow 5x5 ring from (1,1)..=(5,5) enclosing transparent interior (2..=4, 2..=4)
    {
        let mut g = app.shared_state.lock().unwrap();
        for x in 1..=5 {
            g.doc.set_pixel(x, 1, wall);
            g.doc.set_pixel(x, 5, wall);
        }
        for y in 1..=5 {
            g.doc.set_pixel(1, y, wall);
            g.doc.set_pixel(5, y, wall);
        }
        g.revision += 1;
    }
    app.render_ui_frame(pw, ph);

    app.active_tool = ToolKind::BucketFill;
    app.shared_state.lock().unwrap().primary_color = fill_blue;

    // 1. BucketFill inside transparent interior (3,3) -> fills interior only, exterior (0,0) untouched
    let (ix, iy) = tap_at_cell(&mut app, pw, ph, 3, 3);
    let (ox, oy) = cell_center_logical(&app, 0, 0);
    assert_eq!(fb_pixel(&app, ix, iy), fill_blue);
    assert!(is_checkerboard_color(fb_pixel(&app, ox, oy)));

    // 2. BucketFill same color on (3,3) -> no-op, no extra undo step
    let undo_before = app.shared_state.lock().unwrap().history.undo_len();
    tap_at_cell(&mut app, pw, ph, 3, 3);
    assert_eq!(
        app.shared_state.lock().unwrap().history.undo_len(),
        undo_before
    );

    // 3. BucketFill on opaque wall (1,1) -> recolors ring green on same frame
    app.shared_state.lock().unwrap().primary_color = ring_green;
    let (wx, wy) = tap_at_cell(&mut app, pw, ph, 1, 1);
    assert_eq!(fb_pixel(&app, wx, wy), ring_green);
    assert_eq!(fb_pixel(&app, ix, iy), fill_blue);

    // 4. BucketFill with TRANSPARENT color at (3,3) -> erases interior back to checkerboard same frame
    app.shared_state.lock().unwrap().primary_color = RgbaColor::TRANSPARENT;
    tap_at_cell(&mut app, pw, ph, 3, 3);
    assert!(is_checkerboard_color(fb_pixel(&app, ix, iy)));
    assert_eq!(fb_pixel(&app, wx, wy), ring_green);
}

#[test]
fn fast_diagonal_bresenham_pencil_and_eraser() {
    let (pw, ph) = (1200, 760);
    let mut app = make_app_with_canvas(8, 8);
    app.viewport.show_grid = false;
    app.render_ui_frame(pw, ph);

    let yellow = RgbaColor::rgb(250, 210, 20);
    app.shared_state.lock().unwrap().primary_color = yellow;

    press_at_cell(&mut app, pw, ph, 0, 0);
    drag_to_cell(&mut app, pw, ph, 7, 5);
    release_left(&mut app, pw, ph);

    let line = bresenham_line(0, 0, 7, 5);
    for &(px, py) in &line {
        assert_eq!(
            app.shared_state.lock().unwrap().doc.get_pixel(px, py),
            Some(yellow)
        );
        let (sx, sy) = cell_center_logical(&app, px, py);
        assert_eq!(fb_pixel(&app, sx, sy), yellow);
    }

    // Fast diagonal Eraser back from (7, 5) to (0, 0)
    app.active_tool = ToolKind::Eraser;
    press_at_cell(&mut app, pw, ph, 7, 5);
    drag_to_cell(&mut app, pw, ph, 0, 0);
    release_left(&mut app, pw, ph);

    for &(px, py) in &line {
        assert_eq!(
            app.shared_state.lock().unwrap().doc.get_pixel(px, py),
            Some(RgbaColor::TRANSPARENT)
        );
        let (sx, sy) = cell_center_logical(&app, px, py);
        assert!(is_checkerboard_color(fb_pixel(&app, sx, sy)));
    }
}

#[test]
fn eyedropper_transparent_vs_opaque_and_right_click_pans() {
    let (pw, ph) = (1200, 760);
    let mut app = make_app_with_canvas(8, 8);
    app.viewport.show_grid = false;

    let red = RgbaColor::rgb(235, 35, 45);
    let blue = RgbaColor::rgb(35, 95, 245);
    {
        let mut g = app.shared_state.lock().unwrap();
        g.doc.set_pixel(1, 1, red);
        g.doc.set_pixel(3, 3, blue);
        g.revision += 1;
    }
    app.render_ui_frame(pw, ph);
    app.active_tool = ToolKind::Eyedropper;

    // Press on opaque (1,1) -> red
    press_at_cell(&mut app, pw, ph, 1, 1);
    assert_eq!(app.shared_state.lock().unwrap().primary_color, red);

    // Drag across transparent (2,2) -> preserves red
    drag_to_cell(&mut app, pw, ph, 2, 2);
    assert_eq!(app.shared_state.lock().unwrap().primary_color, red);

    // Drag onto opaque (3,3) -> blue
    drag_to_cell(&mut app, pw, ph, 3, 3);
    assert_eq!(app.shared_state.lock().unwrap().primary_color, blue);
    release_left(&mut app, pw, ph);

    // Right-click / drag with Eyedropper pans instead of sampling
    app.shared_state.lock().unwrap().primary_color = RgbaColor::WHITE;
    let (x1, y1) = cell_center_logical(&app, 1, 1);
    app.input_mut().mouse_x = x1;
    app.input_mut().mouse_y = y1;
    app.render_ui_frame(pw, ph);

    app.input_mut().mouse_x = x1 + 12;
    app.input_mut().mouse_y = y1 - 8;
    app.input_mut().right_pressed = true;
    app.input_mut().right_down = true;
    app.render_ui_frame(pw, ph);
    app.input_mut().right_down = false;
    app.render_ui_frame(pw, ph);

    assert_eq!(
        app.shared_state.lock().unwrap().primary_color,
        RgbaColor::WHITE
    );
    assert_eq!(app.viewport.pan.x, 12.0);
    assert_eq!(app.viewport.pan.y, -8.0);

    // Reset view and test same-frame tap Eyedropper
    app.viewport.reset_view();
    app.render_ui_frame(pw, ph);
    tap_at_cell(&mut app, pw, ph, 1, 1);
    assert_eq!(app.shared_state.lock().unwrap().primary_color, red);
}

#[test]
fn panel_and_modal_interactions_wheel_space_pan_uiscale_and_clamped_resize() {
    let (pw, ph) = (1200, 760);
    let mut app = make_app_with_canvas(8, 8);
    app.viewport.show_grid = false;
    app.render_ui_frame(pw, ph);

    // 1. Click palette swatch index 1 -> updates primary_color and toolbar swatch on same frame
    let swatch1_color = app.shared_state.lock().unwrap().doc.palette.colors[1];
    // Palette well inner starts at (8, 63), cell=16, gap=2 -> swatch 1 center = (8 + 18 + 8, 63 + 8) = (34, 71)
    click_logical(&mut app, pw, ph, 34, 71);
    assert_eq!(
        app.shared_state.lock().unwrap().primary_color,
        swatch1_color
    );
    // Toolbar active color swatch center is (92 + 7, 4 + 8) = (99, 12)
    assert_eq!(fb_pixel(&app, 99, 12), swatch1_color);

    // 2. Right-click palette swatch index 1 -> removes swatch on same frame
    let len_before = app.shared_state.lock().unwrap().doc.palette.colors.len();
    app.input_mut().mouse_x = 34;
    app.input_mut().mouse_y = 71;
    app.input_mut().right_pressed = true;
    app.input_mut().right_down = false;
    app.render_ui_frame(pw, ph);
    assert_eq!(
        app.shared_state.lock().unwrap().doc.palette.colors.len(),
        len_before - 1
    );

    // 3. Drag timeline FPS slider (y = 380 - 28 = 352; x starts around 121..177)
    app.input_mut().mouse_x = 125;
    app.input_mut().mouse_y = 352;
    app.input_mut().left_pressed = true;
    app.input_mut().left_down = true;
    app.render_ui_frame(pw, ph);
    app.input_mut().left_pressed = false;
    app.input_mut().mouse_x = 170;
    app.render_ui_frame(pw, ph);
    release_left(&mut app, pw, ph);
    let fps_after = app.shared_state.lock().unwrap().doc.fps;
    assert!(fps_after > 15, "expected FPS slider drag to raise fps, got {}", fps_after);

    // 4. Primary hex input focus, edit, Enter commit -> updates primary_color + toolbar swatch same frame
    // hex_rect = (110, 4, 56, 16) -> center (138, 12)
    click_logical(&mut app, pw, ph, 138, TOOLBAR_Y + 12);
    for _ in 0..9 {
        app.input_mut().keys_pressed.push(SimpleKey::Backspace);
        app.render_ui_frame(pw, ph);
    }
    app.input_mut().typed_chars.extend("#12AB34".chars());
    app.input_mut().keys_pressed.push(SimpleKey::Enter);
    app.render_ui_frame(pw, ph);
    let expected_hex_col = RgbaColor::rgb(0x12, 0xAB, 0x34);
    assert_eq!(
        app.shared_state.lock().unwrap().primary_color,
        expected_hex_col
    );
    assert_eq!(fb_pixel(&app, 99, 12), expected_hex_col);

    // 5. Paint (2, 2) then test MouseWheel zoom + Space+Left pan
    let (p2x, p2y) = tap_at_cell(&mut app, pw, ph, 2, 2);
    assert_eq!(fb_pixel(&app, p2x, p2y), expected_hex_col);

    let zoom_before = app.viewport.zoom;
    let (ax, ay, aw, ah) = canvas_avail_rect(&app);
    app.input_mut().mouse_x = ax + aw / 2;
    app.input_mut().mouse_y = ay + ah / 2;
    app.input_mut().scroll_y = 2.0;
    app.render_ui_frame(pw, ph);
    assert!(app.viewport.zoom > zoom_before);
    let (zx, zy) = cell_center_logical(&app, 2, 2);
    assert_eq!(fb_pixel(&app, zx, zy), expected_hex_col);

    // Space + Left drag pan -> shifts rendered pixel, releasing Space does NOT toggle playback
    app.input_mut().mouse_x = ax + aw / 2;
    app.input_mut().mouse_y = ay + ah / 2;
    app.input_mut().space_pressed = true;
    app.input_mut().space_down = true;
    app.render_ui_frame(pw, ph);

    app.input_mut().mouse_x = ax + aw / 2 + 15;
    app.input_mut().mouse_y = ay + ah / 2 - 10;
    app.input_mut().left_pressed = true;
    app.input_mut().left_down = true;
    app.render_ui_frame(pw, ph);

    app.input_mut().left_pressed = false;
    app.input_mut().left_down = false;
    app.input_mut().left_released = true;
    app.render_ui_frame(pw, ph);

    app.input_mut().space_down = false;
    app.input_mut().space_released = true;
    app.render_ui_frame(pw, ph);
    assert!(!app.playback.playing);
    assert_eq!(app.viewport.pan.x, 15.0);
    assert_eq!(app.viewport.pan.y, -10.0);
    let (px_pan, py_pan) = cell_center_logical(&app, 2, 2);
    assert_eq!(fb_pixel(&app, px_pan, py_pan), expected_hex_col);

    // 6. Pressing Space mid-Pencil-stroke commits active stroke cleanly before panning
    let orange = RgbaColor::rgb(255, 140, 20);
    app.shared_state.lock().unwrap().primary_color = orange;
    press_at_cell(&mut app, pw, ph, 5, 5);
    assert!(app.tool_ctrl.is_stroke_active());
    app.input_mut().space_pressed = true;
    app.input_mut().space_down = true;
    app.render_ui_frame(pw, ph);
    assert!(!app.tool_ctrl.is_stroke_active());
    app.input_mut().space_down = false;
    app.input_mut().left_down = false;
    app.render_ui_frame(pw, ph);
    assert_eq!(
        app.shared_state.lock().unwrap().doc.get_pixel(5, 5),
        Some(orange)
    );

    // 7. Window resize below 320 * ui_scale (400x300 at ui_scale=2 -> clamped 320x200)
    app.viewport.reset_view();
    app.render_ui_frame(400, 300);
    assert_eq!(app.framebuffer().width, 320);
    assert_eq!(app.framebuffer().height, 200);
    let (cx0, cy0) = cell_center_logical(&app, 0, 0);
    let cyan = RgbaColor::rgb(0, 230, 230);
    app.shared_state.lock().unwrap().primary_color = cyan;
    app.input_mut().mouse_x = cx0;
    app.input_mut().mouse_y = cy0;
    app.input_mut().left_pressed = true;
    app.input_mut().left_down = false;
    app.input_mut().left_released = true;
    app.render_ui_frame(400, 300);
    assert_eq!(
        app.shared_state.lock().unwrap().doc.get_pixel(0, 0),
        Some(cyan)
    );
    assert_eq!(fb_pixel(&app, cx0, cy0), cyan);
}

#[test]
fn external_mcp_background_thread_mutations_sync_canvas_cache_and_abort_midstroke() {
    let (pw, ph) = (1200, 760);
    let mut app = make_app_with_canvas(8, 8);
    app.viewport.show_grid = false;
    app.render_ui_frame(pw, ph);

    let purple = RgbaColor::rgb(180, 40, 240);
    let shared_clone = app.shared_state.clone();

    // 1. Background thread sets pixel (4, 4)
    std::thread::spawn(move || {
        let mut g = shared_clone.lock().unwrap();
        g.apply_set_pixels(&[(4, 4, purple)]);
    })
    .join()
    .unwrap();

    app.render_ui_frame(pw, ph);
    let (s4x, s4y) = cell_center_logical(&app, 4, 4);
    assert_eq!(fb_pixel(&app, s4x, s4y), purple);

    // 2. Background thread adds frame 1 and switches active_frame to 1
    let shared_clone2 = app.shared_state.clone();
    std::thread::spawn(move || {
        let mut g = shared_clone2.lock().unwrap();
        g.apply_add_frame();
        g.apply_select_frame(1).unwrap();
    })
    .join()
    .unwrap();

    app.render_ui_frame(pw, ph);
    assert!(is_checkerboard_color(fb_pixel(&app, s4x, s4y)));

    // 3. Background thread switches back to frame 0 (no revision bump, only active_frame changes)
    let shared_clone3 = app.shared_state.clone();
    std::thread::spawn(move || {
        let mut g = shared_clone3.lock().unwrap();
        g.apply_select_frame(0).unwrap();
    })
    .join()
    .unwrap();

    app.render_ui_frame(pw, ph);
    assert_eq!(fb_pixel(&app, s4x, s4y), purple);

    // 4. External mutation mid-Pencil-stroke aborts local stroke cleanly
    let red = RgbaColor::rgb(255, 0, 0);
    let green = RgbaColor::rgb(0, 255, 0);
    app.shared_state.lock().unwrap().primary_color = red;
    press_at_cell(&mut app, pw, ph, 1, 1);
    assert!(app.tool_ctrl.is_stroke_active());

    let shared_clone4 = app.shared_state.clone();
    std::thread::spawn(move || {
        let mut g = shared_clone4.lock().unwrap();
        g.apply_set_pixels(&[(2, 2, green)]);
    })
    .join()
    .unwrap();

    drag_to_cell(&mut app, pw, ph, 3, 1);
    assert!(!app.tool_ctrl.is_stroke_active());
    let (s2x, s2y) = cell_center_logical(&app, 2, 2);
    assert_eq!(fb_pixel(&app, s2x, s2y), green);
    assert_eq!(
        app.shared_state.lock().unwrap().doc.get_pixel(3, 1),
        Some(RgbaColor::TRANSPARENT)
    );
}

#[test]
fn wgpu_odd_dimensions_321x201_and_1x1_roundtrip() {
    let mut core = WgpuBlitCore::new_headless(321, 201).expect("headless WgpuBlitCore");

    for (w, h) in [(321u32, 201u32), (1, 1), (65, 33)] {
        let mut fb = pivxel::ui::pixui::PixelBuffer::new(w, h);
        for y in 0..h {
            for x in 0..w {
                let idx = ((y * w + x) * 4) as usize;
                fb.pixels[idx] = ((x * 29 + y * 7) % 256) as u8;
                fb.pixels[idx + 1] = ((x * 11 + y * 43) % 256) as u8;
                fb.pixels[idx + 2] = ((x * 59 + y * 19) % 256) as u8;
                fb.pixels[idx + 3] = 255;
            }
        }
        let out = core
            .render_to_rgba(&fb)
            .expect("render_to_rgba should succeed for odd dimensions");
        assert_eq!(out, fb.pixels, "GPU roundtrip mismatch for {}x{}", w, h);
    }
}

#[test]
fn new_canvas_modal_close_x_must_not_trap_focused_input() {
    let (pw, ph) = (1200, 760);
    let mut app = make_app_with_canvas(8, 8);
    app.render_ui_frame(pw, ph);

    let fb_w = app.framebuffer().width as i32;
    let fb_h = app.framebuffer().height as i32;

    // Open New Canvas modal, focus nc_width, then click titlebar 'X' close button
    click_logical(&mut app, pw, ph, fb_w - 84, TOOLBAR_Y + 12);
    assert!(app.new_canvas_modal.open);

    let mx = (fb_w - 216) / 2;
    let my = (fb_h - 136) / 2;
    click_logical(&mut app, pw, ph, mx + 130, my + 32);

    // Click 'X' close button at (mx + 206, my + 10)
    click_logical(&mut app, pw, ph, mx + 206, my + 10);
    assert!(!app.new_canvas_modal.open);

    // Shortcuts ('e' -> Eraser) and idle wakeup (None) must work immediately after closing modal!
    app.input_mut().keys_pressed.push(SimpleKey::Char('e'));
    let wake = app.render_ui_frame(pw, ph);
    assert_eq!(
        app.active_tool,
        ToolKind::Eraser,
        "keyboard shortcut 'e' was swallowed because focused_input remained stuck after closing New Canvas modal via X button"
    );
    assert_eq!(
        wake, None,
        "focused_input remained stuck causing 250ms caret timer spin after New Canvas modal closed"
    );
}

#[test]
fn export_modal_close_x_must_not_trap_focused_input() {
    let (pw, ph) = (1200, 760);
    let mut app = make_app_with_canvas(8, 8);
    app.render_ui_frame(pw, ph);

    let fb_w = app.framebuffer().width as i32;
    let fb_h = app.framebuffer().height as i32;

    // Open Export modal, focus exp_path, then click titlebar 'X' close button
    click_logical(&mut app, pw, ph, fb_w - 32, TOOLBAR_Y + 12);
    assert!(app.export_modal.open);

    let emx = (fb_w - 264) / 2;
    let emy = (fb_h - 166) / 2;
    click_logical(&mut app, pw, ph, emx + 64, emy + 91);
    // Click 'X' close button at (emx + 254, emy + 10)
    click_logical(&mut app, pw, ph, emx + 254, emy + 10);
    assert!(!app.export_modal.open);

    app.input_mut().keys_pressed.push(SimpleKey::Char('i'));
    let wake = app.render_ui_frame(pw, ph);
    assert_eq!(
        app.active_tool,
        ToolKind::Eyedropper,
        "keyboard shortcut 'i' was swallowed because focused_input remained stuck after closing Export modal via X button"
    );
    assert_eq!(
        wake, None,
        "focused_input remained stuck causing 250ms caret timer spin after Export modal closed"
    );
}

#[test]
fn export_modal_tab_switch_must_not_trap_focused_input_on_hidden_cols() {
    let (pw, ph) = (1200, 760);
    let mut app = make_app_with_canvas(8, 8);
    app.render_ui_frame(pw, ph);

    let fb_w = app.framebuffer().width as i32;
    let fb_h = app.framebuffer().height as i32;
    let emx = (fb_w - 264) / 2;
    let emy = (fb_h - 166) / 2;

    click_logical(&mut app, pw, ph, fb_w - 32, TOOLBAR_Y + 12);
    assert!(app.export_modal.open);
    click_logical(&mut app, pw, ph, emx + 195, emy + 33); // Sprite Sheet tab
    assert_eq!(app.export_modal.mode, ExportMode::SpriteSheet);
    click_logical(&mut app, pw, ph, emx + 140, emy + 73); // exp_cols input
    click_logical(&mut app, pw, ph, emx + 69, emy + 33); // Single Frame tab
    assert_eq!(app.export_modal.mode, ExportMode::SingleFrame);

    app.input_mut().keys_pressed.push(SimpleKey::Escape);
    app.render_ui_frame(pw, ph);
    assert!(
        !app.export_modal.open,
        "Escape failed to close Export modal on first press because focused_input remained stuck on hidden exp_cols"
    );
    let _ = Duration::from_millis(0);
}
