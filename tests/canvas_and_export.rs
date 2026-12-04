use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use pivxel::canvas::icon::{
    encode_icon_png, generate_icon_rgba, load_embedded_icon_rgba, EMBEDDED_ICON_PNG,
};
use pivxel::canvas::{
    blend_over, bresenham_line, parse_hex_color, CanvasDocument, Palette, RgbaColor, StudioState,
    ToolController, ToolKind, DEFAULT_CANVAS_HEIGHT, DEFAULT_CANVAS_WIDTH, DEFAULT_FPS,
    MAX_CANVAS_SIZE, MAX_HISTORY, MIN_CANVAS_SIZE,
};
use pivxel::export::{
    export_frame_png_bytes, export_frame_png_file, export_sprite_sheet_png_bytes,
    export_sprite_sheet_png_file, render_sprite_sheet, scale_nearest, EXPORT_SCALE_PRESETS,
};

fn rgba_arr(c: RgbaColor) -> [u8; 4] {
    [c.r, c.g, c.b, c.a]
}

fn temp_test_dir(tag: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system clock")
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "pivxel_test_{}_{}_{}",
        tag,
        std::process::id(),
        nanos
    ));
    std::fs::create_dir_all(&dir).expect("create temp test dir");
    dir
}

#[test]
fn canvas_creation_bounds_and_resize_preserves_top_left_across_frames_and_layers() {
    let default_doc = CanvasDocument::default();
    assert_eq!(default_doc.width, DEFAULT_CANVAS_WIDTH);
    assert_eq!(default_doc.height, DEFAULT_CANVAS_HEIGHT);
    assert_eq!(default_doc.fps, DEFAULT_FPS);
    assert_eq!(default_doc.frames.len(), 1);
    assert_eq!(default_doc.frames[0].layers.len(), 1);
    assert_eq!(default_doc.frames[0].layers[0].name, "Layer 1");
    assert!(default_doc.frames[0].layers[0].visible);
    assert_eq!(default_doc.active_frame, 0);
    assert_eq!(default_doc.active_layer, 0);
    assert!(default_doc.frames[0].layers[0]
        .pixels
        .iter()
        .all(|&p| p == RgbaColor::TRANSPARENT));

    assert!(CanvasDocument::new_canvas(0, 16, RgbaColor::TRANSPARENT).is_err());
    assert!(CanvasDocument::new_canvas(16, 0, RgbaColor::TRANSPARENT).is_err());
    assert!(CanvasDocument::new_canvas(0, 0, RgbaColor::TRANSPARENT).is_err());
    assert!(CanvasDocument::new_canvas(MAX_CANVAS_SIZE + 1, 16, RgbaColor::BLACK).is_err());
    assert!(CanvasDocument::new_canvas(16, MAX_CANVAS_SIZE + 1, RgbaColor::BLACK).is_err());

    let min_doc = CanvasDocument::new_canvas(MIN_CANVAS_SIZE, MIN_CANVAS_SIZE, RgbaColor::WHITE)
        .expect("1x1 canvas should succeed");
    assert_eq!(min_doc.get_pixel(0, 0), Some(RgbaColor::WHITE));

    let max_doc = CanvasDocument::new_canvas(MAX_CANVAS_SIZE, MAX_CANVAS_SIZE, RgbaColor::BLACK)
        .expect("512x512 canvas should succeed");
    assert_eq!(max_doc.width, 512);
    assert_eq!(max_doc.height, 512);
    assert_eq!(max_doc.get_pixel(511, 511), Some(RgbaColor::BLACK));

    let red = RgbaColor::rgb(220, 20, 60);
    let green = RgbaColor::rgb(30, 180, 90);
    let blue = RgbaColor::rgb(40, 100, 240);
    let yellow = RgbaColor::rgb(250, 220, 50);
    let fill = RgbaColor::new(10, 20, 30, 128);

    let mut doc = CanvasDocument::new_canvas(3, 2, RgbaColor::BLACK).unwrap();
    doc.set_pixel(0, 0, red);
    doc.set_pixel(2, 1, green);
    doc.manage_layer("create", "Top").unwrap();
    doc.set_pixel(1, 0, blue);
    doc.add_frame();
    doc.set_pixel(0, 1, yellow);

    assert!(doc.resize(0, 4, fill).is_err());
    assert!(doc.resize(4, 513, fill).is_err());
    assert_eq!((doc.width, doc.height), (3, 2));

    doc.resize(5, 4, fill).expect("expand resize should succeed");
    assert_eq!((doc.width, doc.height), (5, 4));
    for frame in &doc.frames {
        for layer in &frame.layers {
            assert_eq!(layer.pixels.len(), 20);
        }
    }

    doc.select_frame(0).unwrap();
    doc.manage_layer("select", "Layer 1").unwrap();
    assert_eq!(doc.get_pixel(0, 0), Some(red));
    assert_eq!(doc.get_pixel(2, 1), Some(green));
    assert_eq!(doc.get_pixel(1, 1), Some(RgbaColor::BLACK));
    assert_eq!(doc.get_pixel(3, 0), Some(fill));
    assert_eq!(doc.get_pixel(0, 2), Some(fill));
    assert_eq!(doc.get_pixel(4, 3), Some(fill));

    doc.manage_layer("select", "Top").unwrap();
    assert_eq!(doc.get_pixel(1, 0), Some(blue));
    assert_eq!(doc.get_pixel(4, 3), Some(fill));

    doc.select_frame(1).unwrap();
    assert_eq!(doc.get_pixel(0, 1), Some(yellow));
    assert_eq!(doc.get_pixel(4, 3), Some(fill));

    doc.resize(2, 1, RgbaColor::WHITE)
        .expect("shrink resize should succeed");
    assert_eq!((doc.width, doc.height), (2, 1));
    doc.select_frame(0).unwrap();
    doc.manage_layer("select", "Layer 1").unwrap();
    assert_eq!(doc.get_pixel(0, 0), Some(red));
    assert_eq!(doc.get_pixel(1, 0), Some(RgbaColor::BLACK));
    assert_eq!(doc.get_pixel(2, 0), None);
    doc.manage_layer("select", "Top").unwrap();
    assert_eq!(doc.get_pixel(1, 0), Some(blue));
}

#[test]
fn pixel_writes_fill_rect_clamping_overflow_and_flood_fill_4_connected() {
    let mut state = StudioState::new();
    state
        .apply_create_canvas(5, 5, RgbaColor::TRANSPARENT, false)
        .unwrap();
    state.history.clear();
    let rev_before = state.revision;

    let red = RgbaColor::rgb(255, 0, 0);
    let blue = RgbaColor::rgb(0, 0, 255);
    let green = RgbaColor::rgb(0, 200, 0);

    let (applied, oob) = state.apply_set_pixels(&[(-1, 0, red), (5, 5, red), (0, 5, red)]);
    assert_eq!((applied, oob), (0, 3));
    assert_eq!(state.revision, rev_before);
    assert!(!state.history.can_undo());

    let (applied, oob) = state.apply_set_pixels(&[(0, 0, red), (1, 1, blue), (-2, 3, red)]);
    assert_eq!((applied, oob), (2, 1));
    assert_eq!(state.revision, rev_before + 1);
    assert_eq!(state.history.undo_len(), 1);
    assert_eq!(state.doc.get_pixel(0, 0), Some(red));
    assert_eq!(state.doc.get_pixel(1, 1), Some(blue));

    assert_eq!(state.apply_fill_rect(10, 10, 3, 3, green), 0);
    assert_eq!(state.apply_fill_rect(0, 0, 0, 5, green), 0);
    assert_eq!(state.history.undo_len(), 1);

    let written = state.apply_fill_rect(-2, -1, 4, 3, green);
    assert_eq!(written, 4);
    for y in 0..2 {
        for x in 0..2 {
            assert_eq!(state.doc.get_pixel(x, y), Some(green));
        }
    }
    assert_eq!(state.doc.get_pixel(2, 0), Some(RgbaColor::TRANSPARENT));

    let overflow_written = state.apply_fill_rect(3, 3, u32::MAX, u32::MAX, blue);
    assert_eq!(overflow_written, 4);
    for y in 3..5 {
        for x in 3..5 {
            assert_eq!(state.doc.get_pixel(x, y), Some(blue));
        }
    }

    let mut ff_doc = CanvasDocument::new_canvas(5, 5, RgbaColor::TRANSPARENT).unwrap();
    let wall = RgbaColor::rgb(30, 30, 30);
    let fill_a = RgbaColor::rgb(200, 100, 0);
    for i in 0..5 {
        assert!(ff_doc.set_pixel(i, 4 - i, wall));
    }

    assert!(ff_doc.flood_fill(-1, 0, fill_a).is_err());
    assert!(ff_doc.flood_fill(0, -1, fill_a).is_err());
    assert!(ff_doc.flood_fill(5, 0, fill_a).is_err());
    assert!(ff_doc.flood_fill(0, 5, fill_a).is_err());

    assert_eq!(ff_doc.flood_fill(0, 4, wall).unwrap(), 0);

    let filled_top_left = ff_doc.flood_fill(0, 0, fill_a).unwrap();
    assert_eq!(filled_top_left, 10);
    for y in 0..5 {
        for x in 0..5 {
            let p = ff_doc.get_pixel(x, y).unwrap();
            if x + y < 4 {
                assert_eq!(p, fill_a, "expected top-left ({},{}) to be filled", x, y);
            } else if x + y == 4 {
                assert_eq!(p, wall);
            } else {
                assert_eq!(
                    p,
                    RgbaColor::TRANSPARENT,
                    "4-connected flood fill must not cross diagonal barrier at ({},{})",
                    x,
                    y
                );
            }
        }
    }
}

#[test]
fn manual_tools_pencil_eraser_eyedropper_bucket_and_revision_abort() {
    let mut state = StudioState::new();
    state
        .apply_create_canvas(8, 8, RgbaColor::TRANSPARENT, false)
        .unwrap();
    state.history.clear();
    let base_rev = state.revision;

    let red = RgbaColor::rgb(255, 0, 0);
    let blue = RgbaColor::rgb(0, 0, 255);
    let half_green = RgbaColor::new(0, 255, 0, 128);
    state.primary_color = red;

    let mut tc = ToolController::new();
    assert!(tc.begin_stroke(&mut state, ToolKind::Pencil, 0, 0));
    assert!(tc.is_stroke_active());
    assert!(tc.continue_stroke(&mut state, ToolKind::Pencil, 5, 2));
    assert!(tc.continue_stroke(&mut state, ToolKind::Pencil, 5, 6));
    assert!(tc.end_stroke(&mut state));
    assert!(!tc.is_stroke_active());
    assert_eq!(state.history.undo_len(), 1);

    for (x, y) in bresenham_line(0, 0, 5, 2)
        .into_iter()
        .chain(bresenham_line(5, 2, 5, 6))
    {
        assert_eq!(state.doc.get_pixel(x, y), Some(red));
    }

    assert!(state.undo());
    assert_eq!(state.doc.get_pixel(0, 0), Some(RgbaColor::TRANSPARENT));
    assert_eq!(state.doc.get_pixel(5, 6), Some(RgbaColor::TRANSPARENT));
    assert!(state.redo());
    assert_eq!(state.doc.get_pixel(5, 6), Some(red));

    assert!(!tc.begin_stroke(&mut state, ToolKind::Pencil, 0, 0));
    assert!(!tc.end_stroke(&mut state));
    assert_eq!(state.history.undo_len(), 1);

    assert!(tc.begin_stroke(&mut state, ToolKind::Eraser, 0, 0));
    assert!(tc.continue_stroke(&mut state, ToolKind::Eraser, 5, 2));
    assert!(tc.end_stroke(&mut state));
    assert_eq!(state.history.undo_len(), 2);
    assert_eq!(state.doc.get_pixel(0, 0), Some(RgbaColor::TRANSPARENT));
    assert_eq!(state.doc.get_pixel(5, 2), Some(RgbaColor::TRANSPARENT));
    assert_eq!(state.doc.get_pixel(5, 6), Some(red));

    state.apply_manage_layer("create", "Overlay").unwrap();
    state.doc.set_pixel(2, 2, half_green);
    state.apply_manage_layer("select", "Layer 1").unwrap();
    state.doc.set_pixel(2, 2, blue);
    state.doc.set_pixel(7, 7, red);

    let expected_comp = blend_over(blue, half_green);
    let undo_before_dropper = state.history.undo_len();
    let rev_before_dropper = state.revision;

    state.primary_color = RgbaColor::rgb(11, 22, 33);
    assert!(!tc.begin_stroke(&mut state, ToolKind::Eyedropper, 0, 0));
    assert_eq!(state.primary_color, RgbaColor::rgb(11, 22, 33));
    assert_eq!(state.history.undo_len(), undo_before_dropper);
    assert_eq!(state.revision, rev_before_dropper);

    assert!(!tc.begin_stroke(&mut state, ToolKind::Eyedropper, 2, 2));
    assert_eq!(state.primary_color, expected_comp);
    assert_eq!(state.history.undo_len(), undo_before_dropper);
    assert_eq!(state.revision, rev_before_dropper);

    state.apply_manage_layer("select", "Overlay").unwrap();
    state.apply_manage_layer("hide", "Overlay").unwrap();
    assert!(!tc.begin_stroke(&mut state, ToolKind::Eyedropper, 2, 2));
    assert_eq!(state.primary_color, blue);

    state.apply_manage_layer("select", "Layer 1").unwrap();
    state.primary_color = RgbaColor::rgb(99, 88, 77);
    let undo_before_bucket = state.history.undo_len();
    assert!(tc.begin_stroke(&mut state, ToolKind::BucketFill, 0, 1));
    assert_eq!(state.history.undo_len(), undo_before_bucket + 1);
    assert_eq!(state.doc.get_pixel(0, 1), Some(RgbaColor::rgb(99, 88, 77)));
    assert!(!tc.begin_stroke(&mut state, ToolKind::BucketFill, 0, 1));
    assert_eq!(state.history.undo_len(), undo_before_bucket + 1);

    assert!(state.revision > base_rev);
    state.primary_color = RgbaColor::WHITE;
    let undo_before_abort = state.history.undo_len();
    assert!(tc.begin_stroke(&mut state, ToolKind::Pencil, 1, 1));
    assert!(tc.is_stroke_active());

    state.apply_fill_rect(3, 3, 2, 2, RgbaColor::rgb(1, 2, 3));
    assert!(!tc.continue_stroke(&mut state, ToolKind::Pencil, 4, 1));
    assert!(!tc.is_stroke_active());
    assert!(!tc.end_stroke(&mut state));
    assert_eq!(state.doc.get_pixel(4, 1), Some(RgbaColor::rgb(99, 88, 77)));
    assert_eq!(state.history.undo_len(), undo_before_abort + 1);

    assert!(tc.begin_stroke(&mut state, ToolKind::Pencil, 6, 6));
    state.apply_set_pixels(&[(6, 7, RgbaColor::BLACK)]);
    assert!(!tc.end_stroke(&mut state));
    assert!(!tc.is_stroke_active());
    assert_eq!(state.history.undo_len(), undo_before_abort + 2);
}

#[test]
fn layers_management_and_porter_duff_compositing() {
    let mut doc = CanvasDocument::new_canvas(3, 2, RgbaColor::rgb(0, 0, 255)).unwrap();
    doc.add_frame();
    doc.select_frame(0).unwrap();

    assert!(doc.manage_layer("create", "   ").is_err());
    assert!(doc.manage_layer("create", "Layer 1").is_err());
    assert!(doc.manage_layer("delete", "Layer 1").is_err());
    assert!(doc.manage_layer("select", "Missing").is_err());
    assert!(doc.manage_layer("unknown_op", "Layer 1").is_err());

    doc.manage_layer("ADD", "Mid").unwrap();
    assert_eq!(doc.active_layer, 1);
    doc.set_pixel(0, 0, RgbaColor::new(255, 0, 0, 128));
    doc.set_pixel(1, 0, RgbaColor::TRANSPARENT);

    doc.manage_layer("create", "Top").unwrap();
    assert_eq!(doc.active_layer, 2);
    doc.set_pixel(0, 0, RgbaColor::new(0, 255, 0, 128));
    doc.set_pixel(2, 0, RgbaColor::rgb(255, 255, 0));

    for frame in &doc.frames {
        assert_eq!(frame.layers.len(), 3);
        assert_eq!(frame.layers[0].name, "Layer 1");
        assert_eq!(frame.layers[1].name, "Mid");
        assert_eq!(frame.layers[2].name, "Top");
    }

    let comp = doc.composite_frame(0).unwrap();
    let expected_0_0 = blend_over(
        blend_over(RgbaColor::rgb(0, 0, 255), RgbaColor::new(255, 0, 0, 128)),
        RgbaColor::new(0, 255, 0, 128),
    );
    assert_eq!(comp[0], expected_0_0);
    assert_eq!(comp[1], RgbaColor::rgb(0, 0, 255));
    assert_eq!(comp[2], RgbaColor::rgb(255, 255, 0));

    doc.manage_layer("hide", "Top").unwrap();
    assert!(!doc.frames[0].layers[2].visible);
    assert!(!doc.frames[1].layers[2].visible);
    let comp_hidden = doc.composite_frame(0).unwrap();
    assert_eq!(
        comp_hidden[0],
        blend_over(RgbaColor::rgb(0, 0, 255), RgbaColor::new(255, 0, 0, 128))
    );
    assert_eq!(comp_hidden[2], RgbaColor::rgb(0, 0, 255));

    doc.manage_layer("toggle", "Top").unwrap();
    assert!(doc.frames[0].layers[2].visible);
    doc.manage_layer("show", "Top").unwrap();
    assert!(doc.frames[1].layers[2].visible);

    doc.manage_layer("switch", "Mid").unwrap();
    assert_eq!(doc.active_layer, 1);

    doc.manage_layer("remove", "Top").unwrap();
    assert_eq!(doc.frames[0].layers.len(), 2);
    assert_eq!(doc.frames[1].layers.len(), 2);
    assert_eq!(doc.active_layer, 1);

    doc.manage_layer("delete", "Mid").unwrap();
    assert_eq!(doc.frames[0].layers.len(), 1);
    assert_eq!(doc.active_layer, 0);
    assert!(doc.manage_layer("delete", "Layer 1").is_err());
    assert!(doc.composite_frame(99).is_err());
}

#[test]
fn palette_updates_and_hex_parsing() {
    assert_eq!(
        parse_hex_color("transparent").unwrap(),
        RgbaColor::TRANSPARENT
    );
    assert_eq!(
        parse_hex_color("  TRANSPARENT ").unwrap(),
        RgbaColor::TRANSPARENT
    );
    assert_eq!(
        parse_hex_color("#abc").unwrap(),
        RgbaColor::rgb(0xAA, 0xBB, 0xCC)
    );
    assert_eq!(
        parse_hex_color("f0a").unwrap(),
        RgbaColor::rgb(0xFF, 0x00, 0xAA)
    );
    assert_eq!(
        parse_hex_color("#1234").unwrap(),
        RgbaColor::new(0x11, 0x22, 0x33, 0x44)
    );
    assert_eq!(
        parse_hex_color("f0a8").unwrap(),
        RgbaColor::new(0xFF, 0x00, 0xAA, 0x88)
    );
    assert_eq!(
        parse_hex_color("#2B2D42").unwrap(),
        RgbaColor::rgb(0x2B, 0x2D, 0x42)
    );
    assert_eq!(
        parse_hex_color("abcdef").unwrap(),
        RgbaColor::rgb(0xAB, 0xCD, 0xEF)
    );
    assert_eq!(
        parse_hex_color("#11223344").unwrap(),
        RgbaColor::new(0x11, 0x22, 0x33, 0x44)
    );
    assert_eq!(
        parse_hex_color("ff000000").unwrap(),
        RgbaColor::new(255, 0, 0, 0)
    );

    for bad in ["", "#", "#12", "#12345", "#1234567", "#123456789", "#GGGGGG", "xyz"] {
        assert!(parse_hex_color(bad).is_err(), "should reject '{}'", bad);
    }

    assert_eq!(RgbaColor::rgb(0x2B, 0x2D, 0x42).to_hex(), "#2B2D42");
    assert_eq!(RgbaColor::new(0x11, 0x22, 0x33, 0x44).to_hex(), "#11223344");
    assert_eq!(RgbaColor::TRANSPARENT.to_hex(), "#00000000");

    let mut palette = Palette::new();
    let original_len = palette.colors.len();
    assert_eq!(original_len, 16);
    assert!(palette.set_palette(vec![]).is_err());
    assert_eq!(palette.colors.len(), original_len);

    let mut state = StudioState::new();
    let rev = state.revision;
    assert!(state.apply_set_palette(vec![]).is_err());
    assert_eq!(state.revision, rev);
    assert!(!state.history.can_undo());

    let custom = vec![
        parse_hex_color("#111").unwrap(),
        parse_hex_color("#FF8800").unwrap(),
        parse_hex_color("#00FF0080").unwrap(),
    ];
    state.apply_set_palette(custom.clone()).unwrap();
    assert_eq!(state.doc.palette.colors, custom);
    assert_eq!(state.revision, rev + 1);
    assert!(state.undo());
    assert_eq!(state.doc.palette.colors.len(), 16);
    assert!(state.redo());
    assert_eq!(state.doc.palette.colors, custom);
}

#[test]
fn undo_redo_across_edits_layers_and_frames_plus_history_eviction() {
    let mut state = StudioState::new();
    state
        .apply_create_canvas(4, 4, RgbaColor::TRANSPARENT, false)
        .unwrap();
    state.history.clear();

    let red = RgbaColor::rgb(255, 0, 0);
    let blue = RgbaColor::rgb(0, 0, 255);

    assert!(state.apply_delete_frame().is_err());

    state.apply_set_pixels(&[(0, 0, red)]);
    state.apply_manage_layer("create", "FX").unwrap();
    state.apply_set_pixels(&[(1, 1, blue)]);

    state.apply_add_frame();
    assert_eq!(state.doc.frames.len(), 2);
    assert_eq!(state.doc.active_frame, 1);
    assert_eq!(state.doc.frames[1].layers.len(), 2);
    assert_eq!(state.doc.get_pixel(1, 1), Some(RgbaColor::TRANSPARENT));

    state.apply_select_frame(0).unwrap();
    state.apply_duplicate_frame();
    assert_eq!(state.doc.frames.len(), 3);
    assert_eq!(state.doc.active_frame, 1);
    assert_eq!(state.doc.get_pixel(1, 1), Some(blue));

    state.apply_delete_frame().unwrap();
    assert_eq!(state.doc.frames.len(), 2);

    assert!(state.undo());
    assert_eq!(state.doc.frames.len(), 3);
    assert_eq!(state.doc.get_pixel(1, 1), Some(blue));

    assert!(state.undo());
    assert_eq!(state.doc.frames.len(), 2);

    assert!(state.undo());
    assert_eq!(state.doc.frames.len(), 1);
    assert_eq!(state.doc.active_frame, 0);

    assert!(state.undo());
    assert_eq!(state.doc.get_pixel(1, 1), Some(RgbaColor::TRANSPARENT));

    assert!(state.undo());
    assert_eq!(state.doc.frames[0].layers.len(), 1);
    assert_eq!(state.doc.active_layer, 0);

    assert!(state.undo());
    assert_eq!(state.doc.get_pixel(0, 0), Some(RgbaColor::TRANSPARENT));
    assert!(!state.undo());

    for _ in 0..6 {
        assert!(state.redo());
    }
    assert!(!state.redo());
    assert_eq!(state.doc.frames.len(), 2);
    assert_eq!(state.doc.frames[0].layers.len(), 2);

    assert!(state.undo());
    assert!(state.history.can_redo());
    state.apply_set_pixels(&[(3, 3, red)]);
    assert!(!state.history.can_redo());

    state.history.clear();
    for i in 0..(MAX_HISTORY + 15) {
        let color = RgbaColor::rgb((i % 250 + 1) as u8, 50, 100);
        state.apply_set_pixels(&[(2, 2, color)]);
    }
    assert_eq!(state.history.undo_len(), MAX_HISTORY);
}

#[test]
fn winking_smiley_icon_asset_matches_embedded_and_generated_rgba() {
    let disk_path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("assets")
        .join("pivxel-icon.png");
    assert!(
        disk_path.is_file(),
        "Expected icon asset on disk at {:?}",
        disk_path
    );

    let disk_bytes = std::fs::read(&disk_path).expect("read assets/pivxel-icon.png");
    assert_eq!(disk_bytes, EMBEDDED_ICON_PNG);

    let disk_img = image::load_from_memory(&disk_bytes)
        .expect("decode disk icon PNG")
        .to_rgba8();
    assert_eq!(disk_img.dimensions(), (64, 64));
    let disk_rgba = disk_img.into_raw();
    assert_eq!(disk_rgba.len(), 64 * 64 * 4);

    let (ew, eh, embedded_rgba) = load_embedded_icon_rgba().expect("decode embedded icon");
    assert_eq!((ew, eh), (64, 64));
    assert_eq!(disk_rgba, embedded_rgba);

    let (gw, gh, generated_rgba) = generate_icon_rgba();
    assert_eq!((gw, gh), (64, 64));
    assert_eq!(disk_rgba, generated_rgba);

    let encoded_png = encode_icon_png().expect("encode icon PNG");
    let redecoded_rgba = image::load_from_memory(&encoded_png)
        .expect("decode encoded icon")
        .to_rgba8()
        .into_raw();
    assert_eq!(redecoded_rgba, generated_rgba);

    let has_transparent = disk_rgba.chunks_exact(4).any(|px| px[3] == 0);
    let has_opaque = disk_rgba.chunks_exact(4).any(|px| px[3] == 255);
    assert!(has_transparent, "icon must contain transparent pixels");
    assert!(has_opaque, "icon must contain opaque pixels");

    assert_eq!(&disk_rgba[0..4], &[0, 0, 0, 0]);
    for by in 0..16 {
        for bx in 0..16 {
            let base_idx = ((by * 4) * 64 + (bx * 4)) * 4;
            let base_px = &disk_rgba[base_idx..base_idx + 4];
            for dy in 0..4 {
                for dx in 0..4 {
                    let idx = ((by * 4 + dy) * 64 + (bx * 4 + dx)) * 4;
                    assert_eq!(
                        &disk_rgba[idx..idx + 4],
                        base_px,
                        "expected crisp 4x4 block at ({},{})",
                        bx,
                        by
                    );
                }
            }
        }
    }
}

#[test]
fn lossless_png_export_nearest_neighbor_scales_and_sprite_sheet() {
    let mut doc = CanvasDocument::new_canvas(3, 2, RgbaColor::TRANSPARENT).unwrap();
    let red = RgbaColor::rgb(255, 0, 0);
    let blue = RgbaColor::rgb(0, 128, 255);
    let semi = RgbaColor::new(0, 255, 0, 128);
    let gold = RgbaColor::rgb(255, 215, 0);
    let magenta = RgbaColor::rgb(255, 0, 255);

    doc.set_pixel(0, 0, red);
    doc.set_pixel(2, 1, blue);

    doc.manage_layer("create", "Top").unwrap();
    doc.set_pixel(0, 0, semi);
    doc.set_pixel(1, 0, gold);

    doc.manage_layer("create", "Hidden").unwrap();
    doc.set_pixel(1, 1, magenta);
    doc.manage_layer("hide", "Hidden").unwrap();

    let comp0 = doc.composite_frame(0).unwrap();
    assert_eq!(comp0[0], blend_over(red, semi));
    assert_eq!(comp0[1], gold);
    assert_eq!(comp0[4], RgbaColor::TRANSPARENT);
    assert_eq!(comp0[5], blue);

    assert!(scale_nearest(&comp0, 3, 2, 0).is_err());
    assert!(scale_nearest(&comp0[..4], 3, 2, 1).is_err());
    assert!(export_frame_png_bytes(&doc, 0, 0).is_err());
    assert!(export_frame_png_bytes(&doc, 5, 1).is_err());

    let out_dir = temp_test_dir("export");
    for scale in EXPORT_SCALE_PRESETS {
        let png_bytes = export_frame_png_bytes(&doc, 0, scale).expect("export frame bytes");
        let img = image::load_from_memory(&png_bytes)
            .expect("decode exported frame PNG")
            .to_rgba8();
        assert_eq!(img.dimensions(), (3 * scale, 2 * scale));

        for sy in 0..2 {
            for sx in 0..3 {
                let expected = rgba_arr(comp0[(sy * 3 + sx) as usize]);
                for dy in 0..scale {
                    for dx in 0..scale {
                        assert_eq!(
                            img.get_pixel(sx * scale + dx, sy * scale + dy).0,
                            expected,
                            "mismatch at scale={} src=({},{}) sub=({},{})",
                            scale,
                            sx,
                            sy,
                            dx,
                            dy
                        );
                    }
                }
            }
        }

        let file_path = out_dir.join(format!("frame0_{}x.png", scale));
        export_frame_png_file(&doc, 0, scale, &file_path).expect("write frame PNG");
        let file_img = image::open(&file_path).expect("open frame PNG").to_rgba8();
        assert_eq!(file_img.into_raw(), img.into_raw());
    }

    doc.add_frame();
    doc.manage_layer("select", "Layer 1").unwrap();
    let cyan = RgbaColor::rgb(0, 255, 255);
    doc.set_pixel(1, 0, cyan);

    doc.add_frame();
    let purple = RgbaColor::rgb(160, 32, 240);
    doc.set_pixel(2, 1, purple);

    assert!(render_sprite_sheet(&doc, 2, Some(0)).is_err());
    assert!(render_sprite_sheet(&doc, 0, None).is_err());
    assert!(export_sprite_sheet_png_bytes(&doc, 2, Some(0)).is_err());

    let strip_png = export_sprite_sheet_png_bytes(&doc, 2, None).expect("default strip export");
    let strip_img = image::load_from_memory(&strip_png)
        .expect("decode strip PNG")
        .to_rgba8();
    assert_eq!(strip_img.dimensions(), (18, 4));
    assert_eq!(strip_img.get_pixel(0, 0).0, rgba_arr(comp0[0]));
    assert_eq!(strip_img.get_pixel(1, 1).0, rgba_arr(comp0[0]));
    assert_eq!(strip_img.get_pixel(6 + 2, 0).0, rgba_arr(cyan));
    assert_eq!(strip_img.get_pixel(6 + 3, 1).0, rgba_arr(cyan));
    assert_eq!(strip_img.get_pixel(12 + 4, 2).0, rgba_arr(purple));
    assert_eq!(strip_img.get_pixel(12 + 5, 3).0, rgba_arr(purple));

    let grid_path = out_dir.join("sheet_2x2.png");
    export_sprite_sheet_png_file(&doc, 2, Some(2), &grid_path).expect("write grid sheet PNG");
    let grid_img = image::open(&grid_path).expect("open grid sheet PNG").to_rgba8();
    assert_eq!(grid_img.dimensions(), (12, 8));

    assert_eq!(grid_img.get_pixel(0, 0).0, rgba_arr(comp0[0]));
    assert_eq!(grid_img.get_pixel(6 + 2, 0).0, rgba_arr(cyan));
    assert_eq!(grid_img.get_pixel(4, 4 + 2).0, rgba_arr(purple));

    for py in 4..8 {
        for px in 6..12 {
            assert_eq!(
                grid_img.get_pixel(px, py).0,
                [0, 0, 0, 0],
                "trailing unused sprite-sheet cell must be transparent at ({},{})",
                px,
                py
            );
        }
    }

    let _ = std::fs::remove_dir_all(&out_dir);
}
