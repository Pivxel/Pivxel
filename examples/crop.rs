// cargo run --example crop -- in.png out.png x y w h scale
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let img = image::open(&a[1]).unwrap().to_rgba8();
    let n = |i: usize| a[i].parse::<u32>().unwrap();
    let (x, y, w, h, s) = (n(3), n(4), n(5), n(6), n(7));
    let sub = image::imageops::crop_imm(&img, x, y, w, h).to_image();
    image::imageops::resize(&sub, w * s, h * s, image::imageops::FilterType::Nearest).save(&a[2]).unwrap();
}
