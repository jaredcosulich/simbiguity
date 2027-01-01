//! The pictures the demo shows, drawn in Rust as finished RGBA pixels.
//!
//! Each function takes plain simulation output (a row of displacements, a
//! spectrum, a tank) and paints it onto a [`Canvas`]; the page only copies
//! the pixels to the screen. Keeping the drawing here keeps logic out of the
//! JavaScript and lets every picture be tested natively.

use crate::raster::{mix, Canvas, Rgb};
use simbiguity_waves::{DoubleSlit, Tank};

/// The dark blue-black behind every picture.
pub const BACKGROUND: Rgb = [16, 22, 34];
/// The faint rest line and baseline.
pub const AXIS: Rgb = [60, 72, 92];
/// The string (or the pipe's pressure) itself.
pub const TRACE: Rgb = [255, 196, 87];
/// Where the textbook harmonics fall on a spectrum.
pub const HARMONIC_MARK: Rgb = [70, 120, 170];
/// A spectrum's bars.
pub const BAR: Rgb = [110, 200, 255];
/// Walls, pipe walls and the string's end posts.
pub const WALL: Rgb = [150, 140, 128];
/// Still water.
pub const WATER: Rgb = [24, 70, 120];
/// A ripple's crest.
pub const CREST: Rgb = [225, 245, 255];
/// A ripple's trough.
pub const TROUGH: Rgb = [4, 14, 38];
/// The screen line and its brightness strip.
pub const SCREEN: Rgb = [255, 214, 102];

/// Pixels between a line picture's edge and the ends of the medium.
pub const MARGIN: i64 = 12;

/// Width of the brightness strip to the right of the tank picture.
pub const STRIP: usize = 24;

/// What holds the ends of the medium in a line picture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Frame {
    /// A string: a short post at each end.
    String,
    /// A pipe: walls above and below, and a cap on the left if it is stopped.
    Pipe {
        /// Whether the left end is closed.
        closed_left: bool,
    },
}

/// Draws `ys` (a string's displacement or a pipe's pressure, node by node)
/// as a trace across a `width × height` picture. `scale` is the height that
/// reaches 38% of the picture above the rest line.
pub fn draw_line(
    image: &mut Canvas,
    width: u32,
    height: u32,
    ys: &[f64],
    scale: f64,
    frame: Frame,
) {
    let (w, ht) = (width.clamp(16, 4096) as i64, height.clamp(16, 4096) as i64);
    image.clear(w as usize, ht as usize, BACKGROUND);
    let mid = ht / 2;
    let margin = MARGIN;
    image.line(margin, mid, w - margin, mid, 1, AXIS);
    let last = ys.len().saturating_sub(1).max(1) as f64;
    let to_px = |k: usize, y: f64| {
        let x = margin as f64 + k as f64 / last * (w - 2 * margin) as f64;
        let v = (y / scale).clamp(-1.25, 1.25);
        (x as i64, mid - (v * 0.38 * ht as f64) as i64)
    };
    let mut prev = to_px(0, ys.first().copied().unwrap_or(0.0));
    for (k, y) in ys.iter().enumerate().skip(1) {
        let p = to_px(k, *y);
        image.line(prev.0, prev.1, p.0, p.1, 3, TRACE);
        prev = p;
    }
    match frame {
        Frame::Pipe { closed_left } => {
            // Draw the pipe walls, and a cap on a closed end.
            let top = mid - (0.45 * ht as f64) as i64;
            let bottom = mid + (0.45 * ht as f64) as i64;
            image.rect(margin, top - 2, w - margin, top, WALL);
            image.rect(margin, bottom, w - margin, bottom + 2, WALL);
            if closed_left {
                image.rect(margin - 4, top - 2, margin, bottom + 2, WALL);
            }
        }
        Frame::String => {
            for x in [margin, w - margin] {
                image.rect(x - 3, mid - 10, x + 3, mid + 10, WALL);
            }
        }
    }
}

/// Draws `spectrum` (amplitudes in evenly spaced bins from 0 to
/// `max_frequency` Hz) as bars, with a faint mark at each textbook
/// resonance `resonance(n)` below the top frequency.
pub fn draw_spectrum(
    image: &mut Canvas,
    width: u32,
    height: u32,
    spectrum: &[f64],
    max_frequency: f64,
    resonance: impl Fn(u32) -> f64,
) {
    let (w, ht) = (width.clamp(16, 4096) as i64, height.clamp(16, 4096) as i64);
    image.clear(w as usize, ht as usize, BACKGROUND);
    let top = spectrum.iter().cloned().fold(0.0_f64, f64::max);
    if max_frequency > 0.0 {
        for n in 1..200 {
            let f = resonance(n);
            if f > max_frequency {
                break;
            }
            let x = (f / max_frequency * w as f64) as i64;
            image.line(x, 0, x, ht - 1, 1, HARMONIC_MARK);
        }
    }
    let bins = spectrum.len().max(1) as f64;
    for (k, a) in spectrum.iter().enumerate() {
        let x0 = (k as f64 / bins * w as f64) as i64;
        let x1 = ((k + 1) as f64 / bins * w as f64) as i64 - 1;
        let frac = if top > 0.0 { a / top } else { 0.0 };
        let y = ht - 1 - (frac * (ht - 4) as f64) as i64;
        image.rect(x0, y, x1.max(x0), ht - 1, BAR);
    }
    image.line(0, ht - 1, w - 1, ht - 1, 1, AXIS);
}

/// The colour of water at height `u`: light for a crest, dark for a trough.
pub fn water_colour(u: f64) -> Rgb {
    let u = (u * 2.5).clamp(-1.0, 1.0);
    if u >= 0.0 {
        mix(WATER, CREST, u)
    } else {
        mix(WATER, TROUGH, -u)
    }
}

/// Draws the `(margin..nx-margin) × (margin..ny-margin)` region of `tank`
/// onto `image` (sized `(nx - 2*margin + extra_width) × (ny - 2*margin)`),
/// mapping walls to [`WALL`] and water displacement through [`water_colour`].
#[inline(never)]
fn draw_tank_cells(image: &mut Canvas, tank: &Tank, margin: usize, extra_width: usize) {
    let (nx, ny) = (tank.nx(), tank.ny());
    let (w, ht) = (nx - 2 * margin, ny - 2 * margin);
    image.clear(w + extra_width, ht, BACKGROUND);
    let field = tank.field();
    let walls = tank.walls();
    for j in margin..ny - margin {
        let y = (ny - 1 - margin - j) as i64;
        let row = j * nx;
        for i in margin..nx - margin {
            let k = row + i;
            let colour = if walls[k] {
                WALL
            } else {
                water_colour(field[k])
            };
            image.set((i - margin) as i64, y, colour);
        }
    }
}

/// Draws the open water of `tank` (one pixel per cell, crests light,
/// troughs dark, walls grey; the absorbing sponge round the edge is left
/// out) with the screen's averaged brightness as a strip on the right.
pub fn draw_tank(image: &mut Canvas, tank: &Tank, setup: &DoubleSlit) {
    let (nx, ny) = (tank.nx(), tank.ny());
    let p = tank.params();
    let margin = ((p.absorbing_width / p.spacing) as usize)
        .min(nx / 3)
        .min(ny / 3);
    let w = nx - 2 * margin;
    draw_tank_cells(image, tank, margin, STRIP);
    let pixel = |i: usize, j: usize| ((i - margin) as i64, (ny - 1 - margin - j) as i64);
    let screen_x = setup.screen_x();
    if let (Ok((si, _)), Ok(profile)) = (tank.cell_at(screen_x, 0.0), tank.screen(screen_x)) {
        let visible = &profile[margin..ny - margin];
        let top = visible.iter().cloned().fold(0.0_f64, f64::max);
        for (n, v) in visible.iter().enumerate() {
            let (x, y) = pixel(si.max(margin), n + margin);
            image.set(x, y, SCREEN);
            let b = if top > 0.0 { v / top } else { 0.0 };
            image.rect(
                w as i64 + 2,
                y,
                (w + STRIP - 1) as i64,
                y,
                mix(BACKGROUND, SCREEN, b),
            );
        }
    }
}

/// Draws a closed tank (such as a circular drum or rectangular box) without
/// an absorbing sponge crop or a double-slit brightness strip: walls are grey
/// and open water maps displacement through [`water_colour`].
pub fn draw_closed_tank(image: &mut Canvas, tank: &Tank) {
    draw_tank_cells(image, tank, 0, 0);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The RGB of pixel (x, y).
    fn px(c: &Canvas, x: usize, y: usize) -> Rgb {
        let k = (y * c.width + x) * 4;
        [c.pixels[k], c.pixels[k + 1], c.pixels[k + 2]]
    }

    fn count(c: &Canvas, colour: Rgb) -> usize {
        c.pixels
            .chunks_exact(4)
            .filter(|p| p[..3] == colour)
            .count()
    }

    /// A string at rest draws as a flat trace along the middle row, between
    /// the two end posts.
    #[test]
    fn a_still_string_is_a_flat_line() {
        let mut c = Canvas::default();
        draw_line(&mut c, 100, 40, &[0.0; 11], 1.0, Frame::String);
        assert_eq!((c.width, c.height, c.pixels.len()), (100, 40, 100 * 40 * 4));
        assert_eq!(px(&c, 50, 20), TRACE);
        assert_eq!(px(&c, 50, 5), BACKGROUND);
        assert_eq!(px(&c, MARGIN as usize, 12), WALL);
    }

    /// A displacement equal to `scale` lifts the trace 38% of the picture
    /// above the middle: in a 100-pixel-tall picture, from row 50 to row 12.
    #[test]
    fn a_full_scale_bump_reaches_38_percent_up() {
        let mut c = Canvas::default();
        let mut ys = [0.0; 11];
        ys[5] = 2.0;
        draw_line(&mut c, 100, 100, &ys, 2.0, Frame::String);
        assert_eq!(px(&c, 50, 12), TRACE);
        assert_eq!(px(&c, 50, 6), BACKGROUND);
    }

    /// A stopped pipe gets a wall cap at its left end; an open pipe has none.
    #[test]
    fn a_stopped_pipe_is_capped_on_the_left() {
        let mut open = Canvas::default();
        draw_line(
            &mut open,
            100,
            40,
            &[0.0; 11],
            1.0,
            Frame::Pipe { closed_left: false },
        );
        let mut stopped = Canvas::default();
        draw_line(
            &mut stopped,
            100,
            40,
            &[0.0; 11],
            1.0,
            Frame::Pipe { closed_left: true },
        );
        assert_eq!(px(&stopped, MARGIN as usize - 2, 20), WALL);
        assert_eq!(px(&open, MARGIN as usize - 2, 20), BACKGROUND);
    }

    /// Absurd sizes are clamped to 16–4096 pixels instead of allocating
    /// nothing or gigabytes.
    #[test]
    fn picture_sizes_are_clamped() {
        let mut c = Canvas::default();
        draw_line(&mut c, 0, 100_000, &[0.0; 3], 1.0, Frame::String);
        assert_eq!((c.width, c.height), (16, 4096));
    }

    /// In a 100-bin spectrum up to 1000 Hz drawn 100 pixels wide, a peak in
    /// bin 11 (110 Hz) is the tallest bar, reaching the top, and the
    /// harmonic marks at 110, 220, … Hz land at x = 11, 22, ….
    #[test]
    fn the_loudest_bin_is_the_tallest_bar() {
        let mut spectrum = [0.0; 100];
        spectrum[11] = 1.0;
        spectrum[22] = 0.5;
        let mut c = Canvas::default();
        draw_spectrum(&mut c, 100, 50, &spectrum, 1000.0, |n| 110.0 * f64::from(n));
        assert_eq!(px(&c, 11, 3), BAR);
        assert_eq!(px(&c, 22, 3), HARMONIC_MARK);
        assert_eq!(px(&c, 22, 30), BAR);
        assert_eq!(px(&c, 33, 3), HARMONIC_MARK);
    }

    /// Crests are lighter than still water and troughs darker; heights past
    /// ±0.4 saturate to the full crest or trough colour.
    #[test]
    fn water_is_light_at_crests_and_dark_in_troughs() {
        assert_eq!(water_colour(0.0), WATER);
        assert_eq!(water_colour(0.4), CREST);
        assert_eq!(water_colour(-5.0), TROUGH);
        assert!(water_colour(0.2)[0] > WATER[0]);
    }

    /// A freshly built double-slit tank draws its open water (the sponge
    /// trimmed off) plus the 24-pixel strip, with the slit barrier in wall
    /// grey and the screen line in yellow.
    #[test]
    fn the_tank_picture_shows_the_barrier_and_screen() {
        let setup = DoubleSlit {
            wavelength: 0.04,
            separation: 0.2,
            slit_width: 0.02,
            screen_distance: 0.9,
            half_height: 0.45,
            cells_per_wavelength: 10.0,
            courant: 0.6,
        };
        let tank = setup.build().unwrap_or_else(|e| panic!("{e}"));
        let mut c = Canvas::default();
        draw_tank(&mut c, &tank, &setup);
        // The sponge is five wavelengths of ten cells: about 50 cells a side.
        let p = tank.params();
        let margin = (p.absorbing_width / p.spacing) as usize;
        assert!((49..=50).contains(&margin));
        assert_eq!(c.width, tank.nx() - 2 * margin + STRIP);
        assert_eq!(c.height, tank.ny() - 2 * margin);
        assert!(count(&c, WALL) > c.height / 2, "barrier missing");
        assert!(count(&c, SCREEN) >= c.height, "screen line missing");
    }

    /// A closed circular drum renders full `nx × ny` pixels with no sponge
    /// crop or brightness strip, grey rim walls outside the circle, and
    /// displaced water inside.
    #[test]
    fn closed_drum_renders_rim_and_water_without_strip() {
        let mut tank = Tank::new(simbiguity_waves::TankParams {
            width: 0.4,
            height: 0.4,
            spacing: 0.01,
            wave_speed: 1.0,
            dt: 0.005,
            absorbing_width: 0.0,
        })
        .unwrap_or_else(|e| panic!("{e}"));
        tank.add_circular_rim(0.2, 0.2, 0.16)
            .unwrap_or_else(|e| panic!("{e}"));
        tank.drop_impulse(0.2, 0.2, 0.05, 1.0)
            .unwrap_or_else(|e| panic!("{e}"));
        let mut c = Canvas::default();
        draw_closed_tank(&mut c, &tank);
        assert_eq!((c.width, c.height), (tank.nx(), tank.ny()));
        assert_eq!(px(&c, 0, 0), WALL);
        assert_eq!(px(&c, tank.nx() / 2, tank.ny() / 2), CREST);
        assert!(count(&c, WALL) > 0);
        assert!(count(&c, WATER) > 0);
    }
}
