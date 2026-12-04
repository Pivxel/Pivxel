use pivxel::ui::layout::*;
use std::time::{Duration, Instant};

use pivxel::app::PivxelApp;
use pivxel::canvas::{
    blend_over, CanvasDocument, RgbaColor, StudioState, ToolKind,
};
use pivxel::ui::pixui::SimpleKey;
use pivxel::ui::renderer::WgpuBlitCore;
use pivxel::ui::{McpStatus, Vec2};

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

fn rgba_slice_pixel(rgba: &[u8], width: u32, x: i32, y: i32) -> RgbaColor {
    let idx = ((y as u32 * width + x as u32) * 4) as usize;
    RgbaColor::new(rgba[idx], rgba[idx + 1], rgba[idx + 2], rgba[idx + 3])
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

fn click_logical(app: &mut PivxelApp, phys_w: u32, phys_h: u32, lx: i32, ly: i32) {
    app.input_mut().mouse_x = lx;
    app.input_mut().mouse_y = ly;
    app.input_mut().left_pressed = true;
    app.input_mut().left_down = false;
    app.input_mut().left_released = true;
    app.render_ui_frame(phys_w, phys_h);
}

fn press_at_cell(app: &mut PivxelApp, phys_w: u32, phys_h: u32, px: i32, py: i32) -> (i32, i32) {
    let (sx, sy) = cell_center_logical(app, px, py);
    app.input_mut().mouse_x = sx;
    app.input_mut().mouse_y = sy;
    app.input_mut().left_pressed = true;
    app.input_mut().left_down = true;
    app.input_mut().left_released = false;
    app.render_ui_frame(phys_w, phys_h);
    (sx, sy)
}

fn drag_to_cell(app: &mut PivxelApp, phys_w: u32, phys_h: u32, px: i32, py: i32) -> (i32, i32) {
    let (sx, sy) = cell_center_logical(app, px, py);
    app.input_mut().mouse_x = sx;
    app.input_mut().mouse_y = sy;
    app.input_mut().left_pressed = false;
    app.input_mut().left_down = true;
    app.input_mut().left_released = false;
    app.render_ui_frame(phys_w, phys_h);
    (sx, sy)
}

fn release_left(app: &mut PivxelApp, phys_w: u32, phys_h: u32) {
    app.input_mut().left_pressed = false;
    app.input_mut().left_down = false;
    app.input_mut().left_released = true;
    app.render_ui_frame(phys_w, phys_h);
}

fn tap_at_cell(app: &mut PivxelApp, phys_w: u32, phys_h: u32, px: i32, py: i32) -> (i32, i32) {
    let (sx, sy) = cell_center_logical(app, px, py);
    app.input_mut().mouse_x = sx;
    app.input_mut().mouse_y = sy;
    app.input_mut().left_pressed = true;
    app.input_mut().left_down = false;
    app.input_mut().left_released = true;
    app.render_ui_frame(phys_w, phys_h);
    (sx, sy)
}

fn backspace_n_frames(app: &mut PivxelApp, phys_w: u32, phys_h: u32, count: usize) {
    for _ in 0..count {
        app.input_mut().keys_pressed.push(SimpleKey::Backspace);
        app.render_ui_frame(phys_w, phys_h);
    }
}

fn is_checkerboard_color(c: RgbaColor) -> bool {
    c == CHECKER_LIGHT || c == CHECKER_DARK
}

#[test]
fn r1_pencil_press_drag_release_tap_and_eyedropper_update_same_frame() {
    let (pw, ph) = (1200, 760);
    let mut app = make_app_with_canvas(8, 8);
    app.render_ui_frame(pw, ph);

    let red = RgbaColor::rgb(228, 42, 58);
    let green = RgbaColor::rgb(32, 210, 96);

    // Precondition: canvas center cell (1, 1) renders checkerboard, not red.
    let (sx1, sy1) = cell_center_logical(&app, 1, 1);
    assert!(is_checkerboard_color(fb_pixel(&app, sx1, sy1)));

    // 1. Pencil single press (without release yet) updates StudioState AND framebuffer on the same frame.
    app.shared_state.lock().unwrap().primary_color = red;
    press_at_cell(&mut app, pw, ph, 1, 1);

    assert!(app.tool_ctrl.is_stroke_active());
    assert_eq!(
        app.shared_state.lock().unwrap().doc.get_pixel(1, 1),
        Some(red)
    );
    assert_eq!(fb_pixel(&app, sx1, sy1), red);

    // 2. Pencil drag across (4, 1) renders full Bresenham line on the same frame.
    let (sx4, sy4) = drag_to_cell(&mut app, pw, ph, 4, 1);
    let (sx2, sy2) = cell_center_logical(&app, 2, 1);
    let (sx3, sy3) = cell_center_logical(&app, 3, 1);
    {
        let guard = app.shared_state.lock().unwrap();
        for x in 1..=4 {
            assert_eq!(guard.doc.get_pixel(x, 1), Some(red));
        }
    }
    assert_eq!(fb_pixel(&app, sx2, sy2), red);
    assert_eq!(fb_pixel(&app, sx3, sy3), red);
    assert_eq!(fb_pixel(&app, sx4, sy4), red);

    // 3. Pencil release commits stroke to undo history.
    release_left(&mut app, pw, ph);
    assert!(!app.tool_ctrl.is_stroke_active());
    assert_eq!(app.shared_state.lock().unwrap().history.undo_len(), 1);
    assert_eq!(fb_pixel(&app, sx2, sy2), red);

    // 4. Same-frame press + release tap updates both StudioState and framebuffer on the same frame, and commits history.
    app.shared_state.lock().unwrap().primary_color = green;
    let (sx6, sy6) = tap_at_cell(&mut app, pw, ph, 6, 6);
    assert!(!app.tool_ctrl.is_stroke_active());
    assert_eq!(
        app.shared_state.lock().unwrap().doc.get_pixel(6, 6),
        Some(green)
    );
    assert_eq!(fb_pixel(&app, sx6, sy6), green);
    assert_eq!(app.shared_state.lock().unwrap().history.undo_len(), 2);

    // 5. Eyedropper click and drag sample the drawn pixel colors into primary_color.
    app.shared_state.lock().unwrap().primary_color = RgbaColor::BLACK;
    // Switch to Eyedropper via toolbar button (45..63, 4..20)
    click_logical(&mut app, pw, ph, 54, TOOLBAR_Y + 12);
    assert_eq!(app.active_tool, ToolKind::Eyedropper);

    // Press on (2, 1) -> samples red
    press_at_cell(&mut app, pw, ph, 2, 1);
    assert_eq!(app.shared_state.lock().unwrap().primary_color, red);

    // Drag to (6, 6) -> samples green
    drag_to_cell(&mut app, pw, ph, 6, 6);
    assert_eq!(app.shared_state.lock().unwrap().primary_color, green);

    release_left(&mut app, pw, ph);

    // Press outside canvas (on palette panel) then drag onto (2, 1) -> must NOT sample red.
    app.shared_state.lock().unwrap().primary_color = RgbaColor::WHITE;
    app.input_mut().mouse_x = 10;
    app.input_mut().mouse_y = 60;
    app.input_mut().left_pressed = true;
    app.input_mut().left_down = true;
    app.render_ui_frame(pw, ph);

    drag_to_cell(&mut app, pw, ph, 2, 1);
    assert_eq!(
        app.shared_state.lock().unwrap().primary_color,
        RgbaColor::WHITE
    );
    release_left(&mut app, pw, ph);
}

#[test]
fn r1_wgpu_headless_blit_reflects_drawn_pixels_and_odd_dims() {
    let (pw, ph) = (1200, 760);
    let mut app = make_app_with_canvas(8, 8);
    app.render_ui_frame(pw, ph);

    let mut gpu = WgpuBlitCore::new_headless(app.framebuffer().width, app.framebuffer().height)
        .expect("headless WgpuBlitCore should initialize");

    let (sx, sy) = cell_center_logical(&app, 3, 3);
    let pre_rgba = gpu
        .render_to_rgba(app.framebuffer())
        .expect("GPU readback pre-stroke");
    let pre_gpu_px = rgba_slice_pixel(&pre_rgba, app.framebuffer().width, sx, sy);
    assert!(
        is_checkerboard_color(pre_gpu_px),
        "expected checkerboard before drawing, got {:?}",
        pre_gpu_px
    );

    // Draw cyan at (3, 3) and immediately blit through WgpuBlitCore::render_to_rgba.
    let cyan = RgbaColor::rgb(0, 220, 255);
    app.shared_state.lock().unwrap().primary_color = cyan;
    tap_at_cell(&mut app, pw, ph, 3, 3);

    assert_eq!(fb_pixel(&app, sx, sy), cyan);
    let post_rgba = gpu
        .render_to_rgba(app.framebuffer())
        .expect("GPU readback post-stroke");
    let post_gpu_px = rgba_slice_pixel(&post_rgba, app.framebuffer().width, sx, sy);
    assert_eq!(post_gpu_px, cyan);
    assert_ne!(post_gpu_px, pre_gpu_px);

    // Non-64px / non-256-aligned framebuffer width: phys (707, 453) with ui_scale=2 -> 353x226 fb (1412 bytes/row).
    let (odd_pw, odd_ph) = (707, 453);
    app.viewport.reset_view();
    app.render_ui_frame(odd_pw, odd_ph);
    assert_eq!(app.framebuffer().width, 353);
    assert_eq!(app.framebuffer().height, 226);

    let orange = RgbaColor::rgb(255, 128, 16);
    app.shared_state.lock().unwrap().primary_color = orange;
    let (osx, osy) = tap_at_cell(&mut app, odd_pw, odd_ph, 5, 4);
    assert_eq!(fb_pixel(&app, osx, osy), orange);

    let odd_rgba = gpu
        .render_to_rgba(app.framebuffer())
        .expect("GPU readback for odd 353x226 framebuffer");
    assert_eq!(odd_rgba.len(), 353 * 226 * 4);
    assert_eq!(rgba_slice_pixel(&odd_rgba, 353, osx, osy), orange);
    // Pixel (3, 3) from earlier should still appear cyan in the GPU output.
    let (sx3, sy3) = cell_center_logical(&app, 3, 3);
    assert_eq!(rgba_slice_pixel(&odd_rgba, 353, sx3, sy3), cyan);
}

#[test]
fn r2_eraser_and_bucket_fill_update_framebuffer_same_frame() {
    let (pw, ph) = (1200, 760);
    let mut app = make_app_with_canvas(8, 8);
    app.render_ui_frame(pw, ph);

    let red = RgbaColor::rgb(220, 30, 60);
    let blue = RgbaColor::rgb(30, 100, 240);
    app.shared_state.lock().unwrap().primary_color = red;

    // Draw line (1, 2)..=(5, 2)
    press_at_cell(&mut app, pw, ph, 1, 2);
    drag_to_cell(&mut app, pw, ph, 5, 2);
    release_left(&mut app, pw, ph);
    for x in 1..=5 {
        let (cx, cy) = cell_center_logical(&app, x, 2);
        assert_eq!(fb_pixel(&app, cx, cy), red);
    }

    // Switch to Eraser via keyboard shortcut 'e'.
    app.input_mut().keys_pressed.push(SimpleKey::Char('e'));
    app.render_ui_frame(pw, ph);
    assert_eq!(app.active_tool, ToolKind::Eraser);

    // Single click Eraser at (1, 2) -> clears visually back to checkerboard on the same frame.
    let (ex1, ey1) = press_at_cell(&mut app, pw, ph, 1, 2);
    assert_eq!(
        app.shared_state.lock().unwrap().doc.get_pixel(1, 2),
        Some(RgbaColor::TRANSPARENT)
    );
    assert!(is_checkerboard_color(fb_pixel(&app, ex1, ey1)));

    // Drag Eraser across (4, 2) -> clears (2, 2)..=(4, 2) visually on the same frame; (5, 2) remains red.
    drag_to_cell(&mut app, pw, ph, 4, 2);
    release_left(&mut app, pw, ph);
    for x in 1..=4 {
        let (cx, cy) = cell_center_logical(&app, x, 2);
        assert!(is_checkerboard_color(fb_pixel(&app, cx, cy)));
    }
    let (rx5, ry5) = cell_center_logical(&app, 5, 2);
    assert_eq!(fb_pixel(&app, rx5, ry5), red);

    // Switch to BucketFill via keyboard shortcut 'g'.
    app.input_mut().keys_pressed.push(SimpleKey::Char('g'));
    app.render_ui_frame(pw, ph);
    assert_eq!(app.active_tool, ToolKind::BucketFill);

    app.shared_state.lock().unwrap().primary_color = blue;
    let (bx0, by0) = tap_at_cell(&mut app, pw, ph, 0, 0);
    let (bx7, by7) = cell_center_logical(&app, 7, 7);

    assert_eq!(
        app.shared_state.lock().unwrap().doc.get_pixel(0, 0),
        Some(blue)
    );
    assert_eq!(
        app.shared_state.lock().unwrap().doc.get_pixel(5, 2),
        Some(red)
    );
    assert_eq!(fb_pixel(&app, bx0, by0), blue);
    assert_eq!(fb_pixel(&app, bx7, by7), blue);
    assert_eq!(fb_pixel(&app, rx5, ry5), red);
}

#[test]
fn r2_undo_redo_keyboard_and_toolbar_same_frame() {
    let (pw, ph) = (1200, 760);
    let mut app = make_app_with_canvas(8, 8);
    app.render_ui_frame(pw, ph);

    let red = RgbaColor::rgb(230, 50, 40);
    let gold = RgbaColor::rgb(245, 200, 30);

    // Stroke 1: drag (1, 1) -> (2, 1)
    app.shared_state.lock().unwrap().primary_color = red;
    let (x1, y1) = press_at_cell(&mut app, pw, ph, 1, 1);
    drag_to_cell(&mut app, pw, ph, 2, 1);
    release_left(&mut app, pw, ph);
    assert_eq!(fb_pixel(&app, x1, y1), red);

    // Stroke 2: same-frame press+release tap at (5, 5)
    app.shared_state.lock().unwrap().primary_color = gold;
    let (x5, y5) = tap_at_cell(&mut app, pw, ph, 5, 5);
    assert_eq!(fb_pixel(&app, x5, y5), gold);

    // 1. Ctrl+Z undoes the same-frame tap visually on the same frame (without touching Stroke 1).
    app.input_mut().ctrl = true;
    app.input_mut().keys_pressed.push(SimpleKey::Char('z'));
    app.render_ui_frame(pw, ph);
    app.input_mut().ctrl = false;

    assert!(is_checkerboard_color(fb_pixel(&app, x5, y5)));
    assert_eq!(fb_pixel(&app, x1, y1), red);

    // 2. Ctrl+Y redoes the same-frame tap visually on the same frame.
    app.input_mut().ctrl = true;
    app.input_mut().keys_pressed.push(SimpleKey::Char('y'));
    app.render_ui_frame(pw, ph);
    app.input_mut().ctrl = false;

    assert_eq!(fb_pixel(&app, x5, y5), gold);

    // 3. Toolbar Undo button (x=175..193, y=4..20) undoes on the same frame.
    click_logical(&mut app, pw, ph, 184, TOOLBAR_Y + 12);
    assert!(is_checkerboard_color(fb_pixel(&app, x5, y5)));
    assert_eq!(fb_pixel(&app, x1, y1), red);

    // 4. Toolbar Redo button (x=195..213, y=4..20) redoes on the same frame.
    click_logical(&mut app, pw, ph, 204, TOOLBAR_Y + 12);
    assert_eq!(fb_pixel(&app, x5, y5), gold);

    // 5. Ctrl+Z then Ctrl+Shift+Z also round-trips on the same frame.
    app.input_mut().ctrl = true;
    app.input_mut().keys_pressed.push(SimpleKey::Char('z'));
    app.render_ui_frame(pw, ph);
    assert!(is_checkerboard_color(fb_pixel(&app, x5, y5)));

    app.input_mut().shift = true;
    app.input_mut().keys_pressed.push(SimpleKey::Char('z'));
    app.render_ui_frame(pw, ph);
    app.input_mut().ctrl = false;
    app.input_mut().shift = false;
    assert_eq!(fb_pixel(&app, x5, y5), gold);
}

#[test]
fn r2_layers_crud_visibility_and_alpha_compositing_same_frame() {
    let (pw, ph) = (1200, 760);
    let mut app = make_app_with_canvas(8, 8);
    app.render_ui_frame(pw, ph);

    let layers_x = app.framebuffer().width as i32 - 108;
    let blue = RgbaColor::rgb(20, 60, 240);
    let semi_red = RgbaColor::new(240, 20, 40, 128);
    let green = RgbaColor::rgb(30, 210, 90);
    let expected_comp = blend_over(blue, semi_red);

    // Paint (2, 2) on Layer 1 with opaque blue.
    app.shared_state.lock().unwrap().primary_color = blue;
    let (sx2, sy2) = tap_at_cell(&mut app, pw, ph, 2, 2);
    assert_eq!(fb_pixel(&app, sx2, sy2), blue);

    // Click "+" Add Layer button in Layers panel: rect (layers_x + 85, 41, 18, 15).
    click_logical(&mut app, pw, ph, layers_x + 94, TOOLBAR_Y + 48);
    {
        let guard = app.shared_state.lock().unwrap();
        assert_eq!(guard.doc.frames[0].layers.len(), 2);
        assert_eq!(guard.doc.active_layer, 1);
    }

    // Draw semi-transparent red on Layer 2 at (2, 2) -> framebuffer shows Porter-Duff blend on same frame.
    app.shared_state.lock().unwrap().primary_color = semi_red;
    tap_at_cell(&mut app, pw, ph, 2, 2);
    assert_eq!(fb_pixel(&app, sx2, sy2), expected_comp);

    // Hide top-most layer (row_idx=0 -> eye button at (layers_x + 8, 63, 16, 16)) -> reverts to blue on same frame.
    click_logical(&mut app, pw, ph, layers_x + 16, TOOLBAR_Y + 71);
    assert!(!app.shared_state.lock().unwrap().doc.frames[0].layers[1].visible);
    assert_eq!(fb_pixel(&app, sx2, sy2), blue);

    // Show top-most layer again -> restores blended color on same frame.
    click_logical(&mut app, pw, ph, layers_x + 16, TOOLBAR_Y + 71);
    assert!(app.shared_state.lock().unwrap().doc.frames[0].layers[1].visible);
    assert_eq!(fb_pixel(&app, sx2, sy2), expected_comp);

    // Select Layer 1 (row_idx=1 -> name button at (layers_x + 26, 63 + 18, 74, 16)).
    click_logical(&mut app, pw, ph, layers_x + 60, TOOLBAR_Y + 89);
    assert_eq!(app.shared_state.lock().unwrap().doc.active_layer, 0);

    // Paint (5, 5) on Layer 1 with green -> visible through transparent Layer 2 pixel.
    app.shared_state.lock().unwrap().primary_color = green;
    let (sx5, sy5) = tap_at_cell(&mut app, pw, ph, 5, 5);
    assert_eq!(fb_pixel(&app, sx5, sy5), green);

    // Select Layer 2 (row_idx=0 -> y=71) and click Delete Layer (bottom of layers panel: y = 340 - 14 = 326).
    click_logical(&mut app, pw, ph, layers_x + 60, TOOLBAR_Y + 71);
    assert_eq!(app.shared_state.lock().unwrap().doc.active_layer, 1);

    let layers_bottom = app.framebuffer().height as i32 - 40;
    click_logical(&mut app, pw, ph, layers_x + 54, layers_bottom - 14);
    assert_eq!(app.shared_state.lock().unwrap().doc.frames[0].layers.len(), 1);
    assert_eq!(fb_pixel(&app, sx2, sy2), blue);
    assert_eq!(fb_pixel(&app, sx5, sy5), green);
}

#[test]
fn r2_timeline_frames_and_playback_update_framebuffer_same_frame() {
    let (pw, ph) = (1200, 760);
    let mut app = make_app_with_canvas(8, 8);
    app.render_ui_frame(pw, ph);

    let tl_y = app.framebuffer().height as i32 - 28;
    let red = RgbaColor::rgb(240, 40, 40);
    let yellow = RgbaColor::rgb(250, 220, 40);
    let purple = RgbaColor::rgb(170, 50, 230);

    // Frame 0 (F1): draw red at (3, 3)
    app.shared_state.lock().unwrap().primary_color = red;
    let (sx3, sy3) = tap_at_cell(&mut app, pw, ph, 3, 3);
    assert_eq!(fb_pixel(&app, sx3, sy3), red);

    // Click "+F" Add Frame button (x = 185..207) -> creates blank Frame 1 (F2) and renders checkerboard same frame.
    click_logical(&mut app, pw, ph, 196, tl_y);
    {
        let guard = app.shared_state.lock().unwrap();
        assert_eq!(guard.doc.frames.len(), 2);
        assert_eq!(guard.doc.active_frame, 1);
    }
    assert!(is_checkerboard_color(fb_pixel(&app, sx3, sy3)));

    // Draw yellow at (3, 3) on Frame 1.
    app.shared_state.lock().unwrap().primary_color = yellow;
    tap_at_cell(&mut app, pw, ph, 3, 3);
    assert_eq!(fb_pixel(&app, sx3, sy3), yellow);

    // Click "Dup" Duplicate Frame button (x = 209..235) -> creates Frame 2 (F3) with yellow.
    click_logical(&mut app, pw, ph, 222, tl_y);
    {
        let guard = app.shared_state.lock().unwrap();
        assert_eq!(guard.doc.frames.len(), 3);
        assert_eq!(guard.doc.active_frame, 2);
    }
    assert_eq!(fb_pixel(&app, sx3, sy3), yellow);

    // Draw purple at (5, 5) on Frame 2.
    app.shared_state.lock().unwrap().primary_color = purple;
    let (sx5, sy5) = tap_at_cell(&mut app, pw, ph, 5, 5);
    assert_eq!(fb_pixel(&app, sx5, sy5), purple);

    // Click F1 tab (strip inner.x = 266, tab_w = 24, gap = 2 -> F1 center x = 278) -> renders Frame 0 same frame.
    click_logical(&mut app, pw, ph, 278, tl_y);
    assert_eq!(app.shared_state.lock().unwrap().doc.active_frame, 0);
    assert_eq!(fb_pixel(&app, sx3, sy3), red);
    assert!(is_checkerboard_color(fb_pixel(&app, sx5, sy5)));

    // Select F3 tab (center x = 266 + 2 * 26 + 12 = 330) then click Delete Frame (x = 237..255).
    click_logical(&mut app, pw, ph, 330, tl_y);
    assert_eq!(app.shared_state.lock().unwrap().doc.active_frame, 2);
    assert_eq!(fb_pixel(&app, sx5, sy5), purple);

    click_logical(&mut app, pw, ph, 246, tl_y);
    assert_eq!(app.shared_state.lock().unwrap().doc.frames.len(), 2);
    assert_eq!(app.shared_state.lock().unwrap().doc.active_frame, 1);
    assert_eq!(fb_pixel(&app, sx3, sy3), yellow);
    assert!(is_checkerboard_color(fb_pixel(&app, sx5, sy5)));

    // Playback advance: playing at 10 fps with elapsed 200ms advances active_frame 1 -> 0 and renders red same frame.
    app.shared_state.lock().unwrap().doc.set_fps(10);
    app.playback.playing = true;
    app.playback.last_tick = Some(Instant::now() - Duration::from_millis(200));
    app.playback.accumulator_secs = 0.0;
    let next_wake = app.render_ui_frame(pw, ph);
    assert!(next_wake.is_some());
    assert_eq!(app.shared_state.lock().unwrap().doc.active_frame, 0);
    assert_eq!(fb_pixel(&app, sx3, sy3), red);
}

#[test]
fn r2_new_resize_canvas_modal_apply_resets_view_and_renders_same_frame() {
    let (pw, ph) = (1200, 760);
    let mut app = make_app_with_canvas(32, 32);
    app.render_ui_frame(pw, ph);

    let blue = RgbaColor::rgb(20, 90, 230);
    app.shared_state.lock().unwrap().primary_color = blue;
    tap_at_cell(&mut app, pw, ph, 0, 0);

    // Move viewport away from fitted state.
    app.viewport.pan = Vec2::new(42.0, -28.0);
    app.viewport.zoom = 2.0;
    app.viewport.needs_fit = false;
    app.render_ui_frame(pw, ph);

    // Click "New" button on toolbar (fb_w - 84, 12).
    let fb_w = app.framebuffer().width as i32;
    let fb_h = app.framebuffer().height as i32;
    click_logical(&mut app, pw, ph, fb_w - 84, TOOLBAR_Y + 12);
    assert!(app.new_canvas_modal.open);

    // Modal coordinates: mw=216, mh=136
    let mx = (fb_w - 216) / 2;
    let my = (fb_h - 136) / 2;

    // Click Width field (mx + 130, my + 32), clear "32", type "4".
    click_logical(&mut app, pw, ph, mx + 130, my + 32);
    backspace_n_frames(&mut app, pw, ph, 2);
    app.input_mut().typed_chars.push('4');
    app.render_ui_frame(pw, ph);

    // Click Height field (mx + 130, my + 51), clear "32", type "4".
    click_logical(&mut app, pw, ph, mx + 130, my + 51);
    backspace_n_frames(&mut app, pw, ph, 2);
    app.input_mut().typed_chars.push('4');
    app.render_ui_frame(pw, ph);

    // Click Background field (mx + 130, my + 70), clear "transparent", type "#11AA44".
    click_logical(&mut app, pw, ph, mx + 130, my + 70);
    backspace_n_frames(&mut app, pw, ph, 11);
    app.input_mut().typed_chars.extend("#11AA44".chars());
    app.render_ui_frame(pw, ph);

    // Click Apply button (mx + 24, my + 122).
    click_logical(&mut app, pw, ph, mx + 24, my + 122);

    assert!(!app.new_canvas_modal.open);
    {
        let guard = app.shared_state.lock().unwrap();
        assert_eq!((guard.doc.width, guard.doc.height), (4, 4));
    }
    assert_eq!(app.viewport.pan.x, 0.0);
    assert_eq!(app.viewport.pan.y, 0.0);
    assert!(!app.viewport.needs_fit);
    assert!(app.viewport.zoom > 10.0);

    let expected_bg = RgbaColor::rgb(0x11, 0xAA, 0x44);
    let (cx1, cy1) = cell_center_logical(&app, 1, 1);
    assert_eq!(fb_pixel(&app, cx1, cy1), expected_bg);

    // Draw red at (0, 0) on the 4x4 canvas, then resize to 6x6 with preserve_existing = true and bg = #223344.
    let red = RgbaColor::rgb(240, 30, 50);
    app.shared_state.lock().unwrap().primary_color = red;
    tap_at_cell(&mut app, pw, ph, 0, 0);
    let (p0x, p0y) = cell_center_logical(&app, 0, 0);
    assert_eq!(fb_pixel(&app, p0x, p0y), red);

    click_logical(&mut app, pw, ph, fb_w - 84, TOOLBAR_Y + 12);
    assert!(app.new_canvas_modal.open);
    click_logical(&mut app, pw, ph, mx + 130, my + 32);
    backspace_n_frames(&mut app, pw, ph, 1);
    app.input_mut().typed_chars.push('6');
    app.render_ui_frame(pw, ph);
    click_logical(&mut app, pw, ph, mx + 130, my + 51);
    backspace_n_frames(&mut app, pw, ph, 1);
    app.input_mut().typed_chars.push('6');
    app.render_ui_frame(pw, ph);
    click_logical(&mut app, pw, ph, mx + 130, my + 70);
    backspace_n_frames(&mut app, pw, ph, 7);
    app.input_mut().typed_chars.extend("#223344".chars());
    app.render_ui_frame(pw, ph);
    // Toggle "Preserve existing art" checkbox (mx + 14, my + 89).
    click_logical(&mut app, pw, ph, mx + 14, my + 89);
    assert!(app.new_canvas_modal.preserve_existing);
    // Click Apply
    click_logical(&mut app, pw, ph, mx + 24, my + 122);

    assert!(!app.new_canvas_modal.open);
    assert_eq!(app.shared_state.lock().unwrap().doc.width, 6);
    let (rx0, ry0) = cell_center_logical(&app, 0, 0);
    let (rx1, ry1) = cell_center_logical(&app, 1, 1);
    let (rx5, ry5) = cell_center_logical(&app, 5, 5);
    assert_eq!(fb_pixel(&app, rx0, ry0), red);
    assert_eq!(fb_pixel(&app, rx1, ry1), expected_bg);
    assert_eq!(fb_pixel(&app, rx5, ry5), RgbaColor::rgb(0x22, 0x33, 0x44));
}

#[test]
fn r2_viewport_zoom_pan_fit_grid_and_ui_scale_alignment() {
    let (pw, ph) = (1200, 760);
    let mut app = make_app_with_canvas(8, 8);
    {
        let mut guard = app.shared_state.lock().unwrap();
        guard.doc.fill_rect(0, 0, 8, 8, RgbaColor::WHITE);
        guard.revision += 1;
    }
    app.render_ui_frame(pw, ph);

    // 1. Grid toggle: cell boundary between col 2 and 3 is darkened when show_grid == true, pure WHITE when off.
    assert!(app.viewport.show_grid);
    let (cx, cy, zoom) = canvas_origin_and_zoom(&app);
    let gx = (cx + 3.0 * zoom).floor() as i32;
    let gy = (cy + 0.5 * zoom).floor() as i32;
    assert_ne!(fb_pixel(&app, gx, gy), RgbaColor::WHITE);

    // Click Grid button in toolbar (231, 12) -> off on same frame.
    click_logical(&mut app, pw, ph, 231, TOOLBAR_Y + 12);
    assert!(!app.viewport.show_grid);
    assert_eq!(fb_pixel(&app, gx, gy), RgbaColor::WHITE);

    // Toggle Grid back on.
    click_logical(&mut app, pw, ph, 231, TOOLBAR_Y + 12);
    assert!(app.viewport.show_grid);
    assert_ne!(fb_pixel(&app, gx, gy), RgbaColor::WHITE);
    // Leave grid off for clean interior sampling below.
    click_logical(&mut app, pw, ph, 231, TOOLBAR_Y + 12);

    // Paint (2, 2) magenta so we can track its rendered screen position across zoom/pan/fit.
    let magenta = RgbaColor::rgb(230, 30, 210);
    app.shared_state.lock().unwrap().primary_color = magenta;
    let (base_x, base_y) = tap_at_cell(&mut app, pw, ph, 2, 2);
    assert_eq!(fb_pixel(&app, base_x, base_y), magenta);

    // 2. Zoom + / - toolbar buttons propagate to rendered framebuffer on the same frame.
    let zoom_before = app.viewport.zoom;
    click_logical(&mut app, pw, ph, 266, TOOLBAR_Y + 12);
    assert!(app.viewport.zoom > zoom_before);
    let (zoomed_x, zoomed_y) = cell_center_logical(&app, 2, 2);
    assert_eq!(fb_pixel(&app, zoomed_x, zoomed_y), magenta);

    click_logical(&mut app, pw, ph, 249, TOOLBAR_Y + 12);
    assert!((app.viewport.zoom - zoom_before).abs() < 0.01);

    // 3. Pan via middle-mouse drag shifts rendered pixels on the same frame; Fit restores center.
    let (ax, ay, aw, ah) = canvas_avail_rect(&app);
    let mid_x = ax + aw / 2;
    let mid_y = ay + ah / 2;
    // Move pointer to center without buttons first so prev_mouse is synced.
    app.input_mut().mouse_x = mid_x;
    app.input_mut().mouse_y = mid_y;
    app.render_ui_frame(pw, ph);

    // Middle-drag by (+24, -18) logical pixels.
    app.input_mut().mouse_x = mid_x + 24;
    app.input_mut().mouse_y = mid_y - 18;
    app.input_mut().middle_pressed = true;
    app.input_mut().middle_down = true;
    app.render_ui_frame(pw, ph);
    app.input_mut().middle_pressed = false;
    app.input_mut().middle_down = false;

    assert_eq!(app.viewport.pan.x, 24.0);
    assert_eq!(app.viewport.pan.y, -18.0);
    let (panned_x, panned_y) = cell_center_logical(&app, 2, 2);
    assert_eq!(panned_x, base_x + 24);
    assert_eq!(panned_y, base_y - 18);
    assert_eq!(fb_pixel(&app, panned_x, panned_y), magenta);

    // Click Fit button in toolbar (289, 12) -> resets pan and renders centered pixel on same frame.
    click_logical(&mut app, pw, ph, 289, TOOLBAR_Y + 12);
    assert_eq!(app.viewport.pan.x, 0.0);
    assert_eq!(app.viewport.pan.y, 0.0);
    assert_eq!(fb_pixel(&app, base_x, base_y), magenta);

    // 4. UI-scale toggle (2x -> 1x -> 2x) updates framebuffer size and keeps pointer coordinates aligned.
    // Click "UI 2x" button in toolbar (329, 12).
    click_logical(&mut app, pw, ph, 329, TOOLBAR_Y + 12);
    assert_eq!(app.framebuffer().width, 1200);
    assert_eq!(app.framebuffer().height, 760);
    assert_eq!(app.input_mut().drag_delta(), (0, 0));

    // At 1x scale, verify (2, 2) still renders magenta at its new 1x screen coordinates,
    // and clicking (6, 5) paints exactly cell (6, 5) in StudioState AND framebuffer.
    let (x2_1x, y2_1x) = cell_center_logical(&app, 2, 2);
    assert_eq!(fb_pixel(&app, x2_1x, y2_1x), magenta);

    let teal = RgbaColor::rgb(20, 190, 180);
    app.shared_state.lock().unwrap().primary_color = teal;
    let (x6_1x, y5_1x) = tap_at_cell(&mut app, pw, ph, 6, 5);
    assert_eq!(
        app.shared_state.lock().unwrap().doc.get_pixel(6, 5),
        Some(teal)
    );
    assert_eq!(fb_pixel(&app, x6_1x, y5_1x), teal);

    // Toggle back to "UI 1x" -> 2x scale (600x380).
    click_logical(&mut app, pw, ph, 329, TOOLBAR_Y + 12);
    assert_eq!(app.framebuffer().width, 600);
    assert_eq!(app.framebuffer().height, 380);
    let (x6_2x, y5_2x) = cell_center_logical(&app, 6, 5);
    assert_eq!(fb_pixel(&app, x6_2x, y5_2x), teal);
}
