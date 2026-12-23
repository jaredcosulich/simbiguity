//! Subject rectangle clamping, image cropping, and bilinear resizing helpers
//! for [`crate::photo_match`].

use alloc::vec::Vec;
use simbiguity_math::float::floor;

use crate::image::RgbImage;

/// Pixel-space rectangle selecting the subject region inside an image.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    /// Left edge in pixels (`0`-based).
    pub x: u32,
    /// Top edge in pixels (`0`-based).
    pub y: u32,
    /// Region width in pixels.
    pub width: u32,
    /// Region height in pixels.
    pub height: u32,
}

impl Rect {
    /// Returns a rectangle covering the entire `width × height` image.
    pub const fn full(width: u32, height: u32) -> Self {
        Self {
            x: 0,
            y: 0,
            width,
            height,
        }
    }

    /// Converts normalized `[x, y, w, h]` coordinates in `0.0..=1.0` into a
    /// clamped pixel [`Rect`] for an image of size `width × height`.
    pub fn from_normalized(width: u32, height: u32, norm: [f64; 4]) -> Self {
        let x0 = ((norm[0].clamp(0.0, 1.0)) * f64::from(width)) as u32;
        let y0 = ((norm[1].clamp(0.0, 1.0)) * f64::from(height)) as u32;
        let rw = ((norm[2].clamp(0.0, 1.0)) * f64::from(width)) as u32;
        let rh = ((norm[3].clamp(0.0, 1.0)) * f64::from(height)) as u32;
        let x = x0.min(width.saturating_sub(1));
        let y = y0.min(height.saturating_sub(1));
        let w = rw.max(1).min(width.saturating_sub(x));
        let h = rh.max(1).min(height.saturating_sub(y));
        Self {
            x,
            y,
            width: w,
            height: h,
        }
    }

    pub(crate) fn clamp_bounds(self, img_w: u32, img_h: u32) -> (usize, usize, usize, usize) {
        let x0 = (self.x.min(img_w)) as usize;
        let y0 = (self.y.min(img_h)) as usize;
        let x1 = (self.x.saturating_add(self.width).min(img_w)) as usize;
        let y1 = (self.y.saturating_add(self.height).min(img_h)) as usize;
        (x0, y0, x1, y1)
    }
}

/// Crops `image` to the clamped pixel rectangle `region`.
pub fn crop_rgb(image: &RgbImage, region: Rect) -> RgbImage {
    let (x0, y0, x1, y1) = region.clamp_bounds(image.width, image.height);
    let cw = x1.saturating_sub(x0);
    let ch = y1.saturating_sub(y0);
    if cw == 0 || ch == 0 {
        return RgbImage::solid(1, 1, [0.0; 3]);
    }
    let w = image.width as usize;
    let mut pixels = Vec::with_capacity(cw * ch);
    for y in y0..y1 {
        let row = y * w;
        for x in x0..x1 {
            pixels.push(image.pixels.get(row + x).copied().unwrap_or([0.0; 3]));
        }
    }
    RgbImage {
        width: cw as u32,
        height: ch as u32,
        pixels,
    }
}

/// Resizes `image` to `target_width × target_height` using bilinear sampling.
pub fn resize_rgb(image: &RgbImage, target_width: u32, target_height: u32) -> RgbImage {
    let tw = target_width.max(1);
    let th = target_height.max(1);
    if image.width == 0 || image.height == 0 || image.pixels.is_empty() {
        return RgbImage::solid(tw, th, [0.0; 3]);
    }
    if image.width == tw && image.height == th {
        return image.clone();
    }
    let sw = image.width as usize;
    let sh = image.height as usize;
    let mut pixels = Vec::with_capacity((tw as usize) * (th as usize));
    let scale_x = (image.width as f64) / (tw as f64);
    let scale_y = (image.height as f64) / (th as f64);

    for dy in 0..th as usize {
        let sy = ((dy as f64 + 0.5) * scale_y - 0.5).clamp(0.0, (sh - 1) as f64);
        let y0 = floor(sy) as usize;
        let y1 = (y0 + 1).min(sh - 1);
        let ty = sy - (y0 as f64);
        for dx in 0..tw as usize {
            let sx = ((dx as f64 + 0.5) * scale_x - 0.5).clamp(0.0, (sw - 1) as f64);
            let x0 = floor(sx) as usize;
            let x1 = (x0 + 1).min(sw - 1);
            let tx = sx - (x0 as f64);

            let c00 = image.pixels.get(y0 * sw + x0).copied().unwrap_or([0.0; 3]);
            let c10 = image.pixels.get(y0 * sw + x1).copied().unwrap_or([0.0; 3]);
            let c01 = image.pixels.get(y1 * sw + x0).copied().unwrap_or([0.0; 3]);
            let c11 = image.pixels.get(y1 * sw + x1).copied().unwrap_or([0.0; 3]);

            let mut out = [0.0_f64; 3];
            for ch in 0..3 {
                let top = c00[ch] + (c10[ch] - c00[ch]) * tx;
                let bot = c01[ch] + (c11[ch] - c01[ch]) * tx;
                out[ch] = top + (bot - top) * ty;
            }
            pixels.push(out);
        }
    }

    RgbImage {
        width: tw,
        height: th,
        pixels,
    }
}
