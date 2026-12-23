//! Rendered-frame measurements and storyboard contact-sheet composition for
//! the Scene3D directing workflow. Image decoding/encoding stays in this crate
//! so the CLI does not grow a second PNG dependency.

#[derive(Clone, Debug, PartialEq)]
pub struct FrameStats {
    pub width: u32,
    pub height: u32,
    pub mean_luma: f32,
    pub luma_std: f32,
    pub dark_fraction: f32,
    pub bright_fraction: f32,
    pub mean_saturation: f32,
}

pub fn frame_png_stats(png: &[u8]) -> Result<FrameStats, String> {
    let image = image::load_from_memory(png)
        .map_err(|error| format!("preview frame is not a readable image: {error}"))?
        .to_rgb8();
    let (width, height) = image.dimensions();
    let count = (width as f64 * height as f64).max(1.0);
    let mut sum = 0.0f64;
    let mut sum_sq = 0.0f64;
    let mut dark = 0.0f64;
    let mut bright = 0.0f64;
    let mut saturation = 0.0f64;
    for pixel in image.pixels() {
        let r = pixel[0] as f64 / 255.0;
        let g = pixel[1] as f64 / 255.0;
        let b = pixel[2] as f64 / 255.0;
        let luma = 0.2126 * r + 0.7152 * g + 0.0722 * b;
        sum += luma;
        sum_sq += luma * luma;
        if luma < 0.04 {
            dark += 1.0;
        }
        if luma > 0.95 {
            bright += 1.0;
        }
        let maximum = r.max(g).max(b);
        let minimum = r.min(g).min(b);
        saturation += if maximum > 1e-6 {
            (maximum - minimum) / maximum
        } else {
            0.0
        };
    }
    let mean = sum / count;
    let variance = (sum_sq / count - mean * mean).max(0.0);
    Ok(FrameStats {
        width,
        height,
        mean_luma: mean as f32,
        luma_std: variance.sqrt() as f32,
        dark_fraction: (dark / count) as f32,
        bright_fraction: (bright / count) as f32,
        mean_saturation: (saturation / count) as f32,
    })
}

fn glyph(character: char) -> [u8; 7] {
    // 5x7 bitmaps; bit 4 is the leftmost column.
    match character.to_ascii_uppercase() {
        'A' => [
            0b01110, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001,
        ],
        'B' => [
            0b11110, 0b10001, 0b10001, 0b11110, 0b10001, 0b10001, 0b11110,
        ],
        'C' => [
            0b01110, 0b10001, 0b10000, 0b10000, 0b10000, 0b10001, 0b01110,
        ],
        'D' => [
            0b11110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b11110,
        ],
        'E' => [
            0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b11111,
        ],
        'F' => [
            0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b10000,
        ],
        'G' => [
            0b01110, 0b10001, 0b10000, 0b10111, 0b10001, 0b10001, 0b01110,
        ],
        'H' => [
            0b10001, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001,
        ],
        'I' => [
            0b01110, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110,
        ],
        'J' => [
            0b00111, 0b00010, 0b00010, 0b00010, 0b00010, 0b10010, 0b01100,
        ],
        'K' => [
            0b10001, 0b10010, 0b10100, 0b11000, 0b10100, 0b10010, 0b10001,
        ],
        'L' => [
            0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b11111,
        ],
        'M' => [
            0b10001, 0b11011, 0b10101, 0b10101, 0b10001, 0b10001, 0b10001,
        ],
        'N' => [
            0b10001, 0b11001, 0b10101, 0b10011, 0b10001, 0b10001, 0b10001,
        ],
        'O' => [
            0b01110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110,
        ],
        'P' => [
            0b11110, 0b10001, 0b10001, 0b11110, 0b10000, 0b10000, 0b10000,
        ],
        'Q' => [
            0b01110, 0b10001, 0b10001, 0b10001, 0b10101, 0b10010, 0b01101,
        ],
        'R' => [
            0b11110, 0b10001, 0b10001, 0b11110, 0b10100, 0b10010, 0b10001,
        ],
        'S' => [
            0b01111, 0b10000, 0b10000, 0b01110, 0b00001, 0b00001, 0b11110,
        ],
        'T' => [
            0b11111, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100,
        ],
        'U' => [
            0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110,
        ],
        'V' => [
            0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01010, 0b00100,
        ],
        'W' => [
            0b10001, 0b10001, 0b10001, 0b10101, 0b10101, 0b10101, 0b01010,
        ],
        'X' => [
            0b10001, 0b10001, 0b01010, 0b00100, 0b01010, 0b10001, 0b10001,
        ],
        'Y' => [
            0b10001, 0b10001, 0b01010, 0b00100, 0b00100, 0b00100, 0b00100,
        ],
        'Z' => [
            0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b10000, 0b11111,
        ],
        '0' => [
            0b01110, 0b10001, 0b10011, 0b10101, 0b11001, 0b10001, 0b01110,
        ],
        '1' => [
            0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110,
        ],
        '2' => [
            0b01110, 0b10001, 0b00001, 0b00110, 0b01000, 0b10000, 0b11111,
        ],
        '3' => [
            0b11110, 0b00001, 0b00001, 0b01110, 0b00001, 0b00001, 0b11110,
        ],
        '4' => [
            0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010,
        ],
        '5' => [
            0b11111, 0b10000, 0b11110, 0b00001, 0b00001, 0b10001, 0b01110,
        ],
        '6' => [
            0b00110, 0b01000, 0b10000, 0b11110, 0b10001, 0b10001, 0b01110,
        ],
        '7' => [
            0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b01000, 0b01000,
        ],
        '8' => [
            0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110,
        ],
        '9' => [
            0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00010, 0b01100,
        ],
        '-' => [
            0b00000, 0b00000, 0b00000, 0b11111, 0b00000, 0b00000, 0b00000,
        ],
        '_' => [
            0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b11111,
        ],
        '.' => [
            0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b00110, 0b00110,
        ],
        ':' => [
            0b00000, 0b00110, 0b00110, 0b00000, 0b00110, 0b00110, 0b00000,
        ],
        '/' => [
            0b00001, 0b00001, 0b00010, 0b00100, 0b01000, 0b10000, 0b10000,
        ],
        '#' => [
            0b01010, 0b01010, 0b11111, 0b01010, 0b11111, 0b01010, 0b01010,
        ],
        '(' => [
            0b00010, 0b00100, 0b01000, 0b01000, 0b01000, 0b00100, 0b00010,
        ],
        ')' => [
            0b01000, 0b00100, 0b00010, 0b00010, 0b00010, 0b00100, 0b01000,
        ],
        '[' => [
            0b01110, 0b01000, 0b01000, 0b01000, 0b01000, 0b01000, 0b01110,
        ],
        ']' => [
            0b01110, 0b00010, 0b00010, 0b00010, 0b00010, 0b00010, 0b01110,
        ],
        ' ' => [0; 7],
        _ => [
            0b01110, 0b10001, 0b00010, 0b00100, 0b00100, 0b00000, 0b00100,
        ],
    }
}

fn draw_text(
    image: &mut image::RgbaImage,
    x: i64,
    y: i64,
    text: &str,
    scale: i64,
    color: image::Rgba<u8>,
    max_x: i64,
) {
    let mut cursor = x;
    for character in text.chars() {
        let advance = 6 * scale;
        if cursor + advance > max_x {
            break;
        }
        let rows = glyph(character);
        for (row, bits) in rows.iter().enumerate() {
            for col in 0..5 {
                if bits & (1 << (4 - col)) != 0 {
                    for dy in 0..scale {
                        for dx in 0..scale {
                            let px = cursor + col * scale + dx;
                            let py = y + row as i64 * scale + dy;
                            if px >= 0
                                && py >= 0
                                && (px as u32) < image.width()
                                && (py as u32) < image.height()
                            {
                                image.put_pixel(px as u32, py as u32, color);
                            }
                        }
                    }
                }
            }
        }
        cursor += advance;
    }
}

pub fn compose_contact_sheet_png(
    frames: &[Vec<u8>],
    columns: u32,
    cell_width: u32,
    cell_height: u32,
    labels: &[String],
) -> Result<Vec<u8>, String> {
    if frames.is_empty() {
        return Err("a contact sheet needs at least one frame".to_owned());
    }
    if columns == 0 || cell_width < 16 || cell_height < 16 {
        return Err("contact sheet geometry is too small".to_owned());
    }
    let columns = columns as usize;
    let rows = frames.len().div_ceil(columns);
    let sheet_width = cell_width
        .checked_mul(columns as u32)
        .ok_or_else(|| "contact sheet is too wide".to_owned())?;
    let sheet_height = cell_height
        .checked_mul(rows as u32)
        .ok_or_else(|| "contact sheet is too tall".to_owned())?;
    let mut sheet =
        image::RgbaImage::from_pixel(sheet_width, sheet_height, image::Rgba([8, 10, 14, 255]));
    let scale = (cell_height as i64 / 160).clamp(1, 3);
    let footer_height = (7 * scale + 12) as u32;
    for (index, png) in frames.iter().enumerate() {
        let decoded = image::load_from_memory(png)
            .map_err(|error| format!("preview frame {index} is not readable: {error}"))?
            .to_rgba8();
        let resized = image::imageops::resize(
            &decoded,
            cell_width,
            cell_height,
            image::imageops::FilterType::Triangle,
        );
        let x = (index % columns) as i64 * cell_width as i64;
        let y = (index / columns) as i64 * cell_height as i64;
        image::imageops::overlay(&mut sheet, &resized, x, y);
        // footer strip + index/time label
        let strip_y = (y + cell_height as i64 - footer_height as i64).max(0);
        for py in strip_y..(y + cell_height as i64) {
            for px in x..(x + cell_width as i64) {
                if px >= 0 && py >= 0 && (px as u32) < sheet_width && (py as u32) < sheet_height {
                    sheet.put_pixel(px as u32, py as u32, image::Rgba([12, 15, 20, 255]));
                }
            }
        }
        let label = labels.get(index).map(String::as_str).unwrap_or("");
        draw_text(
            &mut sheet,
            x + 6 * scale,
            strip_y + 5 * scale,
            &format!("{:02} {label}", index + 1),
            scale,
            image::Rgba([238, 241, 246, 255]),
            x + cell_width as i64 - 4 * scale,
        );
        // cell border
        for px in x..(x + cell_width as i64) {
            if px >= 0 && (px as u32) < sheet_width {
                if y >= 0 && (y as u32) < sheet_height {
                    sheet.put_pixel(px as u32, y as u32, image::Rgba([42, 48, 58, 255]));
                }
                let bottom = y + cell_height as i64 - 1;
                if bottom >= 0 && (bottom as u32) < sheet_height {
                    sheet.put_pixel(px as u32, bottom as u32, image::Rgba([42, 48, 58, 255]));
                }
            }
        }
        for py in y..(y + cell_height as i64) {
            if py >= 0 && (py as u32) < sheet_height {
                if x >= 0 && (x as u32) < sheet_width {
                    sheet.put_pixel(x as u32, py as u32, image::Rgba([42, 48, 58, 255]));
                }
                let right = x + cell_width as i64 - 1;
                if right >= 0 && (right as u32) < sheet_width {
                    sheet.put_pixel(right as u32, py as u32, image::Rgba([42, 48, 58, 255]));
                }
            }
        }
    }
    crate::encode_png(sheet_width, sheet_height, sheet.as_raw())
        .map_err(|error| format!("could not encode contact sheet PNG: {error:?}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_stats_detect_dark_and_bright_frames() {
        let dark = crate::encode_png(4, 4, &[0u8; 4 * 4 * 4]).unwrap();
        let stats = frame_png_stats(&dark).unwrap();
        assert_eq!(stats.width, 4);
        assert!(stats.mean_luma < 0.01);
        assert!(stats.dark_fraction > 0.99);
        let bright = crate::encode_png(4, 4, &[255u8; 4 * 4 * 4]).unwrap();
        let stats = frame_png_stats(&bright).unwrap();
        assert!(stats.mean_luma > 0.99);
        assert!(stats.bright_fraction > 0.99);
    }

    #[test]
    fn contact_sheet_composes_labelled_cells() {
        let frame = crate::encode_png(4, 4, &[80u8; 4 * 4 * 4]).unwrap();
        let sheet = compose_contact_sheet_png(
            &[frame.clone(), frame],
            2,
            64,
            48,
            &["SHOT-01 MID".to_owned(), "SHOT-02 MID".to_owned()],
        )
        .unwrap();
        let stats = frame_png_stats(&sheet).unwrap();
        assert_eq!(stats.width, 128);
        assert_eq!(stats.height, 48);
    }
}
