//! A tiny RGBA pixel canvas: just enough to draw the wave pictures in Rust,
//! so the page only copies finished pixels to the screen.
//!
//! Pixels are 4 bytes (red, green, blue, alpha), row by row from the top,
//! exactly the layout of a browser `ImageData`.

use std::vec;
use std::vec::Vec;

/// An RGB colour; alpha is always opaque.
pub type Rgb = [u8; 3];

/// A width × height RGBA image.
#[derive(Debug, Clone, Default)]
pub struct Canvas {
    /// Width in pixels.
    pub width: usize,
    /// Height in pixels.
    pub height: usize,
    /// `width·height·4` bytes.
    pub pixels: Vec<u8>,
}

impl Canvas {
    /// Resizes (if needed) and fills with `colour`.
    pub fn clear(&mut self, width: usize, height: usize, colour: Rgb) {
        self.width = width;
        self.height = height;
        self.pixels = vec![255; width * height * 4];
        for px in self.pixels.chunks_exact_mut(4) {
            px[..3].copy_from_slice(&colour);
        }
    }

    /// Sets one pixel; points outside the canvas are ignored.
    pub fn set(&mut self, x: i64, y: i64, colour: Rgb) {
        if x < 0 || y < 0 || x as usize >= self.width || y as usize >= self.height {
            return;
        }
        let k = (y as usize * self.width + x as usize) * 4;
        self.pixels[k..k + 3].copy_from_slice(&colour);
    }

    /// Fills the rectangle with corners `(x0, y0)` and `(x1, y1)` inclusive.
    pub fn rect(&mut self, x0: i64, y0: i64, x1: i64, y1: i64, colour: Rgb) {
        for y in y0.min(y1)..=y0.max(y1) {
            for x in x0.min(x1)..=x0.max(x1) {
                self.set(x, y, colour);
            }
        }
    }

    /// A `thickness`-pixel line from `(x0, y0)` to `(x1, y1)` (Bresenham).
    pub fn line(&mut self, x0: i64, y0: i64, x1: i64, y1: i64, thickness: i64, colour: Rgb) {
        let (dx, dy) = ((x1 - x0).abs(), -(y1 - y0).abs());
        let (sx, sy) = (if x0 < x1 { 1 } else { -1 }, if y0 < y1 { 1 } else { -1 });
        let (mut x, mut y, mut err) = (x0, y0, dx + dy);
        let r = thickness / 2;
        loop {
            self.rect(
                x - r,
                y - r,
                x - r + thickness - 1,
                y - r + thickness - 1,
                colour,
            );
            if x == x1 && y == y1 {
                break;
            }
            let e2 = 2 * err;
            if e2 >= dy {
                err += dy;
                x += sx;
            }
            if e2 <= dx {
                err += dx;
                y += sy;
            }
        }
    }
}

impl Canvas {
    /// A filled disc of radius `r` pixels centred on `(cx, cy)`.
    pub fn disc(&mut self, cx: i64, cy: i64, r: i64, colour: Rgb) {
        for y in -r..=r {
            for x in -r..=r {
                if x * x + y * y <= r * r {
                    self.set(cx + x, cy + y, colour);
                }
            }
        }
    }

    /// A one-pixel ring of radius `r` pixels centred on `(cx, cy)`.
    pub fn ring(&mut self, cx: i64, cy: i64, r: i64, colour: Rgb) {
        for y in -r..=r {
            for x in -r..=r {
                let d = x * x + y * y;
                if d <= r * r && d > (r - 1) * (r - 1) {
                    self.set(cx + x, cy + y, colour);
                }
            }
        }
    }
}

/// Blends `a` toward `b` by `t` in `[0, 1]`.
pub fn mix(a: Rgb, b: Rgb, t: f64) -> Rgb {
    let t = t.clamp(0.0, 1.0);
    let ch = |i: usize| (f64::from(a[i]) + (f64::from(b[i]) - f64::from(a[i])) * t + 0.5) as u8;
    [ch(0), ch(1), ch(2)]
}

#[cfg(test)]
mod tests {
    use super::*;

    const RED: Rgb = [255, 0, 0];

    fn px(c: &Canvas, x: usize, y: usize) -> [u8; 4] {
        let k = (y * c.width + x) * 4;
        [
            c.pixels[k],
            c.pixels[k + 1],
            c.pixels[k + 2],
            c.pixels[k + 3],
        ]
    }

    /// Clearing a 3 × 2 canvas gives 24 bytes (4 per pixel), every pixel the
    /// fill colour and fully opaque: the browser's `ImageData` layout.
    #[test]
    fn clear_fills_every_pixel_opaque() {
        let mut c = Canvas::default();
        c.clear(3, 2, [1, 2, 3]);
        assert_eq!(c.pixels.len(), 24);
        assert!(c.pixels.chunks_exact(4).all(|p| p == [1, 2, 3, 255]));
    }

    /// Setting a pixel off the edge is ignored rather than writing into the
    /// next row or past the buffer.
    #[test]
    fn set_ignores_points_off_the_canvas() {
        let mut c = Canvas::default();
        c.clear(2, 2, [0, 0, 0]);
        c.set(-1, 0, RED);
        c.set(2, 0, RED);
        c.set(0, 5, RED);
        assert!(c.pixels.chunks_exact(4).all(|p| p == [0, 0, 0, 255]));
        c.set(1, 1, RED);
        assert_eq!(px(&c, 1, 1), [255, 0, 0, 255]);
    }

    /// A rectangle includes both corners, whichever order they are given in.
    #[test]
    fn rect_is_inclusive_in_either_order() {
        let mut c = Canvas::default();
        c.clear(4, 4, [0, 0, 0]);
        c.rect(2, 2, 1, 1, RED);
        let red = c.pixels.chunks_exact(4).filter(|p| p[0] == 255).count();
        assert_eq!(red, 4);
        assert_eq!(px(&c, 1, 1)[0], 255);
        assert_eq!(px(&c, 2, 2)[0], 255);
    }

    /// Bresenham's diagonal from (0, 0) to (3, 3) lights exactly the four
    /// pixels on the diagonal and nothing else.
    #[test]
    fn a_one_pixel_diagonal_line() {
        let mut c = Canvas::default();
        c.clear(4, 4, [0, 0, 0]);
        c.line(0, 0, 3, 3, 1, RED);
        for i in 0..4 {
            assert_eq!(px(&c, i, i)[0], 255);
        }
        let red = c.pixels.chunks_exact(4).filter(|p| p[0] == 255).count();
        assert_eq!(red, 4);
    }

    /// Halfway from black to white is mid-grey (128 after rounding), and a
    /// blend fraction outside 0–1 is clamped to the nearer end.
    #[test]
    fn mix_blends_and_clamps() {
        assert_eq!(mix([0, 0, 0], [255, 255, 255], 0.5), [128, 128, 128]);
        assert_eq!(mix([10, 20, 30], [200, 200, 200], -1.0), [10, 20, 30]);
        assert_eq!(mix([10, 20, 30], [200, 200, 200], 2.0), [200, 200, 200]);
    }

    /// A disc of radius 1 is the pixels with x² + y² ≤ 1: the centre and its
    /// four neighbours, a plus sign of 5 pixels. The corners (x² + y² = 2)
    /// are outside.
    #[test]
    fn a_radius_one_disc_is_a_plus_sign() {
        let mut c = Canvas::default();
        c.clear(5, 5, [0, 0, 0]);
        c.disc(2, 2, 1, RED);
        let red = c.pixels.chunks_exact(4).filter(|p| p[0] == 255).count();
        assert_eq!(red, 5);
        assert_eq!(px(&c, 1, 1)[0], 0);
    }

    /// A ring of radius 2 keeps only the pixels with 1 < x² + y² ≤ 4: the
    /// four at distance 2 and the four diagonals at √2, 8 in all. Its middle
    /// stays empty, so the clock's sound rings do not cover the clock.
    #[test]
    fn a_ring_leaves_its_middle_empty() {
        let mut c = Canvas::default();
        c.clear(5, 5, [0, 0, 0]);
        c.ring(2, 2, 2, RED);
        let red = c.pixels.chunks_exact(4).filter(|p| p[0] == 255).count();
        assert_eq!(red, 8);
        assert_eq!(px(&c, 2, 2)[0], 0);
        assert_eq!(px(&c, 4, 2)[0], 255);
    }
}
