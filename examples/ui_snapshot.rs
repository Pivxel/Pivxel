//! Headless UI snapshot: renders the Pivxel window into a PNG without opening it.
//! Usage: cargo run --example ui_snapshot -- out.png [width] [height] [scene]
use pivxel::app::PivxelApp;
use pivxel::canvas::StudioState;
use pivxel::ui::McpStatus;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let out = args.get(1).cloned().unwrap_or_else(|| "ui_snapshot.png".into());
    let w: u32 = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(1200);
    let h: u32 = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(760);
    let scene = args.get(4).cloned().unwrap_or_default();
    let mut app = PivxelApp::new(StudioState::new_shared(), McpStatus::Off, None);
    app.snapshot_scene(&scene);
    app.render_ui_frame(w, h);
    app.render_ui_frame(w, h);
    let fb = app.framebuffer();
    image::save_buffer(&out, &fb.pixels, fb.width, fb.height, image::ColorType::Rgba8).unwrap();
    println!("{} ({}x{})", out, fb.width, fb.height);
}
