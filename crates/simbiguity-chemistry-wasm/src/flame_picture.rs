//! A drawing of a flame scene: the room glowing in the flame's light, the
//! table, a door if there is one, the candle or lamp, and the flame itself
//! leaning and flickering. All flat-colour shapes in pixels, y down, built
//! as meshes plus a draw-command buffer for the WebGL2 executor.

use std::string::String;
use std::vec::Vec;

use simbiguity_chemistry::flame_scenes::{self, Door, FlameScene};
use simbiguity_chemistry::FlameState;
use simbiguity_colour::blackbody_rgb;
use simbiguity_colour::cie::encode_srgb;
use simbiguity_core::Simulation;
use simbiguity_math::float::{cos, sin};
use simbiguity_plot::flip_winding;
use simbiguity_plot::json::labels_json;
use simbiguity_render::camera::orthographic_projection;
use simbiguity_render::{Command, CommandBuffer, Mesh, Program, Uniform};

/// The colour of a black body at `kelvin`, brightest channel 1, encoded
/// for the screen (sRGB): the executor writes colours as given, so a linear
/// colour would look too dark and too red.
pub fn flame_colour(kelvin: f64) -> [f32; 3] {
    blackbody_rgb(kelvin).map(|c| encode_srgb(c) as f32)
}

/// Adds a filled polygon (a fan around its first point) to `mesh`, both
/// windings so it shows whichever way the picture is flipped.
pub fn fan(mesh: &mut Mesh, points: &[(f64, f64)]) {
    let base = mesh.vertex_count() as u32;
    for &(x, y) in points {
        mesh.vertices
            .extend_from_slice(&[x as f32, y as f32, 0.0, 0.0, 0.0, 1.0]);
    }
    for i in 1..points.len().saturating_sub(1) as u32 {
        mesh.indices.extend_from_slice(&[
            base,
            base + i,
            base + i + 1,
            base,
            base + i + 1,
            base + i,
        ]);
    }
}

/// A rectangle from `(x0, y0)` to `(x1, y1)` in pixels.
pub fn rect(mesh: &mut Mesh, x0: f64, y0: f64, x1: f64, y1: f64) {
    fan(mesh, &[(x0, y0), (x1, y0), (x1, y1), (x0, y1)]);
}

/// Pushes `mesh` drawn in `color` and adds it to the list; an empty mesh
/// draws nothing and is dropped.
pub fn paint(cmd: &mut CommandBuffer, meshes: &mut Vec<Mesh>, mesh: Mesh, color: [f32; 4]) {
    if mesh.indices.is_empty() {
        return;
    }
    cmd.push(&Command::SetUniformVec4(Uniform::Color, color));
    cmd.push(&Command::BindMesh(meshes.len() as u32));
    cmd.push(&Command::DrawIndexed {
        count: mesh.indices.len() as u32,
        first: 0,
    });
    meshes.push(mesh);
}

/// The flame's outline from its base at `(bx, by)` to its tip at
/// `(tx, ty)`, `half_width` pixels at its widest (a third of the way up).
pub fn flame_outline(bx: f64, by: f64, tx: f64, ty: f64, half_width: f64) -> Vec<(f64, f64)> {
    let (ax, ay) = (tx - bx, ty - by);
    let len = (ax * ax + ay * ay).sqrt().max(1e-9);
    let (nx, ny) = (-ay / len, ax / len);
    let width = |t: f64| half_width * 2.6 * t.sqrt() * (1.0 - t);
    let mut pts = std::vec![(bx + ax * 0.33, by + ay * 0.33)];
    const N: usize = 16;
    for i in 0..=N {
        let t = i as f64 / N as f64;
        let w = width(t);
        pts.push((bx + ax * t + nx * w, by + ay * t + ny * w));
    }
    for i in (0..N).rev() {
        let t = i as f64 / N as f64;
        let w = width(t);
        pts.push((bx + ax * t - nx * w, by + ay * t - ny * w));
    }
    pts
}

/// The room's background: near black, lit in the flame's colour `rgb` by
/// `glow` (0 dark, 1 as bright as the picture goes).
pub fn room_clear(rgb: [f32; 3], glow: f32) -> [f32; 4] {
    [
        0.06 + 0.4 * glow * rgb[0],
        0.05 + 0.4 * glow * rgb[1],
        0.05 + 0.4 * glow * rgb[2],
        1.0,
    ]
}

/// How brightly a flame giving `lumens` lights the room in the picture:
/// in proportion, full at 150 lm (the lamp turned up).
pub fn glow(lumens: f64) -> f32 {
    (lumens / 150.0).min(1.0) as f32
}

/// Where things go in the picture, in pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Layout {
    /// Canvas width.
    pub width: f64,
    /// Canvas height.
    pub height: f64,
    /// Pixels per metre: the picture is 25 cm tall.
    pub scale: f64,
    /// The table top's y.
    pub table: f64,
    /// The candle's or lamp's centre x.
    pub cx: f64,
}

impl Layout {
    /// The layout of a `width` × `height` canvas.
    pub fn new(width: f64, height: f64) -> Layout {
        let scale = height / 0.25;
        Layout {
            width,
            height,
            scale,
            table: height - 0.02 * scale,
            cx: width * 0.6,
        }
    }
}

/// The door on the left: its dark frame, the panel swinging open as the
/// draught builds, and an arrow for the moving air.
pub fn draw_door(cmd: &mut CommandBuffer, meshes: &mut Vec<Mesh>, at: Layout, door: Door) {
    let Layout {
        width,
        height,
        scale,
        table,
        cx,
    } = at;
    let mut frame = Mesh::default();
    let dx = width * 0.08;
    rect(&mut frame, dx, height * 0.05, dx + width * 0.14, table);
    paint(cmd, meshes, frame, [0.02, 0.02, 0.03, 1.0]);
    let mut panel = Mesh::default();
    let open = (door.air_speed / flame_scenes::DOOR_DRAUGHT).clamp(0.0, 1.0);
    let panel_w = width * 0.14 * (1.0 - 0.8 * open);
    rect(&mut panel, dx, height * 0.05, dx + panel_w, table);
    paint(cmd, meshes, panel, [0.45, 0.30, 0.18, 1.0]);
    let mut arrow = Mesh::default();
    let ay = table - 0.14 * scale;
    let ax0 = dx + width * 0.16;
    let reach = (cx - 0.03 * scale - ax0).max(0.0);
    let ax1 = ax0 + reach * open;
    rect(&mut arrow, ax0, ay - 1.5, ax1, ay + 1.5);
    fan(
        &mut arrow,
        &[(ax1 + 6.0, ay), (ax1, ay - 5.0), (ax1, ay + 5.0)],
    );
    if door.air_speed > 0.01 {
        paint(cmd, meshes, arrow, [0.55, 0.70, 0.85, 1.0]);
    }
}

/// The candle (as tall as `candle_length` metres) or, without one, the
/// lamp with its glass chimney; returns the y of the top of the wick holder.
pub fn draw_holder(
    cmd: &mut CommandBuffer,
    meshes: &mut Vec<Mesh>,
    at: Layout,
    candle_length: Option<f64>,
) -> f64 {
    let Layout {
        scale, table, cx, ..
    } = at;
    match candle_length {
        Some(length) => {
            let mut candle = Mesh::default();
            let half = flame_scenes::CANDLE_DIAMETER / 2.0 * scale;
            let top = table - length * scale;
            rect(&mut candle, cx - half, top, cx + half, table);
            paint(cmd, meshes, candle, [0.93, 0.90, 0.80, 1.0]);
            top
        }
        None => {
            let mut lamp = Mesh::default();
            let r = 0.05 * scale;
            let body_top = table - 0.06 * scale;
            rect(&mut lamp, cx - r, body_top, cx + r, table);
            paint(cmd, meshes, lamp, [0.55, 0.42, 0.20, 1.0]);
            let mut glass = Mesh::default();
            let g = 0.02 * scale;
            let glass_top = body_top - 0.12 * scale;
            rect(&mut glass, cx - g - 2.0, glass_top, cx - g, body_top);
            rect(&mut glass, cx + g, glass_top, cx + g + 2.0, body_top);
            paint(cmd, meshes, glass, [0.75, 0.80, 0.85, 1.0]);
            body_top - 0.01 * scale
        }
    }
}

/// The flame on a wick at `(bx, by)`: an outer glow in the flame's colour
/// `rgb` reaching to its tip, a pale core, and a small blue base along the
/// lean. `half` is its half-width in pixels.
pub fn draw_flame(
    cmd: &mut CommandBuffer,
    meshes: &mut Vec<Mesh>,
    state: &FlameState,
    (bx, by): (f64, f64),
    scale: f64,
    half: f64,
    rgb: [f32; 3],
) {
    let (tx, ty) = (bx + state.tip[0] * scale, by - state.tip[1] * scale);
    let mut outer = Mesh::default();
    fan(&mut outer, &flame_outline(bx, by, tx, ty, half));
    paint(cmd, meshes, outer, [rgb[0], rgb[1], rgb[2], 1.0]);
    let mut core = Mesh::default();
    let (mx, my) = (bx + (tx - bx) * 0.5, by + (ty - by) * 0.5);
    fan(&mut core, &flame_outline(bx, by, mx, my, half * 0.45));
    paint(cmd, meshes, core, [1.0, 0.97, 0.85, 1.0]);
    let mut blue = Mesh::default();
    let (ux, uy) = (sin(state.lean) * 3.0, -cos(state.lean) * 3.0);
    fan(
        &mut blue,
        &flame_outline(bx - ux, by - uy, bx + ux * 2.0, by + uy * 2.0, half * 0.5),
    );
    paint(cmd, meshes, blue, [0.25, 0.35, 0.95, 1.0]);
}

/// Draws the room, table, candle or lamp, door and flame, in pixels with
/// y down. The room glows in the flame's colour as bright as its light.
pub fn picture(scene: &FlameScene, width: f64, height: f64) -> (Vec<u32>, Vec<Mesh>, String) {
    let state = *scene.flame.state();
    let fuel = scene.flame.fuel();
    let rgb = flame_colour(state.colour_temperature);
    let mut cmd = CommandBuffer::new();
    cmd.push(&Command::Clear(room_clear(rgb, glow(state.luminous_flux))));
    cmd.push(&Command::SetProgram(Program::Unlit));
    cmd.push(&Command::Viewport(width as u32, height as u32));
    let proj = orthographic_projection(0.0, width, height, 0.0, -1.0, 1.0);
    cmd.push(&Command::SetUniformMat4(
        Uniform::ViewProj,
        proj.m.map(|x| x as f32),
    ));
    cmd.push(&Command::SetUniformMat4(
        Uniform::Model,
        simbiguity_math::Mat4::IDENTITY.m.map(|x| x as f32),
    ));
    let mut meshes = Vec::new();
    let at = Layout::new(width, height);

    let mut m = Mesh::default();
    rect(&mut m, 0.0, at.table, width, height);
    paint(&mut cmd, &mut meshes, m, [0.30, 0.18, 0.10, 1.0]);

    if let Some(door) = scene.door {
        draw_door(&mut cmd, &mut meshes, at, door);
    }
    let wick_y = draw_holder(&mut cmd, &mut meshes, at, scene.flame.candle_length());
    let mut wick = Mesh::default();
    rect(&mut wick, at.cx - 1.0, wick_y - 4.0, at.cx + 1.0, wick_y);
    paint(&mut cmd, &mut meshes, wick, [0.1, 0.08, 0.06, 1.0]);

    if state.lit {
        let half = fuel.flame_diameter * 0.35 * at.scale * scene.flame.setting().max(0.4);
        let base = (at.cx, wick_y - 2.0);
        draw_flame(&mut cmd, &mut meshes, &state, base, at.scale, half, rgb);
    }
    flip_winding(&mut meshes);
    (cmd.words().to_vec(), meshes, labels_json(&[]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use simbiguity_chemistry::flame_scenes::{candle_by_door, candle_evening, oil_lamp};
    use simbiguity_chemistry::FlameInput;

    /// A 1900 K candle flame on screen is orange: red brightest, then
    /// green, with little blue, and every channel a valid 0–1 colour.
    #[test]
    fn flame_colour_of_a_candle_is_orange() {
        let [r, g, b] = flame_colour(1900.0);
        assert_eq!(r, 1.0);
        assert!(g > 0.4 && g < r, "{g}");
        assert!(b < g && b >= 0.0, "{b}");
    }

    /// A fan of n points makes n − 2 triangles, each written in both
    /// windings (so 6 indices each); fewer than three points make none.
    #[test]
    fn fan_makes_two_sided_triangles() {
        let mut m = Mesh::default();
        fan(&mut m, &[(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)]);
        assert_eq!(m.vertex_count(), 4);
        assert_eq!(m.indices.len(), 12);
        let mut empty = Mesh::default();
        fan(&mut empty, &[(0.0, 0.0), (1.0, 0.0)]);
        assert!(empty.indices.is_empty());
        let mut r = Mesh::default();
        rect(&mut r, 0.0, 0.0, 2.0, 3.0);
        assert_eq!(r.indices.len(), 12);
    }

    /// Painting a mesh adds one colour, bind and draw to the buffer; an
    /// empty mesh adds nothing at all.
    #[test]
    fn paint_skips_empty_meshes() {
        let mut cmd = CommandBuffer::new();
        let start = cmd.words().len();
        let mut meshes = Vec::new();
        paint(&mut cmd, &mut meshes, Mesh::default(), [1.0; 4]);
        assert_eq!(cmd.words().len(), start);
        assert!(meshes.is_empty());
        let mut m = Mesh::default();
        rect(&mut m, 0.0, 0.0, 1.0, 1.0);
        paint(&mut cmd, &mut meshes, m, [1.0; 4]);
        assert_eq!(meshes.len(), 1);
        assert!(cmd.words().len() > start);
    }

    /// The outline is closed around the flame's axis: it starts a third of
    /// the way up, passes through the tip, and is widest near a third up.
    #[test]
    fn flame_outline_reaches_the_tip() {
        let pts = flame_outline(0.0, 0.0, 0.0, -30.0, 5.0);
        assert_eq!(pts.len(), 1 + 17 + 16);
        assert!((pts[0].1 + 9.9).abs() < 1e-9);
        assert!(pts
            .iter()
            .any(|&(x, y)| x.abs() < 1e-9 && (y + 30.0).abs() < 1e-9));
        let widest = pts.iter().map(|p| p.0.abs()).fold(0.0, f64::max);
        assert!(widest > 4.0 && widest < 6.0, "{widest}");
    }

    /// A dark room stays nearly black; a bright flame tints it in its own
    /// colour. Glow is in proportion to the light and stops at 1.
    #[test]
    fn the_room_glows_with_the_flame() {
        assert_eq!(room_clear([1.0, 0.5, 0.2], 0.0), [0.06, 0.05, 0.05, 1.0]);
        let lit = room_clear([1.0, 0.5, 0.2], 1.0);
        assert!(lit[0] > lit[1] && lit[1] > lit[2]);
        assert_eq!(glow(75.0), 0.5);
        assert_eq!(glow(1000.0), 1.0);
    }

    /// The picture is 25 cm tall, so a 400 px canvas has 1600 px a metre
    /// and the table top 2 cm (32 px) above the bottom.
    #[test]
    fn layout_scales_the_scene_to_the_canvas() {
        let at = Layout::new(500.0, 400.0);
        assert_eq!(at.scale, 1600.0);
        assert_eq!(at.table, 368.0);
        assert_eq!(at.cx, 300.0);
    }

    /// A 10 cm candle stands 10 cm tall in the picture; the lamp's body
    /// and chimney take two meshes and the wick sits 7 cm up.
    #[test]
    fn draw_holder_draws_a_candle_or_a_lamp() {
        let at = Layout::new(500.0, 400.0);
        let mut cmd = CommandBuffer::new();
        let mut meshes = Vec::new();
        let top = draw_holder(&mut cmd, &mut meshes, at, Some(0.10));
        assert!((top - (368.0 - 160.0)).abs() < 1e-9);
        assert_eq!(meshes.len(), 1);
        let y = draw_holder(&mut cmd, &mut meshes, at, None);
        assert!((y - (368.0 - 0.07 * 1600.0)).abs() < 1e-9);
        assert_eq!(meshes.len(), 3);
    }

    /// A shut door shows its frame and panel but no moving-air arrow; an
    /// open door with a draught shows the arrow too.
    #[test]
    fn draw_door_shows_the_draught_only_when_air_moves() {
        let at = Layout::new(500.0, 400.0);
        let (mut cmd, mut shut) = (CommandBuffer::new(), Vec::new());
        let still = Door {
            open: false,
            air_speed: 0.0,
        };
        draw_door(&mut cmd, &mut shut, at, still);
        assert_eq!(shut.len(), 2);
        let mut open = Vec::new();
        let draught = Door {
            open: true,
            air_speed: 0.4,
        };
        draw_door(&mut cmd, &mut open, at, draught);
        assert_eq!(open.len(), 3);
    }

    /// A lit flame is three shapes: glow, core and blue base.
    #[test]
    fn draw_flame_draws_three_layers() {
        let scene = candle_evening().unwrap();
        let (mut cmd, mut meshes) = (CommandBuffer::new(), Vec::new());
        let state = *scene.flame.state();
        draw_flame(
            &mut cmd,
            &mut meshes,
            &state,
            (100.0, 100.0),
            1600.0,
            12.0,
            [1.0, 0.6, 0.2],
        );
        assert_eq!(meshes.len(), 3);
    }

    /// The whole picture: table, candle, wick and three flame layers for
    /// the lit evening candle; the door adds its frame and panel; a candle
    /// put out loses its flame and the room goes dark.
    #[test]
    fn picture_of_each_scene() {
        let evening = candle_evening().unwrap();
        let (words, meshes, labels) = picture(&evening, 500.0, 400.0);
        assert!(!words.is_empty());
        assert_eq!(meshes.len(), 6);
        assert_eq!(labels, "[]");
        let door = candle_by_door().unwrap();
        assert_eq!(picture(&door, 500.0, 400.0).1.len(), 8);
        let lamp = oil_lamp().unwrap();
        assert_eq!(picture(&lamp, 500.0, 400.0).1.len(), 7);
        let mut out = candle_evening().unwrap();
        out.flame.apply(FlameInput::PutOut);
        out.try_step().unwrap();
        assert_eq!(picture(&out, 500.0, 400.0).1.len(), 3);
    }
}
