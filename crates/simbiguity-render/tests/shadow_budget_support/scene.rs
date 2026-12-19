//! Scene construction for the 1440p four-light soft-shadow budget test.

use simbiguity_math::{Mat4, Vec3};
use simbiguity_render::shadow::SUN_ANGULAR_RADIUS;
use simbiguity_render::{
    LightSource, Material, Mesh, MeshId, OrbitCamera, Post, Scene, Shadow, MAX_SHADOWS,
};

pub const WIDTH: u32 = 2560;
pub const HEIGHT: u32 = 1440;

/// Initial light sizes (sun angular radius in radians; spot and point bulb radii
/// in metres) across the four shadow slots.
pub const INITIAL_LIGHT_SIZES: [f64; MAX_SHADOWS] = [SUN_ANGULAR_RADIUS, 0.04, 0.03, 0.02];

/// Softer mid-sequence light sizes (hazy sun and larger frosted bulbs) applied
/// halfway through the timed 120-frame run so shadow params recompute live.
pub const SOFT_LIGHT_SIZES: [f64; MAX_SHADOWS] = [0.035, 0.08, 0.09, 0.06];

const ROOM_HALF_WIDTH: f64 = 2.4;
const ROOM_HEIGHT: f64 = 2.8;
const WALL_THICKNESS: f64 = 0.1;

/// Default orbit camera framing the windowed room, wooden chair, and lattice
/// cube from inside the room.
pub fn default_shadow_camera() -> OrbitCamera {
    OrbitCamera {
        target: Vec3::new(-0.3, 1.0, -0.1),
        yaw: 0.42,
        pitch: 15f64.to_radians(),
        distance: 3.8,
        ..OrbitCamera::default()
    }
}

/// Adds a scaled axis-aligned slab centred at `centre` with extents `size`.
fn add_block(s: &mut Scene, slab: MeshId, centre: Vec3, size: Vec3, material: Material) {
    s.add_node(
        slab,
        Mat4::translation(centre) * Mat4::scale(size),
        material,
    );
}

/// Adds the oak floor, plaster ceiling, back wall, and left wall of the room.
fn add_room_shell(s: &mut Scene, slab: MeshId, plaster: Material) {
    let oak = Material::pbr([0.45, 0.3, 0.18], 0.55, 0.0);
    let (r, h, wall) = (ROOM_HALF_WIDTH, ROOM_HEIGHT, WALL_THICKNESS);

    add_block(
        s,
        slab,
        Vec3::new(0.0, -0.02, 0.0),
        Vec3::new(2.0 * r, 0.04, 2.0 * r),
        oak,
    );
    add_block(
        s,
        slab,
        Vec3::new(0.0, h + 0.02, 0.0),
        Vec3::new(2.0 * r + 0.4, 0.04, 2.0 * r + 0.4),
        plaster,
    );
    add_block(
        s,
        slab,
        Vec3::new(0.0, h * 0.5, -r),
        Vec3::new(2.0 * r, h, wall),
        plaster,
    );
    add_block(
        s,
        slab,
        Vec3::new(-r, h * 0.5, 0.0),
        Vec3::new(wall, h, 2.0 * r),
        plaster,
    );
}

/// Adds the right wall around a 9-pane glazed window opening, four glazing
/// bars, an emissive sky panel, and a translucent glass pane.
fn add_window_wall_and_glazing(s: &mut Scene, slab: MeshId, plaster: Material) {
    let frame = Material::pbr([0.9, 0.89, 0.86], 0.5, 0.0);
    let (r, h, wall) = (ROOM_HALF_WIDTH, ROOM_HEIGHT, WALL_THICKNESS);
    let (y0, y1, z0, z1) = (0.8, 2.0, -0.7, 0.7);
    let wall_seg = |s: &mut Scene, ya: f64, yb: f64, za: f64, zb: f64| {
        let centre = Vec3::new(r, 0.5 * (ya + yb), 0.5 * (za + zb));
        add_block(s, slab, centre, Vec3::new(wall, yb - ya, zb - za), plaster);
    };
    wall_seg(s, 0.0, y0, -r - 0.2, r + 0.2);
    wall_seg(s, y1, h + 0.04, -r - 0.2, r + 0.2);
    wall_seg(s, y0, y1, -r - 0.2, z0);
    wall_seg(s, y0, y1, z1, r + 0.2);

    let bar = 0.05;
    for k in [1.0, 2.0] {
        let z = z0 + (z1 - z0) * k / 3.0;
        add_block(
            s,
            slab,
            Vec3::new(r, 0.5 * (y0 + y1), z),
            Vec3::new(0.06, y1 - y0, bar),
            frame,
        );
        let y = y0 + (y1 - y0) * k / 3.0;
        add_block(
            s,
            slab,
            Vec3::new(r, y, 0.0),
            Vec3::new(0.06, bar, z1 - z0),
            frame,
        );
    }

    // Glowing sky panel and translucent window pane: neither casts shadows.
    add_block(
        s,
        slab,
        Vec3::new(r + 1.4, 1.4, 0.0),
        Vec3::new(0.02, 3.0, 4.0),
        Material::emissive([0.85, 0.92, 1.0], 0.1, 350.0),
    );
    add_block(
        s,
        slab,
        Vec3::new(r - 0.04, 0.5 * (y0 + y1), 0.0),
        Vec3::new(0.01, y1 - y0, z1 - z0),
        Material::pbr([0.92, 0.96, 1.0], 0.08, 0.0).with_alpha(0.35),
    );
}

/// Adds the wooden chair under the hanging bulb (seat, four legs, two posts,
/// and two back slats).
fn add_chair(s: &mut Scene, slab: MeshId) {
    let wood = Material::pbr([0.42, 0.26, 0.14], 0.5, 0.0);
    let seat_top = 0.47;
    let t = 0.04;
    let chair_at = Vec3::new(0.45, 0.0, 0.2);

    add_block(
        s,
        slab,
        chair_at + Vec3::new(0.0, seat_top - 0.5 * t, 0.0),
        Vec3::new(0.46, t, 0.46),
        wood,
    );
    for (x, z) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
        let h = seat_top - t;
        add_block(
            s,
            slab,
            chair_at + Vec3::new(x * 0.2, 0.5 * h, z * 0.2),
            Vec3::new(t, h, t),
            wood,
        );
    }
    for x in [-0.2, 0.2] {
        add_block(
            s,
            slab,
            chair_at + Vec3::new(x, seat_top + 0.25, -0.2),
            Vec3::new(t, 0.5, t),
            wood,
        );
    }
    for y in [0.2, 0.42] {
        add_block(
            s,
            slab,
            chair_at + Vec3::new(0.0, seat_top + y, -0.2),
            Vec3::new(0.44, 0.05, 0.025),
            wood,
        );
    }
}

/// Adds the open iron lattice cube around the second bare bulb (12 edges, 12
/// face-middle bars, and a ceiling suspension rod).
fn add_lattice_cube(s: &mut Scene, slab: MeshId) {
    let iron = Material::pbr([0.22, 0.22, 0.24], 0.6, 0.85);
    let lattice_at = Vec3::new(-1.05, 1.4, -0.55);
    let side = 0.7;
    let bar = 0.03;
    let half = 0.5 * side;
    for axis in 0..3 {
        for (u, v) in [
            (-half, -half),
            (-half, half),
            (half, -half),
            (half, half),
            (0.0, -half),
            (0.0, half),
            (-half, 0.0),
            (half, 0.0),
        ] {
            let (offset, extent) = match axis {
                0 => (Vec3::new(0.0, u, v), Vec3::new(side + bar, bar, bar)),
                1 => (Vec3::new(u, 0.0, v), Vec3::new(bar, side + bar, bar)),
                _ => (Vec3::new(u, v, 0.0), Vec3::new(bar, bar, side + bar)),
            };
            add_block(s, slab, lattice_at + offset, extent, iron);
        }
    }
    let top = lattice_at.y + half;
    add_block(
        s,
        slab,
        Vec3::new(lattice_at.x, 0.5 * (top + ROOM_HEIGHT), lattice_at.z),
        Vec3::new(0.02, ROOM_HEIGHT - top, 0.02),
        iron,
    );
}

/// Adds four shadow-casting lights filling all `MAX_SHADOWS` slots: a low sun
/// through the window, a ceiling spotlight aimed at the chair, a hanging bulb
/// over the chair, and a bare bulb inside the iron lattice cube.
fn add_four_shadow_lights(s: &mut Scene, bulb_mesh: MeshId, sizes: [f64; MAX_SHADOWS]) {
    let chair_bulb = Vec3::new(0.45, 1.7, 0.25);
    let lattice_bulb = Vec3::new(-1.05, 1.4, -0.55);
    let glass = Material::emissive([1.0, 0.84, 0.6], 0.15, 25.0);
    s.add_node(bulb_mesh, Mat4::translation(chair_bulb), glass);
    s.add_node(bulb_mesh, Mat4::translation(lattice_bulb), glass);

    s.lights.push(LightSource::Sun {
        direction: Vec3::new(0.78, 0.58, 0.23).normalize().unwrap_or(Vec3::Y),
        lux: 60_000.0,
        color: [1.0, 0.97, 0.92],
    });
    s.lights.push(LightSource::Spot {
        position: Vec3::new(-0.35, 2.55, 1.25),
        direction: Vec3::new(0.42, -0.82, -0.39)
            .normalize()
            .unwrap_or(-Vec3::Y),
        lumens: 1500.0,
        inner: 0.28,
        outer: 0.55,
        range: 12.0,
        color: [1.0, 0.93, 0.82],
    });
    s.lights.push(LightSource::Point {
        position: chair_bulb,
        lumens: 800.0,
        range: f64::INFINITY,
        color: [1.0, 0.82, 0.58],
    });
    s.lights.push(LightSource::Point {
        position: lattice_bulb,
        lumens: 1200.0,
        range: f64::INFINITY,
        color: [1.0, 0.85, 0.62],
    });

    for (light, size) in sizes.into_iter().enumerate() {
        s.shadows.push(Shadow { light, size });
    }
}

/// Builds the four-light soft-shadow room combining all three shadow scenarios
/// (sunlit window grid, chair under spotlight and hanging bulb, and bare bulb
/// inside a lattice cube) across all `MAX_SHADOWS` shadow slots.
pub fn four_light_shadow_scene(sizes: [f64; MAX_SHADOWS]) -> Scene {
    let mut s = Scene::new();
    s.ambient_lux = 12.0;
    s.ev100 = 8.0;
    s.post = Post::filmic();

    let slab = s.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0)));
    let bulb_mesh = s.add_mesh(Mesh::sphere(0.035, 12, 18));
    let plaster = Material::pbr([0.82, 0.8, 0.76], 0.9, 0.0);

    add_room_shell(&mut s, slab, plaster);
    add_window_wall_and_glazing(&mut s, slab, plaster);
    add_chair(&mut s, slab);
    add_lattice_cube(&mut s, slab);
    add_four_shadow_lights(&mut s, bulb_mesh, sizes);
    s
}
