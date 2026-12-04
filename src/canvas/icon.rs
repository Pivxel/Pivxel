use image::codecs::png::PngEncoder;
use image::{ExtendedColorType, ImageEncoder};

use super::palette::RgbaColor;

const BASE_ICON_SIZE: usize = 16;
const ICON_SCALE: usize = 4;

pub const EMBEDDED_ICON_PNG: &[u8] = include_bytes!("../../assets/pivxel-icon.png");

const ICON_GRID: [&str; BASE_ICON_SIZE] = [
    ".....OOOOOO.....",
    "...OOYYYYYYOO...",
    "..OYYYYYYYYYYO..",
    ".OYYYYYYYYYYYSO.",
    ".OYYYYYYYYYYYSO.",
    "OYYYYOYYYYYYYYSO",
    "OYYYYOYYYOOOYYSO",
    "OYYYYYYYYYYYYYSO",
    "OYYYYYYYYYYYYSSO",
    "OYYYOYYYYYYOYYSO",
    "OYYYYOOOOOOYYSSO",
    ".OYYYYYYYYYYSSO.",
    ".OYYYYYYYYYSSSO.",
    "..OYYYYYYSSSSO..",
    "...OOSSSSSSOO...",
    ".....OOOOOO.....",
];

fn grid_color(ch: u8) -> RgbaColor {
    match ch {
        b'O' => RgbaColor::rgb(0x2B, 0x2D, 0x42),
        b'Y' => RgbaColor::rgb(0xFF, 0xD9, 0x3D),
        b'S' => RgbaColor::rgb(0xF4, 0xA2, 0x61),
        _ => RgbaColor::TRANSPARENT,
    }
}

pub fn generate_icon_rgba() -> (u32, u32, Vec<u8>) {
    let out_dim = (BASE_ICON_SIZE * ICON_SCALE) as u32;
    let mut out = Vec::with_capacity((out_dim as usize) * (out_dim as usize) * 4);

    for row in ICON_GRID {
        let bytes = row.as_bytes();
        for _ in 0..ICON_SCALE {
            for &ch in bytes {
                let c = grid_color(ch);
                for _ in 0..ICON_SCALE {
                    out.push(c.r);
                    out.push(c.g);
                    out.push(c.b);
                    out.push(c.a);
                }
            }
        }
    }

    (out_dim, out_dim, out)
}

pub fn encode_icon_png() -> Result<Vec<u8>, String> {
    let (w, h, rgba) = generate_icon_rgba();
    let mut png_bytes = Vec::new();
    let encoder = PngEncoder::new(&mut png_bytes);
    encoder
        .write_image(&rgba, w, h, ExtendedColorType::Rgba8)
        .map_err(|e| format!("Failed to encode icon PNG: {}", e))?;
    Ok(png_bytes)
}

pub fn load_embedded_icon_rgba() -> Result<(u32, u32, Vec<u8>), String> {
    let img = image::load_from_memory(EMBEDDED_ICON_PNG)
        .map_err(|e| format!("Failed to decode embedded icon PNG: {}", e))?;
    let rgba = img.to_rgba8();
    let (w, h) = rgba.dimensions();
    Ok((w, h, rgba.into_raw()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_icon_matches_generated_rgba() {
        let (gw, gh, g_rgba) = generate_icon_rgba();
        assert_eq!((gw, gh), (64, 64));
        assert_eq!(g_rgba.len(), 64 * 64 * 4);

        let (ew, eh, e_rgba) = load_embedded_icon_rgba().expect("decode embedded icon");
        assert_eq!((ew, eh), (64, 64));
        assert_eq!(e_rgba, g_rgba);

        let has_transparent = e_rgba.chunks_exact(4).any(|px| px[3] == 0);
        let has_opaque = e_rgba.chunks_exact(4).any(|px| px[3] == 255);
        assert!(has_transparent);
        assert!(has_opaque);
    }
}
