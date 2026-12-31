//! Scene builder and stepping helpers for the 1440p indirect-light (probes +
//! GTAO + SSR) performance budget integration test.

mod verify;

use simbiguity_geometry::Aabb;
use simbiguity_math::{float, Mat4, Vec3};
use simbiguity_render::{
    GiScene, LightSource, Material, Mesh, MeshId, OrbitCamera, Post, ProbeGrid, ProbeSettings,
    Probes, Scene, ScreenGi, Shading,
};

pub use verify::{assert_ceiling_dimmed, assert_ceiling_red_tint, assert_valid_1440p_gi_frame};

pub const WIDTH: u32 = 2560;
pub const HEIGHT: u32 = 1440;
pub const PROBE_COUNTS: [usize; 3] = [6, 3, 6];
pub const PROBE_RAYS: usize = 48;
pub const RAYS_PER_FRAME: usize = PROBE_COUNTS[0] * PROBE_COUNTS[1] * PROBE_COUNTS[2] * PROBE_RAYS;

const STEP_S: f64 = 1.0 / 60.0;
const FILAMENT_TAU: f64 = 0.08;
const WARM_STEPS: usize = 24;
const PROBE_INSET: f64 = 0.08;
const CHANDELIER_INDEX: usize = 0;
const CHANDELIER_LUMENS: f64 = 3000.0;
const HALL_LAMP_LUMENS: f64 = 1500.0;
const MOON_LUX: f64 = 3.0;
const NIGHT_SKY: [f64; 3] = [0.004, 0.006, 0.012];

const INTERIOR: Aabb = Aabb {
    min: Vec3::new(0.0, 0.0, -10.0),
    max: Vec3::new(6.0, 3.0, 0.0),
};

const CHANDELIER_AT: Vec3 = Vec3::new(3.0, 2.45, -3.0);
const HALL_LAMP_AT: Vec3 = Vec3::new(3.0, 2.6, -8.4);

/// Foyer + Hall enclosure geometry, matching the indirect-light demo's
/// 6 m × 3.2 m × 6 m room, doorway, window, lamplit hall, and furniture.
/// Material indices: 0 floor, 1 plaster, 2 wallpaper, 3 skirting, 4 hall, 5 oak, 6 brass.
const FOYER_SLABS: &[([f32; 3], [f32; 3], u8)] = &[
    // Floor and ceiling.
    ([0.0, -0.1, -6.0], [6.0, 0.0, 0.0], 0),
    ([0.0, 3.2, -6.0], [6.0, 3.3, 0.0], 1),
    // South and west walls.
    ([-0.15, 0.0, 0.0], [6.15, 3.2, 0.15], 2),
    ([-0.15, 0.0, -6.15], [0.0, 3.2, 0.0], 2),
    // North wall around the doorway.
    ([-0.15, 0.0, -6.15], [2.4, 3.2, -6.0], 2),
    ([3.6, 0.0, -6.15], [6.15, 3.2, -6.0], 2),
    ([2.4, 2.4, -6.15], [3.6, 3.2, -6.0], 2),
    // East wall around the window.
    ([6.0, 0.0, -6.15], [6.15, 3.2, -3.8], 2),
    ([6.0, 0.0, -2.2], [6.15, 3.2, 0.0], 2),
    ([6.0, 0.0, -3.8], [6.15, 0.9, -2.2], 2),
    ([6.0, 2.5, -3.8], [6.15, 3.2, -2.2], 2),
    // Skirting boards.
    ([0.0, 0.0, -0.02], [6.0, 0.14, 0.0], 3),
    ([0.0, 0.0, -6.0], [0.02, 0.14, 0.0], 3),
    // Hall floor, ceiling, walls, end, and ceiling gap filler.
    ([1.8, -0.1, -10.0], [4.2, 0.0, -6.15], 0),
    ([1.8, 3.0, -10.0], [4.2, 3.1, -6.15], 1),
    ([1.65, 0.0, -10.0], [1.8, 3.0, -6.15], 4),
    ([4.2, 0.0, -10.0], [4.35, 3.0, -6.15], 4),
    ([1.65, 0.0, -10.15], [4.35, 3.0, -10.0], 4),
    ([1.8, 3.0, -6.15], [4.2, 3.2, -6.0], 2),
    // Console table, legs, bench, umbrella stand.
    ([0.05, 0.82, -3.6], [0.5, 0.86, -2.2], 5),
    ([0.1, 0.0, -3.52], [0.14, 0.82, -3.48], 5),
    ([0.42, 0.0, -3.52], [0.46, 0.82, -3.48], 5),
    ([0.1, 0.0, -2.3], [0.14, 0.82, -2.26], 5),
    ([0.42, 0.0, -2.3], [0.46, 0.82, -2.26], 5),
    ([5.4, 0.0, -3.7], [5.9, 0.45, -2.3], 5),
    ([1.7, 0.0, -5.75], [1.95, 0.6, -5.5], 6),
];

/// Self-contained Foyer + Hall scene paired with its ray-tracing `GiScene` and
/// live filament dimming state for 1440p GI frame-cost testing.
pub struct GiRoom {
    pub scene: Scene,
    pub gi: GiScene,
    pub chandelier_on: bool,
    pub glow: f64,
}

fn add_slab(scene: &mut Scene, cube: MeshId, min: Vec3, max: Vec3, mat: Material) {
    let centre = (min + max) * 0.5;
    let size = max - min;
    scene.add_node(cube, Mat4::translation(centre) * Mat4::scale(size), mat);
}

fn build_foyer_probes() -> Probes {
    let size = INTERIOR.size();
    let inset = Vec3::new(PROBE_INSET, PROBE_INSET, PROBE_INSET);
    let span = size - inset * 2.0;
    let grid = ProbeGrid {
        origin: INTERIOR.min + inset,
        spacing: Vec3::new(
            span.x / (PROBE_COUNTS[0] - 1) as f64,
            span.y / (PROBE_COUNTS[1] - 1) as f64,
            span.z / (PROBE_COUNTS[2] - 1) as f64,
        ),
        counts: PROBE_COUNTS,
    };
    let settings = ProbeSettings {
        rays_per_probe: PROBE_RAYS,
        rays_per_frame: RAYS_PER_FRAME,
        hysteresis: 0.8,
        max_distance: 16.0,
        normal_bias: 0.2,
        ..ProbeSettings::default()
    };
    Probes::new(grid, settings)
}

/// Returns the seven PBR materials shared across the Foyer and Hall geometry:
/// 0 polished walnut floor, 1 white plaster ceiling, 2 red wallpaper, 3 skirting,
/// 4 hall cream paint, 5 oak furniture, 6 brass.
fn foyer_materials() -> [Material; 7] {
    [
        Material::pbr([0.09, 0.06, 0.04], 0.12, 0.0),
        Material::pbr([0.82, 0.80, 0.76], 0.90, 0.0),
        Material::pbr([0.64, 0.08, 0.07], 0.85, 0.0),
        Material::pbr([0.78, 0.76, 0.72], 0.50, 0.0),
        Material::pbr([0.82, 0.77, 0.68], 0.85, 0.0),
        Material::pbr([0.16, 0.10, 0.06], 0.40, 0.0),
        Material::pbr([0.88, 0.68, 0.28], 0.25, 1.0),
    ]
}

/// Populates the Foyer + Hall enclosure slabs, furniture, and brass console
/// spheres into `scene`.
fn add_foyer_geometry(scene: &mut Scene, cube: MeshId, ball: MeshId, mats: &[Material; 7]) {
    for &(min, max, m) in FOYER_SLABS {
        add_slab(
            scene,
            cube,
            Vec3::new(f64::from(min[0]), f64::from(min[1]), f64::from(min[2])),
            Vec3::new(f64::from(max[0]), f64::from(max[1]), f64::from(max[2])),
            mats[usize::from(m)],
        );
    }
    let brass = mats[6];
    for dz in [0.35, 0.7, 1.05] {
        scene.add_node(
            ball,
            Mat4::translation(Vec3::new(0.28, 0.95, -3.6 + dz)),
            brass,
        );
    }
}

/// Adds the chandelier stem, cross arms, and six emissive candle bulbs.
fn add_chandelier_fixture(scene: &mut Scene, cube: MeshId, bulb: MeshId, brass: Material) {
    let c = CHANDELIER_AT;
    for (min, max) in [
        (
            Vec3::new(c.x - 0.015, c.y + 0.12, c.z - 0.015),
            Vec3::new(c.x + 0.015, 3.2, c.z + 0.015),
        ),
        (
            Vec3::new(c.x - 0.45, c.y + 0.10, c.z - 0.02),
            Vec3::new(c.x + 0.45, c.y + 0.12, c.z + 0.02),
        ),
        (
            Vec3::new(c.x - 0.02, c.y + 0.10, c.z - 0.45),
            Vec3::new(c.x + 0.02, c.y + 0.12, c.z + 0.45),
        ),
    ] {
        add_slab(scene, cube, min, max, brass);
    }
    let mut bulb_mat = Material::pbr([1.0, 0.82, 0.55], 1.0, 0.0);
    bulb_mat.shading = Shading::Unlit;
    for k in 0..6 {
        let a = k as f64 * core::f64::consts::PI / 3.0;
        let (sa, ca) = float::sin_cos(a);
        let p = c + Vec3::new(0.42 * ca, 0.16, 0.42 * sa);
        scene.add_node(bulb, Mat4::translation(p), bulb_mat);
    }
}

/// Attaches the Foyer chandelier point light, hall lamp point light, and
/// moonlight directional light to `scene`.
fn add_foyer_lights(scene: &mut Scene) {
    scene.lights.push(LightSource::Point {
        position: CHANDELIER_AT,
        lumens: CHANDELIER_LUMENS,
        range: f64::INFINITY,
        color: [1.0, 0.78, 0.52],
    });
    scene.lights.push(LightSource::Point {
        position: HALL_LAMP_AT,
        lumens: HALL_LAMP_LUMENS,
        range: f64::INFINITY,
        color: [1.0, 0.86, 0.66],
    });
    scene.lights.push(LightSource::Sun {
        direction: Vec3::new(0.82, 0.5, 0.28).normalize().unwrap_or(Vec3::Y),
        lux: MOON_LUX,
        color: [0.55, 0.68, 1.0],
    });
}

impl GiRoom {
    /// Builds the 108-probe Foyer scene with GTAO, SSR, and HDR filmic post
    /// enabled, then warms the probes so the ray cache is populated and bounce
    /// light has settled.
    pub fn new() -> Self {
        let mut scene = Scene::new();
        scene.ev100 = 4.0;
        scene.ambient_lux = 4.0;
        scene.clear = [0.0, 0.0, 0.0, 1.0];
        scene.post = Post::filmic();
        scene.screen_gi = ScreenGi::on();

        let cube = scene.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0)));
        let ball = scene.add_mesh(Mesh::sphere(0.09, 16, 24));
        let bulb = scene.add_mesh(Mesh::sphere(0.035, 6, 8));

        let mats = foyer_materials();
        add_foyer_geometry(&mut scene, cube, ball, &mats);
        add_chandelier_fixture(&mut scene, cube, bulb, mats[6]);
        add_foyer_lights(&mut scene);

        let mut gi = GiScene::from_scene(&scene);
        gi.sky = NIGHT_SKY;
        scene.probes = Some(build_foyer_probes());

        let mut room = Self {
            scene,
            gi,
            chandelier_on: true,
            glow: 1.0,
        };
        for _ in 0..WARM_STEPS {
            room.step_probes();
        }
        room
    }

    /// Switches the Foyer's chandelier on or off.
    pub fn set_chandelier(&mut self, on: bool) {
        self.chandelier_on = on;
    }

    /// Runs one fixed 1/60 s indirect-light step: updates the chandelier
    /// filament glow and light output, syncs `gi.lights`, and updates all 108
    /// irradiance probes (5,184 rays + octahedral atlas repack).
    pub fn step_probes(&mut self) -> usize {
        let target = if self.chandelier_on { 1.0 } else { 0.0 };
        self.glow += (target - self.glow) * (1.0 - float::exp(-STEP_S / FILAMENT_TAU));
        if let Some(LightSource::Point { lumens, .. }) = self.scene.lights.get_mut(CHANDELIER_INDEX)
        {
            *lumens = CHANDELIER_LUMENS * self.glow;
        }
        self.gi.lights.clone_from(&self.scene.lights);
        self.scene
            .probes
            .as_mut()
            .expect("Foyer probes attached")
            .update(&self.gi)
    }

    /// Samples the probe grid's diffuse irradiance on the white ceiling above
    /// the chandelier.
    pub fn ceiling_irradiance(&self) -> [f64; 3] {
        self.scene
            .probes
            .as_ref()
            .expect("Foyer probes attached")
            .irradiance(Vec3::new(3.0, 3.1, -3.0), -Vec3::Y)
    }
}

/// Default orbit camera inside the Foyer looking across the polished floor
/// toward the red walls, chandelier, and lit doorway.
pub fn default_gi_camera() -> OrbitCamera {
    OrbitCamera {
        target: Vec3::new(3.0, 1.5, -3.5),
        yaw: 0.15,
        pitch: 0.05,
        distance: 2.8,
        ..OrbitCamera::default()
    }
}
