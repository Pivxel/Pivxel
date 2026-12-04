// cargo run --example gif_frames -- in.gif out.png : lays all GIF frames side by side
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let mut opts = gif::DecodeOptions::new();
    opts.set_color_output(gif::ColorOutput::RGBA);
    let mut dec = opts.read_info(std::fs::File::open(&a[1]).unwrap()).unwrap();
    let (w, h) = (dec.width() as u32, dec.height() as u32);
    let mut frames = Vec::new();
    while let Some(f) = dec.read_next_frame().unwrap() {
        println!("frame {} delay {}cs {}x{}", frames.len(), f.delay, f.width, f.height);
        frames.push(f.buffer.to_vec());
    }
    let mut sheet = image::RgbaImage::from_pixel(w * frames.len() as u32 + 4 * frames.len() as u32, h, image::Rgba([40, 40, 50, 255]));
    for (i, f) in frames.iter().enumerate() {
        let img = image::RgbaImage::from_raw(w, h, f.clone()).unwrap();
        for (x, y, p) in img.enumerate_pixels() {
            if p.0[3] > 0 { sheet.put_pixel(x + i as u32 * (w + 4), y, *p); }
        }
    }
    sheet.save(&a[2]).unwrap();
}
