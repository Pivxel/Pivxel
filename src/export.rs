use std::path::Path;

use image::codecs::png::PngEncoder;
use image::{ExtendedColorType, ImageEncoder};

use crate::canvas::{CanvasDocument, RgbaColor};

pub const EXPORT_SCALE_PRESETS: [u32; 4] = [1, 2, 4, 8];
pub const MAX_EXPORT_PIXELS: usize = 134_217_728;

pub fn scale_nearest(
    pixels: &[RgbaColor],
    width: u32,
    height: u32,
    scale: u32,
) -> Result<(u32, u32, Vec<u8>), String> {
    if scale == 0 {
        return Err("Scale factor must be >= 1".to_string());
    }
    if width == 0 || height == 0 {
        return Err("Dimensions must be >= 1".to_string());
    }
    let expected_len = (width as usize)
        .checked_mul(height as usize)
        .ok_or_else(|| "Image dimensions overflow".to_string())?;
    if pixels.len() != expected_len {
        return Err(format!(
            "Pixel buffer length {} does not match {}x{}",
            pixels.len(),
            width,
            height
        ));
    }

    let out_w = width
        .checked_mul(scale)
        .ok_or_else(|| "Scaled width overflow".to_string())?;
    let out_h = height
        .checked_mul(scale)
        .ok_or_else(|| "Scaled height overflow".to_string())?;
    let out_pixels = (out_w as usize)
        .checked_mul(out_h as usize)
        .ok_or_else(|| "Scaled buffer size overflow".to_string())?;
    if out_pixels > MAX_EXPORT_PIXELS {
        return Err("Export dimensions exceed maximum export pixel limit".to_string());
    }
    let out_bytes = out_pixels
        .checked_mul(4)
        .ok_or_else(|| "Scaled buffer size overflow".to_string())?;

    let mut out = Vec::with_capacity(out_bytes);
    let sw = width as usize;
    let s = scale as usize;

    for sy in 0..height as usize {
        let row_start = sy * sw;
        for _ in 0..s {
            for sx in 0..sw {
                let p = pixels[row_start + sx];
                for _ in 0..s {
                    out.push(p.r);
                    out.push(p.g);
                    out.push(p.b);
                    out.push(p.a);
                }
            }
        }
    }

    Ok((out_w, out_h, out))
}

pub fn encode_rgba_png(width: u32, height: u32, rgba: &[u8]) -> Result<Vec<u8>, String> {
    let expected = (width as usize)
        .checked_mul(height as usize)
        .and_then(|n| n.checked_mul(4))
        .ok_or_else(|| "Image dimensions overflow".to_string())?;
    if rgba.len() != expected {
        return Err(format!(
            "RGBA byte length {} does not match {}x{}x4",
            rgba.len(),
            width,
            height
        ));
    }

    let mut png_bytes = Vec::new();
    let encoder = PngEncoder::new(&mut png_bytes);
    encoder
        .write_image(rgba, width, height, ExtendedColorType::Rgba8)
        .map_err(|e| format!("PNG encoding failed: {}", e))?;
    Ok(png_bytes)
}

pub fn export_frame_png_bytes(
    doc: &CanvasDocument,
    frame_idx: usize,
    scale: u32,
) -> Result<Vec<u8>, String> {
    let composited = doc.composite_frame(frame_idx)?;
    let (out_w, out_h, rgba) = scale_nearest(&composited, doc.width, doc.height, scale)?;
    encode_rgba_png(out_w, out_h, &rgba)
}

pub fn export_frame_png_file(
    doc: &CanvasDocument,
    frame_idx: usize,
    scale: u32,
    path: &Path,
) -> Result<(), String> {
    let bytes = export_frame_png_bytes(doc, frame_idx, scale)?;
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("Failed to create output directory: {}", e))?;
        }
    }
    std::fs::write(path, bytes).map_err(|e| format!("Failed to write PNG file: {}", e))
}

pub fn render_sprite_sheet(
    doc: &CanvasDocument,
    scale: u32,
    columns: Option<u32>,
) -> Result<(u32, u32, Vec<u8>), String> {
    if scale == 0 {
        return Err("Scale factor must be >= 1".to_string());
    }
    if columns == Some(0) {
        return Err("Sprite sheet columns must be >= 1".to_string());
    }
    if doc.frames.is_empty() {
        return Err("Document has no frames".to_string());
    }

    let frame_count = u32::try_from(doc.frames.len())
        .map_err(|_| "Frame count overflow".to_string())?;
    let cols = columns.unwrap_or(frame_count);
    let rows = frame_count.div_ceil(cols);

    let fw_scaled = doc
        .width
        .checked_mul(scale)
        .ok_or_else(|| "Scaled frame width overflow".to_string())?;
    let fh_scaled = doc
        .height
        .checked_mul(scale)
        .ok_or_else(|| "Scaled frame height overflow".to_string())?;
    let sheet_w = cols
        .checked_mul(fw_scaled)
        .ok_or_else(|| "Sprite sheet width overflow".to_string())?;
    let sheet_h = rows
        .checked_mul(fh_scaled)
        .ok_or_else(|| "Sprite sheet height overflow".to_string())?;

    let total_pixels = (sheet_w as usize)
        .checked_mul(sheet_h as usize)
        .ok_or_else(|| "Sprite sheet buffer size overflow".to_string())?;
    if total_pixels > MAX_EXPORT_PIXELS {
        return Err("Sprite sheet dimensions exceed maximum export pixel limit".to_string());
    }
    let total_bytes = total_pixels
        .checked_mul(4)
        .ok_or_else(|| "Sprite sheet buffer size overflow".to_string())?;
    let mut sheet = vec![0u8; total_bytes];

    let cell_row_bytes = (fw_scaled as usize) * 4;
    let sheet_row_bytes = (sheet_w as usize) * 4;

    for idx in 0..doc.frames.len() {
        let composited = doc.composite_frame(idx)?;
        let (_, _, frame_rgba) = scale_nearest(&composited, doc.width, doc.height, scale)?;

        let col = (idx as u32) % cols;
        let row = (idx as u32) / cols;
        let dst_x_bytes = (col as usize) * cell_row_bytes;
        let dst_y_start = (row as usize) * (fh_scaled as usize);

        for fy in 0..fh_scaled as usize {
            let src_off = fy * cell_row_bytes;
            let dst_off = (dst_y_start + fy) * sheet_row_bytes + dst_x_bytes;
            sheet[dst_off..dst_off + cell_row_bytes]
                .copy_from_slice(&frame_rgba[src_off..src_off + cell_row_bytes]);
        }
    }

    Ok((sheet_w, sheet_h, sheet))
}

pub fn export_sprite_sheet_png_bytes(
    doc: &CanvasDocument,
    scale: u32,
    columns: Option<u32>,
) -> Result<Vec<u8>, String> {
    let (sheet_w, sheet_h, rgba) = render_sprite_sheet(doc, scale, columns)?;
    encode_rgba_png(sheet_w, sheet_h, &rgba)
}

pub fn export_sprite_sheet_png_file(
    doc: &CanvasDocument,
    scale: u32,
    columns: Option<u32>,
    path: &Path,
) -> Result<(), String> {
    let bytes = export_sprite_sheet_png_bytes(doc, scale, columns)?;
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("Failed to create output directory: {}", e))?;
        }
    }
    std::fs::write(path, bytes).map_err(|e| format!("Failed to write sprite sheet PNG: {}", e))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scale_nearest_and_sprite_sheet_export() {
        let mut doc = CanvasDocument::new_canvas(2, 2, RgbaColor::TRANSPARENT).unwrap();
        let red = RgbaColor::rgb(255, 0, 0);
        let blue = RgbaColor::rgb(0, 0, 255);
        doc.set_pixel(0, 0, red);
        doc.add_frame();
        doc.set_pixel(1, 1, blue);

        for scale in EXPORT_SCALE_PRESETS {
            let png = export_frame_png_bytes(&doc, 0, scale).unwrap();
            let decoded = image::load_from_memory(&png).unwrap().to_rgba8();
            assert_eq!(decoded.dimensions(), (2 * scale, 2 * scale));
            assert_eq!(decoded.get_pixel(0, 0).0, [255, 0, 0, 255]);
            assert_eq!(decoded.get_pixel(scale - 1, scale - 1).0, [255, 0, 0, 255]);
            assert_eq!(decoded.get_pixel(scale, 0).0, [0, 0, 0, 0]);
        }

        assert!(render_sprite_sheet(&doc, 2, Some(0)).is_err());
        let sheet_png = export_sprite_sheet_png_bytes(&doc, 2, None).unwrap();
        let sheet_img = image::load_from_memory(&sheet_png).unwrap().to_rgba8();
        assert_eq!(sheet_img.dimensions(), (8, 4));
        assert_eq!(sheet_img.get_pixel(0, 0).0, [255, 0, 0, 255]);
        assert_eq!(sheet_img.get_pixel(6, 2).0, [0, 0, 255, 255]);
    }

    #[test]
    fn export_rejects_excessive_pixel_budgets() {
        let doc = CanvasDocument::new_canvas(1, 1, RgbaColor::BLACK).unwrap();
        let err = render_sprite_sheet(&doc, 1, Some(u32::MAX)).unwrap_err();
        assert!(err.contains("maximum export pixel limit"));

        let pixels = vec![RgbaColor::BLACK; 2];
        let scale_err = scale_nearest(&pixels, 2, 1, 10_000).unwrap_err();
        assert!(scale_err.contains("maximum export pixel limit"));
    }
}
