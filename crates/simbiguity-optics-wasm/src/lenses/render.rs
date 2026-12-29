//! 2D optical-card procedural renderer, separable RGBA box blur, and
//! magnifying-glass / spectacles "what the eye sees" views.

use alloc::vec;
use alloc::vec::Vec;
use simbiguity_math::float;

/// Pixel width of the magnifier and spectacles eye-view RGBA frame.
pub(super) const VIEW_W: usize = 256;
/// Pixel height of the magnifier and spectacles eye-view RGBA frame.
pub(super) const VIEW_H: usize = 192;

const GLYPH_KEYS: &[u8] = b"ABCDEFGHIKLMNOPRSTUVWZ1235+=/";
const GLYPH_ROWS: &[[u8; 7]] = &[
    [0x0E, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11], // A
    [0x1E, 0x11, 0x11, 0x1E, 0x11, 0x11, 0x1E], // B
    [0x0E, 0x11, 0x10, 0x10, 0x10, 0x11, 0x0E], // C
    [0x1E, 0x11, 0x11, 0x11, 0x11, 0x11, 0x1E], // D
    [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x1F], // E
    [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x10], // F
    [0x0E, 0x11, 0x10, 0x17, 0x11, 0x11, 0x0F], // G
    [0x11, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11], // H
    [0x0E, 0x04, 0x04, 0x04, 0x04, 0x04, 0x0E], // I
    [0x11, 0x12, 0x14, 0x18, 0x14, 0x12, 0x11], // K
    [0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x1F], // L
    [0x11, 0x1B, 0x15, 0x15, 0x11, 0x11, 0x11], // M
    [0x11, 0x19, 0x15, 0x13, 0x11, 0x11, 0x11], // N
    [0x0E, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E], // O
    [0x1E, 0x11, 0x11, 0x1E, 0x10, 0x10, 0x10], // P
    [0x1E, 0x11, 0x11, 0x1E, 0x14, 0x12, 0x11], // R
    [0x0F, 0x10, 0x10, 0x0E, 0x01, 0x01, 0x1E], // S
    [0x1F, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04], // T
    [0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E], // U
    [0x11, 0x11, 0x11, 0x11, 0x11, 0x0A, 0x04], // V
    [0x11, 0x11, 0x11, 0x15, 0x15, 0x1B, 0x11], // W
    [0x1F, 0x01, 0x02, 0x04, 0x08, 0x10, 0x1F], // Z
    [0x04, 0x0C, 0x04, 0x04, 0x04, 0x04, 0x0E], // 1
    [0x0E, 0x11, 0x01, 0x06, 0x08, 0x10, 0x1F], // 2
    [0x1E, 0x01, 0x01, 0x0E, 0x01, 0x01, 0x1E], // 3
    [0x1F, 0x10, 0x1E, 0x01, 0x01, 0x11, 0x0E], // 5
    [0x00, 0x04, 0x04, 0x1F, 0x04, 0x04, 0x00], // +
    [0x00, 0x00, 0x1F, 0x00, 0x1F, 0x00, 0x00], // =
    [0x01, 0x01, 0x02, 0x04, 0x08, 0x10, 0x10], // /
];

const PLATE_LINES: &[(&[u8], f32, f32)] = &[
    (b"OPTICAL PLATE", -0.54, 0.13),
    (b"1/U + 1/V = 1/F", -0.12, 0.13),
    (b"FINE PRINT", 0.14, 0.12),
    (b"MM SCALE", 0.72, 0.09),
];
const DIST_LINES: &[(&[u8], f32, f32)] = &[
    (b"E", -0.58, 0.28),
    (b"F P", -0.22, 0.20),
    (b"T O Z", 0.02, 0.15),
    (b"L P E D", 0.32, 0.12),
    (b"FAR SIGN", 0.66, 0.10),
];
const READ_LINES: &[(&[u8], f32, f32)] = &[
    (b"BOOK PAGE 25 CM", -0.66, 0.12),
    (b"THE THIN LENS", -0.30, 0.14),
    (b"1/U + 1/V = 1/F", -0.02, 0.14),
    (b"SHARP AT NEAR", 0.26, 0.12),
    (b"POINT WITH +3 D", 0.54, 0.12),
];

#[inline(never)]
pub(super) fn sample_lines(lines: &[(&[u8], f32, f32)], x: f32, y: f32) -> bool {
    for &(text, cy, ch) in lines {
        let cw = ch * (6.0 / 7.0);
        let tw = text.len() as f32 * cw;
        let lx = x + 0.5 * tw;
        let ly = y - (cy - 0.5 * ch);
        if lx < 0.0 || lx >= tw || ly < 0.0 || ly >= ch {
            continue;
        }
        let idx = (lx / cw) as usize;
        if let Some(&byte) = text.get(idx) {
            let col = (((lx - idx as f32 * cw) / cw) * 6.0) as usize;
            let row = ((ly / ch) * 7.0) as usize;
            if col < 5 && row < 7 {
                for (gi, &k) in GLYPH_KEYS.iter().enumerate() {
                    if k == byte {
                        let bits = GLYPH_ROWS
                            .get(gi)
                            .and_then(|g| g.get(row))
                            .copied()
                            .unwrap_or(0);
                        return (bits >> (4 - col)) & 1 != 0;
                    }
                }
            }
        }
    }
    false
}

pub(super) fn grid_dist(v: f32) -> f32 {
    let k = if v >= 0.0 {
        (v + 0.5) as i32
    } else {
        (v - 0.5) as i32
    };
    (v - k as f32).abs()
}

fn border_hit(ax: f32, ay: f32, edge: f32, half_w: f32) -> bool {
    ((ax - edge).abs() < half_w && ay <= edge) || ((ay - edge).abs() < half_w && ax <= edge)
}

/// Samples a procedural optical card (`kind`: `0` engraved plate, `1` reading
/// page, `2` distant Snellen chart).
#[inline(never)]
fn sample_card(kind: u8, x: f32, y: f32) -> [u8; 3] {
    let ax = x.abs();
    let ay = y.abs();
    match kind {
        0 => {
            if border_hit(ax, ay, 0.88, 0.012) || border_hit(ax, ay, 0.83, 0.005) {
                return [138, 54, 46];
            }
            if ((y - 0.34).abs() < 0.006 || (y + 0.34).abs() < 0.006) && ax < 0.72 {
                return [148, 71, 56];
            }
            if y > 0.44 && y < 0.64 && ax < 0.70 && grid_dist(x * 10.0) < 0.07 {
                let top = if grid_dist(x * 2.0) < 0.08 {
                    0.46
                } else {
                    0.54
                };
                if y >= top {
                    return [46, 41, 38];
                }
            }
            if sample_lines(PLATE_LINES, x, y) {
                [30, 25, 23]
            } else {
                [245, 240, 227]
            }
        }
        1 => {
            if (y + 0.52).abs() < 0.008 && ax < 0.78 {
                return [148, 61, 51];
            }
            if sample_lines(READ_LINES, x, y) {
                [20, 23, 28]
            } else {
                [247, 241, 228]
            }
        }
        _ => {
            if border_hit(ax, ay, 0.86, 0.015) {
                return [56, 87, 122];
            }
            if (y - 0.16).abs() < 0.012 && ax < 0.65 {
                return [41, 143, 87];
            }
            if (y - 0.48).abs() < 0.012 && ax < 0.65 {
                return [194, 56, 51];
            }
            if sample_lines(DIST_LINES, x, y) {
                [20, 23, 28]
            } else {
                [245, 247, 250]
            }
        }
    }
}

#[inline(never)]
fn box_blur_rgba(buf: &mut [u8], w: usize, h: usize, radius: usize) {
    let r = radius.min(14);
    if r == 0 {
        return;
    }
    let mut tmp = vec![255u8; buf.len()];
    let k = (2 * r + 1) as u32;
    let ri = r as isize;
    for horiz in [true, false] {
        let (src, dst): (&[u8], &mut [u8]) = if horiz {
            (&*buf, &mut tmp)
        } else {
            (&tmp, buf)
        };
        for (idx, dst_px) in dst.chunks_exact_mut(4).enumerate() {
            let (x, y) = (idx % w, idx / w);
            let mut acc = [0u32; 3];
            for d in -ri..=ri {
                let (sx, sy) = if horiz {
                    ((x as isize + d).clamp(0, w as isize - 1) as usize, y)
                } else {
                    (x, (y as isize + d).clamp(0, h as isize - 1) as usize)
                };
                if let Some(s) = src.get((sy * w + sx) * 4..).and_then(|s| s.get(..3)) {
                    acc[0] += s[0] as u32;
                    acc[1] += s[1] as u32;
                    acc[2] += s[2] as u32;
                }
            }
            write_px(
                dst_px,
                [(acc[0] / k) as u8, (acc[1] / k) as u8, (acc[2] / k) as u8],
            );
        }
    }
}

pub(super) fn scale_rgb(c: [u8; 3], num: u32) -> [u8; 3] {
    [
        ((c[0] as u32 * num) >> 8) as u8,
        ((c[1] as u32 * num) >> 8) as u8,
        ((c[2] as u32 * num) >> 8) as u8,
    ]
}

pub(super) fn write_px(px: &mut [u8], c: [u8; 3]) {
    if let [r, g, b, _] = px {
        *r = c[0];
        *g = c[1];
        *b = c[2];
    }
}

#[inline(never)]
fn fill_card(out: &mut Vec<u8>, kind: u8, inv_x: f32, inv_y: f32) {
    let (w, h) = (VIEW_W, VIEW_H);
    let (cx, cy) = (w as f32 * 0.5, h as f32 * 0.5);
    out.clear();
    out.resize(w * h * 4, 255);
    for (idx, px) in out.chunks_exact_mut(4).enumerate() {
        write_px(
            px,
            sample_card(
                kind,
                ((idx % w) as f32 - cx) * inv_x,
                ((idx / w) as f32 - cy) * inv_y,
            ),
        );
    }
}

/// Renders the magnifying glass eye-view (`VIEW_W × VIEW_H` RGBA).
#[inline(never)]
pub(super) fn render_magnifier_view(signed_mag: f64, blur_px: f64, out: &mut Vec<u8>) {
    let (w, h) = (VIEW_W, VIEW_H);
    let (cx, cy, half_h) = (w as f32 * 0.5, h as f32 * 0.5, h as f32 * 0.5);
    let (r_glass, bezel_w, plate_scale) = (h as f32 * 0.44, 5.0_f32, 0.155_f32);
    let eff_mag = if signed_mag.is_finite() {
        let sign = if signed_mag < 0.0 { -1.0_f32 } else { 1.0_f32 };
        sign * float::clamp_f64(float::abs(signed_mag), 0.25, 7.5) as f32
    } else {
        5.0_f32
    };

    let inv_zoom = 1.0 / (eff_mag * plate_scale * half_h);
    fill_card(out, 0, inv_zoom, inv_zoom);

    let blur_r = float::clamp_f64(blur_px, 0.0, 12.0) as usize;
    if blur_r > 0 {
        box_blur_rgba(out, w, h, blur_r);
    }

    let inv_bg = 1.0 / (plate_scale * half_h);
    for (idx, px) in out.chunks_exact_mut(4).enumerate() {
        let dx = (idx % w) as f32 - cx;
        let dy = (idx / w) as f32 - cy;
        let dist = (dx * dx + dy * dy).sqrt();
        if dist < r_glass {
            if dx < 0.0 && dy < 0.0 && dist > r_glass * 0.68 && dist < r_glass * 0.84 {
                if let [r, g, b, _] = px {
                    *r = r.saturating_add(16);
                    *g = g.saturating_add(16);
                    *b = b.saturating_add(18);
                }
            }
        } else if dist < r_glass + bezel_w {
            let t = (dist - r_glass) / bezel_w;
            let hi = 4.0 * t * (1.0 - t);
            write_px(
                px,
                [
                    (115.0 + 92.0 * hi) as u8,
                    (92.0 + 71.0 * hi) as u8,
                    (46.0 + 41.0 * hi) as u8,
                ],
            );
        } else {
            let sh = if dist < r_glass + bezel_w + 7.0 {
                215
            } else {
                235
            };
            write_px(px, scale_rgb(sample_card(0, dx * inv_bg, dy * inv_bg), sh));
        }
    }
}

/// Renders the spectacles eye-view (`VIEW_W × VIEW_H` RGBA).
#[inline(never)]
pub(super) fn render_spectacles_view(distance: bool, worn: bool, blur_px: f64, out: &mut Vec<u8>) {
    let (w, h) = (VIEW_W, VIEW_H);
    let (cx, cy) = (w as f32 * 0.5, h as f32 * 0.5);
    fill_card(
        out,
        if distance { 2 } else { 1 },
        1.0 / (w as f32 * 0.46),
        1.0 / (h as f32 * 0.46),
    );

    if !worn {
        let blur_r = float::clamp_f64(blur_px, 0.0, 14.0) as usize;
        if blur_r > 0 {
            box_blur_rgba(out, w, h, blur_r);
        }
    } else {
        for (idx, px) in out.chunks_exact_mut(4).enumerate() {
            let rx = ((idx % w) as f32 - cx).abs() / (w as f32 * 0.45);
            let ry = ((idx / w) as f32 - cy).abs() / (h as f32 * 0.43);
            let (qx, qy) = ((rx - 0.78).max(0.0), (ry - 0.78).max(0.0));
            let d = if qx > 0.0 || qy > 0.0 {
                0.78 + (qx * qx + qy * qy).sqrt()
            } else {
                rx.max(ry)
            };
            if (0.94..=1.01).contains(&d) {
                write_px(px, [52, 56, 69]);
            } else if d > 1.01 {
                if let [r, g, b, _] = px {
                    let c = scale_rgb([*r, *g, *b], 214);
                    *r = c[0];
                    *g = c[1];
                    *b = c[2];
                }
            }
        }
    }
}
