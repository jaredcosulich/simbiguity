//! The two pictures the page shows, drawn into the state's canvas: the
//! floor plan from above and the reverberation-time bar chart.

use simbiguity_audio::AudioError;

use crate::raster::{mix, Rgb};
use crate::state::{heard, State, DOOR_WIDTH};

const PAPER: Rgb = [246, 245, 242];
const INK: Rgb = [27, 31, 39];
const CLOCK: Rgb = [217, 72, 15];
const EAR: Rgb = [37, 99, 235];
const OAK_DOOR: Rgb = [140, 90, 40];
/// The hall's colour in the chart (matches the page's `--hall`).
pub const HALL: Rgb = [214, 140, 60];
/// The library's colour in the chart (matches the page's `--lib`).
pub const LIBRARY: Rgb = [70, 130, 180];

/// The colour of a floor: the catalog's linear albedo, gamma-encoded (≈ √)
/// so it looks right on screen.
pub fn floor_colour(id: &str) -> Rgb {
    let lin = simbiguity_materials::find(id)
        .ok()
        .and_then(|m| m.look)
        .map_or([0.5; 3], |l| l.albedo.value);
    lin.map(|c| (c.clamp(0.0, 1.0).sqrt() * 255.0 + 0.5) as u8)
}

/// Draws the floor plan from above: each room in its floor's colour, the
/// brick walls, the door (a gap when open), the clock, the listener with a
/// tick for the way they face, and a line from where the sound seems to
/// come from, as bright as it is direct.
pub fn draw_plan(s: &mut State, width: u32, height: u32) {
    let (w, h) = (width.max(8) as usize, height.max(8) as usize);
    s.canvas.clear(w, h, PAPER);
    let total = s.rooms[0].length + s.rooms[1].length;
    let deep = s.rooms[0].width.max(s.rooms[1].width);
    let margin = 12.0;
    let scale = ((w as f64 - 2.0 * margin) / total).min((h as f64 - 2.0 * margin) / deep);
    // Centre the plan in whichever direction has room to spare.
    let left = (w as f64 - total * scale) / 2.0;
    let top = (h as f64 - deep * scale) / 2.0;
    let px = |p: [f64; 2]| -> (i64, i64) {
        (
            (left + p[0] * scale) as i64,
            (top + (deep - p[1]) * scale) as i64,
        )
    };
    for i in 0..2 {
        let (min, max) = s.bounds(i);
        let colour = floor_colour(s.material(s.rooms[i].floor));
        let (x0, y1) = px(min);
        let (x1, y0) = px(max);
        s.canvas.rect(x0, y0, x1, y1, colour);
        let wall = 3;
        s.canvas.line(x0, y0, x1, y0, wall, INK);
        s.canvas.line(x0, y1, x1, y1, wall, INK);
        s.canvas.line(x0, y0, x0, y1, wall, INK);
        s.canvas.line(x1, y0, x1, y1, wall, INK);
    }
    // The door: a gap in the shared wall, with the leaf swung open.
    let d = s.door();
    let (dx, dy0) = px([d[0], d[1] + DOOR_WIDTH / 2.0]);
    let (_, dy1) = px([d[0], d[1] - DOOR_WIDTH / 2.0]);
    let gap = mix(
        floor_colour(s.material(s.rooms[0].floor)),
        floor_colour(s.material(s.rooms[1].floor)),
        0.5,
    );
    s.canvas.rect(dx - 2, dy0, dx + 2, dy1, gap);
    let leaf = (DOOR_WIDTH * scale) as i64;
    let angle = s.door_open * core::f64::consts::FRAC_PI_2;
    let (ex, ey) = (
        dx + (angle.sin() * leaf as f64) as i64,
        dy0 + (angle.cos() * leaf as f64) as i64,
    );
    s.canvas.line(dx, dy0, ex, ey, 4, OAK_DOOR);
    // Where the sound seems to come from, to the listener.
    let from = [s.heard[heard::FROM_X], s.heard[heard::FROM_Y]];
    let (fx, fy) = px(from);
    let (lx, ly) = px(s.listener);
    let direct = s.heard[heard::DIRECT];
    let path = mix(PAPER, CLOCK, 0.25 + 0.75 * direct.sqrt());
    if from != [0.0, 0.0] {
        s.canvas.line(fx, fy, lx, ly, 2, path);
    }
    // The clock with rings, and the listener with a facing tick.
    let (cx, cy) = px(s.source);
    for k in 1..=3 {
        s.canvas
            .ring(cx, cy, 6 + 5 * k, mix(CLOCK, PAPER, 0.25 * k as f64));
    }
    s.canvas.disc(cx, cy, 6, CLOCK);
    s.canvas.disc(lx, ly, 7, EAR);
    let (tx, ty) = (
        lx + (s.facing.cos() * 14.0) as i64,
        ly - (s.facing.sin() * 14.0) as i64,
    );
    s.canvas.line(lx, ly, tx, ty, 3, EAR);
}

/// Draws the two rooms' reverberation times side by side at each octave
/// band (hall orange, library blue), with a grid line every second.
/// Returns the chart's top, in whole seconds.
pub fn draw_rt60(s: &mut State, width: u32, height: u32) -> Result<i32, AudioError> {
    let mut t = [[0.0; 6]; 2];
    for (room, row) in t.iter_mut().enumerate() {
        for (band, v) in row.iter_mut().enumerate() {
            *v = s.rt60(room, band, false)?;
        }
    }
    let longest = t.iter().flatten().fold(0.0_f64, |m, x| m.max(*x));
    let top = longest.ceil().max(1.0);
    let (w, h) = (width.max(8) as usize, height.max(8) as usize);
    s.canvas.clear(w, h, [255, 255, 255]);
    let (left, bottom) = (6.0, 4.0);
    let plot_h = h as f64 - bottom - 4.0;
    let y_of = |sec: f64| (4.0 + plot_h * (1.0 - sec / top)) as i64;
    for sec in 0..=(top as i64) {
        let y = y_of(sec as f64);
        s.canvas
            .line(left as i64, y, w as i64 - 2, y, 1, [225, 225, 230]);
    }
    let slot = (w as f64 - left - 4.0) / 6.0;
    for (room, (row, colour)) in t.iter().zip([HALL, LIBRARY]).enumerate() {
        for (band, &sec) in row.iter().enumerate() {
            let x0 = left + slot * band as f64 + slot * (0.15 + 0.36 * room as f64);
            let x1 = x0 + slot * 0.32;
            s.canvas
                .rect(x0 as i64, y_of(sec), x1 as i64, y_of(0.0), colour);
        }
    }
    Ok(top as i32)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pixel(s: &State, x: usize, y: usize) -> Rgb {
        let i = 4 * (y * s.canvas.width + x);
        [
            s.canvas.pixels[i],
            s.canvas.pixels[i + 1],
            s.canvas.pixels[i + 2],
        ]
    }

    /// A floor's colour is the catalog albedo, gamma-encoded by a square
    /// root. An unknown material counts as linear 0.5 grey: √0.5 = 0.707 of
    /// full brightness, 0.707 × 255 = 180.3, so byte 180.
    #[test]
    fn floor_colour_comes_from_the_catalog() {
        assert_eq!(floor_colour("unobtainium"), [180, 180, 180]);
        assert_ne!(floor_colour("oak"), floor_colour("wool-carpet"));
    }

    /// The plan fills the requested size, and the hall's middle is painted
    /// in its slate floor's colour, so what you see is what the room is made of.
    #[test]
    fn plan_paints_each_room_in_its_floor_colour() {
        let mut s = State::default();
        draw_plan(&mut s, 360, 160);
        assert_eq!((s.canvas.width, s.canvas.height), (360, 160));
        assert_eq!(pixel(&s, 90, 120), floor_colour("slate"));
    }

    /// The chart's top rounds the longest T60 up to a whole second: the
    /// default hall rings for about 4.5 s at its slowest band, so the top
    /// is at least 5 s, and the tallest bar is hall orange.
    #[test]
    fn rt60_chart_top_is_the_longest_time_rounded_up() {
        let mut s = State::default();
        let top = draw_rt60(&mut s, 240, 100).unwrap();
        let longest = (0..6)
            .map(|b| s.rt60(0, b, false).unwrap())
            .fold(0.0, f64::max);
        assert_eq!(top as f64, longest.ceil());
        assert!(top >= 5);
    }

    /// Tiny sizes are raised to 8 × 8 so the canvas never has zero pixels.
    #[test]
    fn tiny_canvases_are_raised_to_eight_pixels() {
        let mut s = State::default();
        draw_plan(&mut s, 1, 1);
        assert_eq!((s.canvas.width, s.canvas.height), (8, 8));
    }
}
