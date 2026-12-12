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

/// Seasonal variant shown as the window icon from December 1 to January 6:
/// the same winking face in a Santa hat, with cold cheeks and snowflakes.
const WINTER_ICON_GRID: [&str; BASE_ICON_SIZE] = [
    ".C....OOOOO.....",
    "CCC.OORRRRrOOOO.",
    ".C.ORRRRRRRrrWWO",
    ".OWWWWWWWWWWOWbO",
    ".ObbWWWWWWWbbOO.",
    "OYYYYOYYYYYYYYSO",
    "OYYYYOYYYOOOYYSO",
    "OYYYYYYYYYYYYYSO",
    "OYPPYYYYYYYPPSSO",
    "OYYYOYYYYYYOYYSO",
    "OYYYYOOOOOOYYSSO",
    ".OYYYYYYYYYYSSO.",
    ".OYYYYYYYYYSSSO.",
    "..OYYYYYYSSSSOC.",
    ".C.OOSSSSSSOOCCC",
    ".....OOOOOO...C.",
];

fn grid_color(ch: u8) -> RgbaColor {
    match ch {
        b'O' => RgbaColor::rgb(0x2B, 0x2D, 0x42),
        b'Y' => RgbaColor::rgb(0xFF, 0xD9, 0x3D),
        b'S' => RgbaColor::rgb(0xF4, 0xA2, 0x61),
        b'R' => RgbaColor::rgb(0xD6, 0x28, 0x39), // hat
        b'r' => RgbaColor::rgb(0x9E, 0x1B, 0x32), // hat fold
        b'W' => RgbaColor::rgb(0xF4, 0xF8, 0xFF), // fur trim / pom-pom
        b'b' => RgbaColor::rgb(0xA8, 0xD8, 0xF0), // icy shading on the fur
        b'P' => RgbaColor::rgb(0xFF, 0x8F, 0xA3), // cold cheeks
        b'C' => RgbaColor::rgb(0xBD, 0xE8, 0xFF), // snowflakes
        _ => RgbaColor::TRANSPARENT,
    }
}

pub fn generate_icon_rgba() -> (u32, u32, Vec<u8>) {
    render_grid(&ICON_GRID)
}

pub fn generate_winter_icon_rgba() -> (u32, u32, Vec<u8>) {
    render_grid(&WINTER_ICON_GRID)
}

fn render_grid(grid: &[&str; BASE_ICON_SIZE]) -> (u32, u32, Vec<u8>) {
    let out_dim = (BASE_ICON_SIZE * ICON_SCALE) as u32;
    let mut out = Vec::with_capacity((out_dim as usize) * (out_dim as usize) * 4);

    for row in grid {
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

/// True from December 1 through January 6 (UTC), when the winter icon is used.
pub fn is_winter_season(unix_secs: u64) -> bool {
    let (month, day) = month_day_from_unix(unix_secs);
    month == 12 || (month == 1 && day <= 6)
}

/// Civil (month, day) in UTC for a Unix timestamp (Howard Hinnant's days-to-civil).
fn month_day_from_unix(unix_secs: u64) -> (u32, u32) {
    let z = (unix_secs / 86_400) as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (month, day)
}

/// The window icon: the winter variant during the holidays, otherwise the
/// regular embedded icon.
pub fn window_icon_rgba() -> Result<(u32, u32, Vec<u8>), String> {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    if is_winter_season(now) {
        Ok(generate_winter_icon_rgba())
    } else {
        load_embedded_icon_rgba()
    }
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

    #[test]
    fn winter_icon_has_known_colors_only() {
        for row in WINTER_ICON_GRID {
            assert_eq!(row.len(), BASE_ICON_SIZE);
            for ch in row.bytes() {
                assert!(ch == b'.' || grid_color(ch).a == 255, "unknown icon color {}", ch as char);
            }
        }
        let (w, h, rgba) = generate_winter_icon_rgba();
        assert_eq!((w, h, rgba.len()), (64, 64, 64 * 64 * 4));
    }

    #[test]
    fn winter_season_window() {
        // 2026-12-01, 2026-12-25, 2027-01-06 are in; 2026-11-30 and 2027-01-07 are out.
        assert!(is_winter_season(1_796_083_200));
        assert!(is_winter_season(1_798_156_800));
        assert!(is_winter_season(1_799_193_600));
        assert!(!is_winter_season(1_796_083_200 - 86_400));
        assert!(!is_winter_season(1_799_193_600 + 86_400));
        assert_eq!(month_day_from_unix(951_782_400), (2, 29)); // 2000-02-29
    }
}
