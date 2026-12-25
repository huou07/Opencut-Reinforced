//! A baseline JPEG encoder for the remote preview proxy.
//!
//! The `image` crate's encoder writes three full-resolution blocks per MCU and
//! converts each coefficient through an `f32` division. For a preview proxy the
//! picture is a small moving JPEG, so this encoder uses the standard T.81
//! 4:2:0 MCU (four luma blocks, one Cb and one Cr), a separable fixed-point DCT
//! and pre-scaled quantisation reciprocals. It writes standard Huffman tables,
//! so any browser, Flutter codec or `image` decoder reads the result.

use std::sync::OnceLock;

const ZIGZAG: [usize; 64] = [
    0, 1, 8, 16, 9, 2, 3, 10, 17, 24, 32, 25, 18, 11, 4, 5, 12, 19, 26, 33, 40, 48, 41, 34, 27, 20,
    13, 6, 7, 14, 21, 28, 35, 42, 49, 56, 57, 50, 43, 36, 29, 22, 15, 23, 30, 37, 44, 51, 58, 59,
    52, 45, 38, 31, 39, 46, 53, 60, 61, 54, 47, 55, 62, 63,
];

#[rustfmt::skip]
const LUMA_QTABLE: [u8; 64] = [
    16, 11, 10, 16, 24, 40, 51, 61,
    12, 12, 14, 19, 26, 58, 60, 55,
    14, 13, 16, 24, 40, 57, 69, 56,
    14, 17, 22, 29, 51, 87, 80, 62,
    18, 22, 37, 56, 68, 109, 103, 77,
    24, 35, 55, 64, 81, 104, 113, 92,
    49, 64, 78, 87, 103, 121, 120, 101,
    72, 92, 95, 98, 112, 100, 103, 99,
];

#[rustfmt::skip]
const CHROMA_QTABLE: [u8; 64] = [
    17, 18, 24, 47, 99, 99, 99, 99,
    18, 21, 26, 66, 99, 99, 99, 99,
    24, 26, 56, 99, 99, 99, 99, 99,
    47, 66, 99, 99, 99, 99, 99, 99,
    99, 99, 99, 99, 99, 99, 99, 99,
    99, 99, 99, 99, 99, 99, 99, 99,
    99, 99, 99, 99, 99, 99, 99, 99,
    99, 99, 99, 99, 99, 99, 99, 99,
];

const LUMA_DC_LENGTHS: [u8; 16] = [
    0x00, 0x01, 0x05, 0x01, 0x01, 0x01, 0x01, 0x01, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
];
const LUMA_DC_VALUES: [u8; 12] = [
    0x00, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0A, 0x0B,
];
const CHROMA_DC_LENGTHS: [u8; 16] = [
    0x00, 0x03, 0x01, 0x01, 0x01, 0x01, 0x01, 0x01, 0x01, 0x01, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00,
];
const CHROMA_DC_VALUES: [u8; 12] = [
    0x00, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0A, 0x0B,
];
const LUMA_AC_LENGTHS: [u8; 16] = [
    0x00, 0x02, 0x01, 0x03, 0x03, 0x02, 0x04, 0x03, 0x05, 0x05, 0x04, 0x04, 0x00, 0x00, 0x01, 0x7D,
];
#[rustfmt::skip]
const LUMA_AC_VALUES: [u8; 162] = [
    0x01, 0x02, 0x03, 0x00, 0x04, 0x11, 0x05, 0x12, 0x21, 0x31, 0x41, 0x06, 0x13, 0x51, 0x61, 0x07,
    0x22, 0x71, 0x14, 0x32, 0x81, 0x91, 0xA1, 0x08, 0x23, 0x42, 0xB1, 0xC1, 0x15, 0x52, 0xD1, 0xF0,
    0x24, 0x33, 0x62, 0x72, 0x82, 0x09, 0x0A, 0x16, 0x17, 0x18, 0x19, 0x1A, 0x25, 0x26, 0x27, 0x28,
    0x29, 0x2A, 0x34, 0x35, 0x36, 0x37, 0x38, 0x39, 0x3A, 0x43, 0x44, 0x45, 0x46, 0x47, 0x48, 0x49,
    0x4A, 0x53, 0x54, 0x55, 0x56, 0x57, 0x58, 0x59, 0x5A, 0x63, 0x64, 0x65, 0x66, 0x67, 0x68, 0x69,
    0x6A, 0x73, 0x74, 0x75, 0x76, 0x77, 0x78, 0x79, 0x7A, 0x83, 0x84, 0x85, 0x86, 0x87, 0x88, 0x89,
    0x8A, 0x92, 0x93, 0x94, 0x95, 0x96, 0x97, 0x98, 0x99, 0x9A, 0xA2, 0xA3, 0xA4, 0xA5, 0xA6, 0xA7,
    0xA8, 0xA9, 0xAA, 0xB2, 0xB3, 0xB4, 0xB5, 0xB6, 0xB7, 0xB8, 0xB9, 0xBA, 0xC2, 0xC3, 0xC4, 0xC5,
    0xC6, 0xC7, 0xC8, 0xC9, 0xCA, 0xD2, 0xD3, 0xD4, 0xD5, 0xD6, 0xD7, 0xD8, 0xD9, 0xDA, 0xE1, 0xE2,
    0xE3, 0xE4, 0xE5, 0xE6, 0xE7, 0xE8, 0xE9, 0xEA, 0xF1, 0xF2, 0xF3, 0xF4, 0xF5, 0xF6, 0xF7, 0xF8,
    0xF9, 0xFA,
];
const CHROMA_AC_LENGTHS: [u8; 16] = [
    0x00, 0x02, 0x01, 0x02, 0x04, 0x04, 0x03, 0x04, 0x07, 0x05, 0x04, 0x04, 0x00, 0x01, 0x02, 0x77,
];
#[rustfmt::skip]
const CHROMA_AC_VALUES: [u8; 162] = [
    0x00, 0x01, 0x02, 0x03, 0x11, 0x04, 0x05, 0x21, 0x31, 0x06, 0x12, 0x41, 0x51, 0x07, 0x61, 0x71,
    0x13, 0x22, 0x32, 0x81, 0x08, 0x14, 0x42, 0x91, 0xA1, 0xB1, 0xC1, 0x09, 0x23, 0x33, 0x52, 0xF0,
    0x15, 0x62, 0x72, 0xD1, 0x0A, 0x16, 0x24, 0x34, 0xE1, 0x25, 0xF1, 0x17, 0x18, 0x19, 0x1A, 0x26,
    0x27, 0x28, 0x29, 0x2A, 0x35, 0x36, 0x37, 0x38, 0x39, 0x3A, 0x43, 0x44, 0x45, 0x46, 0x47, 0x48,
    0x49, 0x4A, 0x53, 0x54, 0x55, 0x56, 0x57, 0x58, 0x59, 0x5A, 0x63, 0x64, 0x65, 0x66, 0x67, 0x68,
    0x69, 0x6A, 0x73, 0x74, 0x75, 0x76, 0x77, 0x78, 0x79, 0x7A, 0x82, 0x83, 0x84, 0x85, 0x86, 0x87,
    0x88, 0x89, 0x8A, 0x92, 0x93, 0x94, 0x95, 0x96, 0x97, 0x98, 0x99, 0x9A, 0xA2, 0xA3, 0xA4, 0xA5,
    0xA6, 0xA7, 0xA8, 0xA9, 0xAA, 0xB2, 0xB3, 0xB4, 0xB5, 0xB6, 0xB7, 0xB8, 0xB9, 0xBA, 0xC2, 0xC3,
    0xC4, 0xC5, 0xC6, 0xC7, 0xC8, 0xC9, 0xCA, 0xD2, 0xD3, 0xD4, 0xD5, 0xD6, 0xD7, 0xD8, 0xD9, 0xDA,
    0xE2, 0xE3, 0xE4, 0xE5, 0xE6, 0xE7, 0xE8, 0xE9, 0xEA, 0xF2, 0xF3, 0xF4, 0xF5, 0xF6, 0xF7, 0xF8,
    0xF9, 0xFA,
];

#[derive(Clone, Copy, Default)]
struct Code {
    bits: u16,
    len: u8,
}

fn canonical_codes(lengths: &[u8; 16], values: &[u8]) -> [Code; 256] {
    let mut codes = [Code::default(); 256];
    let mut code = 0u32;
    let mut index = 0usize;
    for (length_index, &count) in lengths.iter().enumerate() {
        let length = (length_index + 1) as u8;
        code <<= 1;
        for _ in 0..count {
            let symbol = values[index] as usize;
            codes[symbol] = Code {
                bits: (code & 0xFFFF) as u16,
                len: length,
            };
            index += 1;
            code += 1;
        }
    }
    codes
}

struct Huffman {
    luma_dc: [Code; 256],
    luma_ac: [Code; 256],
    chroma_dc: [Code; 256],
    chroma_ac: [Code; 256],
}

fn huffman() -> &'static Huffman {
    static TABLE: OnceLock<Huffman> = OnceLock::new();
    TABLE.get_or_init(|| Huffman {
        luma_dc: canonical_codes(&LUMA_DC_LENGTHS, &LUMA_DC_VALUES),
        luma_ac: canonical_codes(&LUMA_AC_LENGTHS, &LUMA_AC_VALUES),
        chroma_dc: canonical_codes(&CHROMA_DC_LENGTHS, &CHROMA_DC_VALUES),
        chroma_ac: canonical_codes(&CHROMA_AC_LENGTHS, &CHROMA_AC_VALUES),
    })
}

struct DctConstants {
    c0: i64,
    even_a: i64,
    even_b: i64,
    odd: [[i64; 4]; 4],
}

fn dct_constants() -> &'static DctConstants {
    static CONSTANTS: OnceLock<DctConstants> = OnceLock::new();
    CONSTANTS.get_or_init(|| {
        let scale = 4096.0;
        let c1 = (std::f64::consts::PI / 16.0).cos();
        let c3 = (3.0 * std::f64::consts::PI / 16.0).cos();
        let c5 = (5.0 * std::f64::consts::PI / 16.0).cos();
        let c7 = (7.0 * std::f64::consts::PI / 16.0).cos();
        let fixed = |value: f64| (value * scale).round() as i64;
        let a = (c1 + c5) / 2.0;
        let b = (c1 - c5) / 2.0;
        let c = (c3 + c7) / 2.0;
        let d = (c3 - c7) / 2.0;
        let e = (c3 - c1) / 2.0;
        let f = (c3 + c1) / 2.0;
        let g = (c5 + c7) / 2.0;
        let h = (c5 - c7) / 2.0;
        DctConstants {
            c0: fixed(1.0 / std::f64::consts::SQRT_2),
            even_a: fixed((std::f64::consts::PI / 8.0).cos()),
            even_b: fixed((3.0 * std::f64::consts::PI / 8.0).cos()),
            odd: [
                [fixed(a), fixed(b), fixed(c), fixed(d)],
                [fixed(e), fixed(f), fixed(-g), fixed(h)],
                [fixed(g), fixed(h), fixed(e), fixed(-f)],
                [fixed(c), fixed(-d), fixed(-a), fixed(b)],
            ],
        }
    })
}

#[inline]
fn transform_1d(input: [i64; 8], constants: &DctConstants) -> [i64; 8] {
    let (s0, s1, s2, s3, s4, s5, s6, s7) = (
        input[0], input[1], input[2], input[3], input[4], input[5], input[6], input[7],
    );
    let t0 = s0 + s7;
    let t1 = s1 + s6;
    let t2 = s2 + s5;
    let t3 = s3 + s4;
    let u0 = t0 + t3;
    let u2 = t1 + t2;
    let even_ta = t0 - t3;
    let even_tb = t1 - t2;
    let y0 = (u0 + u2) * constants.c0;
    let y4 = (u0 - u2) * constants.c0;
    let y2 = even_ta * constants.even_a + even_tb * constants.even_b;
    let y6 = even_ta * constants.even_b - even_tb * constants.even_a;

    let d0 = s0 - s7;
    let d1 = s1 - s6;
    let d2 = s2 - s5;
    let d3 = s3 - s4;
    let p = d0 + d2;
    let q = d0 - d2;
    let r = d1 + d3;
    let s = d1 - d3;
    let odd = &constants.odd;
    let y1 = odd[0][0] * p + odd[0][1] * q + odd[0][2] * r + odd[0][3] * s;
    let y3 = odd[1][0] * p + odd[1][1] * q + odd[1][2] * r + odd[1][3] * s;
    let y5 = odd[2][0] * p + odd[2][1] * q + odd[2][2] * r + odd[2][3] * s;
    let y7 = odd[3][0] * p + odd[3][1] * q + odd[3][2] * r + odd[3][3] * s;
    [y0, y1, y2, y3, y4, y5, y6, y7]
}

#[derive(Clone)]
struct QuantTable {
    values: [u8; 64],
    recip: [i64; 64],
}

fn scaled_quant(base: &[u8; 64], quality: u8) -> QuantTable {
    let quality = quality.clamp(1, 100) as u32;
    let scale = if quality < 50 {
        5000 / quality
    } else {
        200 - quality * 2
    };
    let mut values = [0u8; 64];
    let mut recip = [0i64; 64];
    for (value, (&base, out_recip)) in values.iter_mut().zip(base.iter().zip(recip.iter_mut())) {
        *value = (((u32::from(base) * scale + 50) / 100).clamp(1, 255)) as u8;
        let divisor = 524_288i64 * i64::from(*value);
        *out_recip = ((1i64 << 48) + divisor / 2) / divisor;
    }
    QuantTable { values, recip }
}

struct BitWriter {
    out: Vec<u8>,
    acc: u64,
    bits: u32,
}

impl BitWriter {
    fn new(capacity: usize) -> Self {
        Self {
            out: Vec::with_capacity(capacity),
            acc: 0,
            bits: 0,
        }
    }

    #[inline]
    fn write(&mut self, bits: u32, len: u8) {
        if len == 0 {
            return;
        }
        self.acc = (self.acc << len) | u64::from(bits & ((1u32 << len) - 1));
        self.bits += u32::from(len);
        while self.bits >= 8 {
            self.bits -= 8;
            let byte = ((self.acc >> self.bits) & 0xFF) as u8;
            self.out.push(byte);
            if byte == 0xFF {
                self.out.push(0);
            }
        }
        if self.bits == 0 {
            self.acc = 0;
        } else {
            self.acc &= (1u64 << self.bits) - 1;
        }
    }

    fn write_code(&mut self, code: Code) {
        self.write(u32::from(code.bits), code.len);
    }

    fn finish(mut self) -> Vec<u8> {
        if self.bits > 0 {
            let pad = 8 - self.bits;
            let byte = ((self.acc << pad) | ((1u64 << pad) - 1)) as u8;
            self.out.push(byte);
            if byte == 0xFF {
                self.out.push(0);
            }
        }
        self.out
    }
}

#[inline]
fn magnitude(value: i32) -> (u8, u16) {
    if value == 0 {
        return (0, 0);
    }
    let magnitude = value.unsigned_abs();
    let size = (32 - magnitude.leading_zeros()) as u8;
    let bits = if value < 0 {
        ((value - 1) as u32) & ((1u32 << size) - 1)
    } else {
        value as u32 & ((1u32 << size) - 1)
    };
    (size, bits as u16)
}

fn write_segment(out: &mut Vec<u8>, marker: u8, payload: &[u8]) {
    out.push(0xFF);
    out.push(marker);
    out.extend_from_slice(&((payload.len() + 2) as u16).to_be_bytes());
    out.extend_from_slice(payload);
}

fn write_dqt(out: &mut Vec<u8>, luma: &QuantTable, chroma: &QuantTable) {
    let mut payload = Vec::with_capacity(132);
    payload.push(0);
    for &index in &ZIGZAG {
        payload.push(luma.values[index]);
    }
    payload.push(1);
    for &index in &ZIGZAG {
        payload.push(chroma.values[index]);
    }
    write_segment(out, 0xDB, &payload);
}

fn write_dht(out: &mut Vec<u8>, class: u8, destination: u8, lengths: &[u8; 16], values: &[u8]) {
    let mut payload = Vec::with_capacity(1 + 16 + values.len());
    payload.push((class << 4) | destination);
    payload.extend_from_slice(lengths);
    payload.extend_from_slice(values);
    write_segment(out, 0xC4, &payload);
}

#[inline]
fn rgb_to_ycbcr(red: i32, green: i32, blue: i32) -> (i32, i32, i32) {
    // BT.601 full-range, fixed point (16 fractional bits), matching the JPEG
    // colour definition.
    let y = (19_595 * red + 38_469 * green + 7_471 * blue + 32_767) >> 16;
    let cb = (-11_059 * red - 21_709 * green + 32_768 * blue + 8_421_887) >> 16;
    let cr = (32_768 * red - 27_439 * green - 5_329 * blue + 8_421_887) >> 16;
    (y, cb, cr)
}

#[inline]
fn sample_rgb(rgb: &[u8], width: u32, height: u32, x: u32, y: u32) -> (i32, i32, i32) {
    let x = x.min(width - 1);
    let y = y.min(height - 1);
    let index = ((y * width + x) as usize) * 3;
    (
        i32::from(rgb[index]),
        i32::from(rgb[index + 1]),
        i32::from(rgb[index + 2]),
    )
}

fn dct_quantize(
    samples: &[i32; 64],
    recip: &[i64; 64],
    out: &mut [i32; 64],
    constants: &DctConstants,
) {
    let mut temp = [0i64; 64];
    for y in 0..8 {
        let row = &samples[y * 8..y * 8 + 8];
        let transformed = transform_1d(
            [
                i64::from(row[0]),
                i64::from(row[1]),
                i64::from(row[2]),
                i64::from(row[3]),
                i64::from(row[4]),
                i64::from(row[5]),
                i64::from(row[6]),
                i64::from(row[7]),
            ],
            constants,
        );
        for u in 0..8 {
            temp[y * 8 + u] = (transformed[u] + 64) >> 7;
        }
    }
    for u in 0..8 {
        let column = [
            temp[u],
            temp[8 + u],
            temp[16 + u],
            temp[24 + u],
            temp[32 + u],
            temp[40 + u],
            temp[48 + u],
            temp[56 + u],
        ];
        let transformed = transform_1d(column, constants);
        for v in 0..8 {
            out[v * 8 + u] = ((transformed[v] * recip[v * 8 + u] + (1i64 << 47)) >> 48) as i32;
        }
    }
}

fn encode_block(
    writer: &mut BitWriter,
    block: &[i32; 64],
    previous_dc: &mut i32,
    dc_codes: &[Code; 256],
    ac_codes: &[Code; 256],
) {
    let dc = block[0].clamp(-2048, 2047);
    let diff = (dc - *previous_dc).clamp(-2047, 2047);
    *previous_dc = dc;
    let (size, bits) = magnitude(diff);
    writer.write_code(dc_codes[size as usize]);
    writer.write(u32::from(bits), size);

    let mut run = 0usize;
    for &index in &ZIGZAG[1..] {
        let coefficient = block[index].clamp(-1023, 1023);
        if coefficient == 0 {
            run += 1;
            continue;
        }
        while run > 15 {
            writer.write_code(ac_codes[0xF0]);
            run -= 16;
        }
        let (size, bits) = magnitude(coefficient);
        let symbol = ((run << 4) | size as usize) & 0xFF;
        writer.write_code(ac_codes[symbol]);
        writer.write(u32::from(bits), size);
        run = 0;
    }
    if run > 0 {
        writer.write_code(ac_codes[0x00]);
    }
}

/// Encodes a tightly packed RGB8 image as baseline 4:2:0 JPEG.
///
/// Returns `None` for a zero dimension. The caller validates the pixel length
/// and maps a refused canvas to its own raster error.
pub(crate) fn encode(width: u32, height: u32, rgb: &[u8], quality: u8) -> Option<Vec<u8>> {
    if width == 0 || height == 0 || u16::try_from(width).is_err() || u16::try_from(height).is_err()
    {
        return None;
    }
    encode_with(width, height, quality, |x, y| {
        sample_rgb(rgb, width, height, x, y)
    })
}

pub(crate) fn encode_rgba(width: u32, height: u32, rgba: &[u8], quality: u8) -> Option<Vec<u8>> {
    if width == 0 || height == 0 || u16::try_from(width).is_err() || u16::try_from(height).is_err()
    {
        return None;
    }
    encode_with(width, height, quality, |x, y| {
        sample_rgba(rgba, width, height, x, y)
    })
}

fn sample_rgba(rgba: &[u8], width: u32, height: u32, x: u32, y: u32) -> (i32, i32, i32) {
    let x = x.min(width - 1);
    let y = y.min(height - 1);
    let index = ((y * width + x) as usize) * 4;
    (
        i32::from(rgba[index]),
        i32::from(rgba[index + 1]),
        i32::from(rgba[index + 2]),
    )
}

fn encode_with<F: Fn(u32, u32) -> (i32, i32, i32)>(
    width: u32,
    height: u32,
    quality: u8,
    sample: F,
) -> Option<Vec<u8>> {
    let luma = scaled_quant(&LUMA_QTABLE, quality);
    let chroma = scaled_quant(&CHROMA_QTABLE, quality);
    let codes = huffman();
    let constants = dct_constants();
    let mut out = Vec::with_capacity(1024 + (width as usize * height as usize) / 8);
    out.extend_from_slice(&[0xFF, 0xD8]);
    write_segment(
        &mut out,
        0xE0,
        &[
            0x4A, 0x46, 0x49, 0x46, 0x00, 0x01, 0x01, 0x00, 0x00, 0x01, 0x00, 0x01, 0x00, 0x00,
        ],
    );
    write_dqt(&mut out, &luma, &chroma);
    let mut frame = Vec::with_capacity(17);
    frame.push(8);
    frame.extend_from_slice(&(height as u16).to_be_bytes());
    frame.extend_from_slice(&(width as u16).to_be_bytes());
    frame.push(3);
    frame.extend_from_slice(&[1, 0x22, 0]);
    frame.extend_from_slice(&[2, 0x11, 1]);
    frame.extend_from_slice(&[3, 0x11, 1]);
    write_segment(&mut out, 0xC0, &frame);
    write_dht(&mut out, 0, 0, &LUMA_DC_LENGTHS, &LUMA_DC_VALUES);
    write_dht(&mut out, 1, 0, &LUMA_AC_LENGTHS, &LUMA_AC_VALUES);
    write_dht(&mut out, 0, 1, &CHROMA_DC_LENGTHS, &CHROMA_DC_VALUES);
    write_dht(&mut out, 1, 1, &CHROMA_AC_LENGTHS, &CHROMA_AC_VALUES);
    write_segment(&mut out, 0xDA, &[3, 1, 0x00, 2, 0x11, 3, 0x11, 0, 63, 0]);

    let mut writer = BitWriter::new((width as usize * height as usize) / 4);
    let mut luma_dc = 0i32;
    let mut cb_dc = 0i32;
    let mut cr_dc = 0i32;
    let mcu_cols = width.div_ceil(16);
    let mcu_rows = height.div_ceil(16);
    let mut y_blocks = [[0i32; 64]; 4];
    let mut cb_block = [0i32; 64];
    let mut cr_block = [0i32; 64];
    let mut cb_sum = [0u32; 64];
    let mut cr_sum = [0u32; 64];
    let mut quantized = [0i32; 64];

    for mcu_y in 0..mcu_rows {
        for mcu_x in 0..mcu_cols {
            cb_sum.fill(0);
            cr_sum.fill(0);
            let base_x = mcu_x * 16;
            let base_y = mcu_y * 16;
            for py in 0..16u32 {
                for px in 0..16u32 {
                    let (red, green, blue) = sample(base_x + px, base_y + py);
                    let (y, cb, cr) = rgb_to_ycbcr(red, green, blue);
                    let block_index = ((py / 8) * 2 + (px / 8)) as usize;
                    let sample_index = ((py % 8) * 8 + (px % 8)) as usize;
                    y_blocks[block_index][sample_index] = y - 128;
                    let chroma_index = ((py / 2) * 8 + (px / 2)) as usize;
                    cb_sum[chroma_index] += cb as u32;
                    cr_sum[chroma_index] += cr as u32;
                }
            }
            for (index, (cb, cr)) in cb_sum.iter().zip(cr_sum.iter()).enumerate() {
                cb_block[index] = ((cb + 2) / 4) as i32 - 128;
                cr_block[index] = ((cr + 2) / 4) as i32 - 128;
            }
            for block in &y_blocks {
                dct_quantize(block, &luma.recip, &mut quantized, constants);
                encode_block(
                    &mut writer,
                    &quantized,
                    &mut luma_dc,
                    &codes.luma_dc,
                    &codes.luma_ac,
                );
            }
            dct_quantize(&cb_block, &chroma.recip, &mut quantized, constants);
            encode_block(
                &mut writer,
                &quantized,
                &mut cb_dc,
                &codes.chroma_dc,
                &codes.chroma_ac,
            );
            dct_quantize(&cr_block, &chroma.recip, &mut quantized, constants);
            encode_block(
                &mut writer,
                &quantized,
                &mut cr_dc,
                &codes.chroma_dc,
                &codes.chroma_ac,
            );
        }
    }
    out.extend_from_slice(&writer.finish());
    out.extend_from_slice(&[0xFF, 0xD9]);
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::encode;

    fn gradient(width: u32, height: u32) -> Vec<u8> {
        let mut rgb = Vec::with_capacity((width * height * 3) as usize);
        for y in 0..height {
            for x in 0..width {
                rgb.push((x * 255 / width.max(1)) as u8);
                rgb.push((y * 255 / height.max(1)) as u8);
                rgb.push(((x + y) * 127 / (width + height).max(1)) as u8);
            }
        }
        rgb
    }

    #[test]
    fn encodes_a_decodable_baseline_420_jpeg() {
        let (width, height) = (64, 48);
        let rgb = gradient(width, height);
        let jpeg = encode(width, height, &rgb, 60).expect("encodes");
        assert_eq!(&jpeg[..2], &[0xFF, 0xD8]);
        assert_eq!(&jpeg[jpeg.len() - 2..], &[0xFF, 0xD9]);
        let decoded = image::load_from_memory(&jpeg).expect("decodes").to_rgb8();
        assert_eq!(decoded.dimensions(), (width, height));
        let decoded = decoded.into_raw();
        let mut total = 0u64;
        for (left, right) in rgb
            .as_chunks::<3>()
            .0
            .iter()
            .zip(decoded.as_chunks::<3>().0.iter())
        {
            for channel in 0..3 {
                total += u64::from(left[channel].abs_diff(right[channel]));
            }
        }
        let mae = total as f64 / (width as u64 * height as u64 * 3) as f64;
        assert!(mae < 16.0, "mean absolute error {mae}");
        // SOF0 component sampling factors: 2x2 luma, 1x1 chroma.
        let sof = jpeg
            .windows(2)
            .position(|window| window == [0xFF, 0xC0])
            .expect("SOF0 marker");
        assert_eq!(
            &jpeg[sof + 9..sof + 19],
            &[3, 1, 0x22, 0, 2, 0x11, 1, 3, 0x11, 1]
        );
    }

    #[test]
    fn solid_rgb_colors_round_trip_in_the_right_channel() {
        for (name, color, channel) in [
            ("red", [230u8, 30, 30], 0usize),
            ("green", [30, 220, 30], 1usize),
            ("blue", [30, 30, 230], 2usize),
        ] {
            let mut rgb = Vec::with_capacity(16 * 16 * 3);
            for _ in 0..16 * 16 {
                rgb.extend_from_slice(&color);
            }
            let jpeg = encode(16, 16, &rgb, 90).expect("encodes");
            let decoded = image::load_from_memory(&jpeg).expect("decodes").to_rgb8();
            let pixel = decoded.into_raw();
            let pixel = &pixel[..3];
            assert!(
                pixel[channel] > 170
                    && pixel[(channel + 1) % 3] < 90
                    && pixel[(channel + 2) % 3] < 90,
                "{name} decoded as {pixel:?}"
            );
        }
    }

    #[test]
    fn encodes_odd_and_tiny_pictures_with_edge_padding() {
        for (width, height) in [(1, 1), (7, 5), (17, 13), (33, 18)] {
            let rgb = gradient(width, height);
            let jpeg = encode(width, height, &rgb, 45).expect("encodes");
            let decoded = image::load_from_memory(&jpeg).expect("decodes").to_rgb8();
            assert_eq!(decoded.dimensions(), (width, height));
        }
        assert!(encode(0, 10, &[], 50).is_none());
    }
}
