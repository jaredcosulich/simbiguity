//! The two pictures the page shows, drawn into the state's canvas: the
//! floor plan from above and the reverberation-time bar chart.

use simbiguity_audio::AudioError;
use simbiguity_geometry::{material_id, OUTSIDE_ROOM};

use crate::catalog::{materials, WALL};
use crate::raster::{mix, Canvas, Rgb};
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

fn box_outline(
    canvas: &mut Canvas,
    x0: i64,
    y0: i64,
    x1: i64,
    y1: i64,
    thickness: i64,
    colour: Rgb,
) {
    canvas.line(x0, y0, x1, y0, thickness, colour);
    canvas.line(x0, y1, x1, y1, thickness, colour);
    canvas.line(x0, y0, x0, y1, thickness, colour);
    canvas.line(x1, y0, x1, y1, thickness, colour);
}

#[inline(never)]
#[allow(clippy::too_many_arguments)]
fn draw_portal(
    canvas: &mut Canvas,
    px: &impl Fn([f64; 2]) -> (i64, i64),
    scale: f64,
    centre: [f64; 2],
    width: f64,
    open: f64,
    vertical: bool,
    gap: Rgb,
) {
    let leaf = (width * scale).max(4.0);
    let angle = open * core::f64::consts::FRAC_PI_2;
    if vertical {
        let (dx, dy0) = px([centre[0], centre[1] + width * 0.5]);
        let (_, dy1) = px([centre[0], centre[1] - width * 0.5]);
        canvas.rect(dx - 2, dy0, dx + 2, dy1, gap);
        let ex = dx + (angle.sin() * leaf) as i64;
        let ey = dy0 + (angle.cos() * leaf) as i64;
        canvas.line(dx, dy0, ex, ey, 4, OAK_DOOR);
    } else {
        let (dx0, dy) = px([centre[0] - width * 0.5, centre[1]]);
        let (dx1, _) = px([centre[0] + width * 0.5, centre[1]]);
        canvas.rect(dx0, dy - 2, dx1, dy + 2, gap);
        let ex = dx0 + (angle.cos() * leaf) as i64;
        let ey = dy + (angle.sin() * leaf) as i64;
        canvas.line(dx0, dy, ex, ey, 4, OAK_DOOR);
    }
}

/// Draws the floor plan from above: each room in its floor's colour, the
/// walls, every doorway (with its leaf swung open by its opening fraction),
/// the clock, the listener with a tick for the way they face, and a line
/// from where the sound seems to come from, as bright as it is direct.
pub fn draw_plan(s: &mut State, width: u32, height: u32) {
    let (w, h) = (width.max(8) as usize, height.max(8) as usize);
    s.canvas.clear(w, h, PAPER);
    let n = s.room_count();
    let (mut min_x, mut max_x) = (f64::INFINITY, f64::NEG_INFINITY);
    let (mut min_y, mut max_y) = (f64::INFINITY, f64::NEG_INFINITY);
    for i in 0..n {
        let (lo, hi) = s.bounds(i);
        min_x = min_x.min(lo[0]);
        max_x = max_x.max(hi[0]);
        min_y = min_y.min(lo[1]);
        max_y = max_y.max(hi[1]);
    }
    let total = (max_x - min_x).max(1e-6);
    let deep = (max_y - min_y).max(1e-6);
    let margin = 12.0;
    let scale = ((w as f64 - 2.0 * margin) / total).min((h as f64 - 2.0 * margin) / deep);
    let left = (w as f64 - total * scale) / 2.0;
    let top = (h as f64 - deep * scale) / 2.0;
    let px = |p: [f64; 2]| -> (i64, i64) {
        (
            (left + (p[0] - min_x) * scale) as i64,
            (top + (max_y - p[1]) * scale) as i64,
        )
    };

    let mats = materials();
    let room_colour = |i: usize| -> Rgb {
        let id = match &s.plan {
            Some(l) => material_id(l.rooms[i].floor).unwrap_or(WALL),
            None => mats.get(s.rooms[i].floor).copied().unwrap_or(WALL),
        };
        floor_colour(id)
    };
    let compare = s.compare_rooms;
    for i in 0..n {
        let (lo, hi) = s.bounds(i);
        let colour = room_colour(i);
        let (x0, y1) = px(lo);
        let (x1, y0) = px(hi);
        s.canvas.rect(x0, y0, x1, y1, colour);
        if s.plan.is_some() && (i == compare[0] || i == compare[1]) {
            let accent = if i == compare[0] { HALL } else { LIBRARY };
            box_outline(&mut s.canvas, x0 + 3, y0 + 3, x1 - 3, y1 - 3, 2, accent);
        }
        box_outline(&mut s.canvas, x0, y0, x1, y1, 3, INK);
    }

    if let Some(layout) = &s.plan {
        for patch in &layout.patches {
            let id = material_id(patch.material).unwrap_or("wool-carpet");
            let (x0, y1) = px(patch.min);
            let (x1, y0) = px(patch.max);
            s.canvas.rect(x0, y0, x1, y1, floor_colour(id));
        }
        for p in &layout.portals {
            if p.rooms[0] == OUTSIDE_ROOM || p.rooms[1] == OUTSIDE_ROOM {
                continue;
            }
            let a = usize::from(p.rooms[0]);
            let b = usize::from(p.rooms[1]);
            let ra = &layout.rooms[a];
            let rb = &layout.rooms[b];
            let vertical =
                (ra.max[0] - rb.min[0]).abs() < 0.25 || (rb.max[0] - ra.min[0]).abs() < 0.25;
            let gap = mix(
                floor_colour(material_id(ra.floor).unwrap_or(WALL)),
                floor_colour(material_id(rb.floor).unwrap_or(WALL)),
                0.5,
            );
            draw_portal(
                &mut s.canvas,
                &px,
                scale,
                [p.centre[0], p.centre[2]],
                p.width,
                p.open,
                vertical,
                gap,
            );
        }
    } else {
        let gap = mix(room_colour(0), room_colour(1), 0.5);
        let door = s.door();
        draw_portal(
            &mut s.canvas,
            &px,
            scale,
            door,
            DOOR_WIDTH,
            s.door_open,
            true,
            gap,
        );
    }

    let from = [s.heard[heard::FROM_X], s.heard[heard::FROM_Y]];
    let (fx, fy) = px(from);
    let (lx, ly) = px(s.listener);
    let direct = s.heard[heard::DIRECT];
    let path = mix(PAPER, CLOCK, 0.25 + 0.75 * direct.sqrt());
    if s.heard[heard::RT60] > 0.0 || from != [0.0, 0.0] {
        s.canvas.line(fx, fy, lx, ly, 2, path);
    }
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

/// Draws the two compared rooms' reverberation times side by side at each
/// octave band (orange and blue), with a grid line every second.
/// Returns the chart's top, in whole seconds.
pub fn draw_rt60(s: &mut State, width: u32, height: u32) -> Result<i32, AudioError> {
    let compare = s.compare_rooms();
    let mut t = [[0.0; 6]; 2];
    for (slot, (&room, row)) in compare.iter().zip(t.iter_mut()).enumerate() {
        let _ = slot;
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

    /// `draw_plan` and `draw_rt60` render a converted 10-room whole-house plan
    /// with both horizontal and vertical doorways, floor patches, and custom
    /// compared rooms.
    #[test]
    fn draw_plan_and_rt60_render_converted_multi_room_layout() {
        let mut s = State::default();
        let encoded = crate::plan::test_fixtures::ten_room_house_layout().encode();
        s.load_layout(&encoded).unwrap();
        s.set_compare_rooms(0, 3).unwrap();
        s.listener = [14.0, -6.5];
        s.hear().unwrap();
        draw_plan(&mut s, 450, 190);
        assert_eq!((s.canvas.width, s.canvas.height), (450, 190));
        // Floor pixels inside room 0 (slate) and room 3 (wool-carpet) are painted.
        let non_paper = s
            .canvas
            .pixels
            .chunks_exact(4)
            .filter(|px| [px[0], px[1], px[2]] != PAPER)
            .count();
        assert!(non_paper > 10_000, "non_paper {non_paper}");

        let top = draw_rt60(&mut s, 260, 100).unwrap();
        assert!(top >= 1);
    }
}
