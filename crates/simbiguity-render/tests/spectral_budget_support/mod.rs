//! Scene builder and frame-verification helpers for the 1440p eight-light
//! 8-band spectral shading performance budget integration test.

mod verify;

use simbiguity_colour::{lamplight_greens, Spectrum, PIGMENTS};
use simbiguity_math::{Mat4, Vec3};
use simbiguity_render::{
    LightSource, Material, Mesh, MeshId, NodeId, OrbitCamera, Post, Scene, MAX_LIGHTS,
};

pub use verify::{assert_metamer_split, assert_valid_1440p_spectral_frame};

pub const WIDTH: u32 = 2560;
pub const HEIGHT: u32 = 1440;
pub const PLAIN_WALL_COLOR: [f32; 3] = [0.56, 0.54, 0.50];

/// Handles to key nodes in the spectral studio scene for assertions.
pub struct SpectralStudio {
    pub scene: Scene,
    pub metamer_a: NodeId,
    pub metamer_b: NodeId,
    pub plain_wall: NodeId,
    pub spectral_surface_count: usize,
}

impl SpectralStudio {
    /// Maximum per-channel RGB albedo difference between the two metameric
    /// green swatches in their current spectrally shaded state.
    pub fn metamer_diff(&self) -> f32 {
        max_channel_diff(
            self.scene.node(self.metamer_a).material.color,
            self.scene.node(self.metamer_b).material.color,
        )
    }
}

/// Eight warm 2200 K lamplight spectra under which the metameric green pair
/// matches closely.
pub fn lamplight_spectra() -> [Spectrum; MAX_LIGHTS] {
    let lamp = Spectrum::blackbody(2200.0)
        .unwrap_or_else(|e| panic!("2200 K blackbody spectrum failed: {e:?}"));
    [lamp; MAX_LIGHTS]
}

/// Eight daylight-range studio spectra (D65 skylight plus 5800–7200 K fill
/// lamps) under which the metameric green pair splits cleanly apart.
pub fn daylight_spectra() -> [Spectrum; MAX_LIGHTS] {
    let d65 = Spectrum::d65();
    let bb = |k: f64| {
        Spectrum::blackbody(k).unwrap_or_else(|e| panic!("{k} K blackbody spectrum failed: {e:?}"))
    };
    [
        d65,
        d65,
        bb(6500.0),
        bb(6200.0),
        bb(6800.0),
        d65,
        bb(5800.0),
        bb(7200.0),
    ]
}

/// Applies `spectra` to all `MAX_LIGHTS` lights in `scene`.
pub fn apply_light_spectra(scene: &mut Scene, spectra: &[Spectrum; MAX_LIGHTS]) {
    for (idx, spec) in spectra.iter().enumerate() {
        scene.set_light_spectrum(idx, spec);
    }
}

/// Adds an axis-aligned box node centred at `centre` with extents `size`.
fn add_block(s: &mut Scene, slab: MeshId, centre: Vec3, size: Vec3, material: Material) -> NodeId {
    s.add_node(
        slab,
        Mat4::translation(centre) * Mat4::scale(size),
        material,
    )
}

/// Adds the plain-RGB studio enclosure (floor, walls, ceiling, swatch board)
/// and returns the back wall's `NodeId` so tests can confirm plain RGB nodes
/// stay untouched by spectral shading.
fn add_studio_shell(s: &mut Scene, slab: MeshId) -> NodeId {
    let floor = Material::pbr([0.34, 0.24, 0.16], 0.78, 0.0);
    let wall = Material::pbr(PLAIN_WALL_COLOR, 0.9, 0.0);
    let board = Material::pbr([0.15, 0.15, 0.15], 0.85, 0.0);
    let back_wall = add_block(
        s,
        slab,
        Vec3::new(0.0, 1.5, -2.24),
        Vec3::new(5.0, 3.0, 0.08),
        wall,
    );
    for (centre, size, mat) in [
        (Vec3::new(0.0, -0.04, 0.0), Vec3::new(5.0, 0.08, 5.0), floor),
        (Vec3::new(-2.44, 1.5, 0.0), Vec3::new(0.08, 3.0, 5.0), wall),
        (Vec3::new(0.0, 3.04, 0.0), Vec3::new(5.0, 0.08, 5.0), wall),
        (Vec3::new(0.0, 1.4, -2.14), Vec3::new(1.8, 1.1, 0.02), board),
    ] {
        add_block(s, slab, centre, size, mat);
    }
    back_wall
}

/// Mounts all 23 historical pigment swatches plus the metameric green pair on
/// the studio wall, registering each surface's measured reflectance spectrum.
fn add_spectral_swatches(s: &mut Scene, slab: MeshId) -> (NodeId, NodeId, usize) {
    let patch = 0.16;
    for (i, pigment) in PIGMENTS.iter().enumerate() {
        let (col, row) = ((i % 6) as f64, (i / 6) as f64);
        let x = -0.68 + col * (patch + 0.025);
        let y = 1.74 - row * (patch + 0.025);
        let node = add_block(
            s,
            slab,
            Vec3::new(x, y, -2.12),
            Vec3::new(patch, patch, 0.012),
            Material::pbr([0.5; 3], 0.85, 0.0),
        );
        s.set_surface_reflectance(node, &pigment.reflectance);
    }

    let pair = lamplight_greens()
        .unwrap_or_else(|e| panic!("lamplight_greens metamer pair failed: {e:?}"));
    let metamer_a = add_block(
        s,
        slab,
        Vec3::new(0.56, 1.56, -2.12),
        Vec3::new(0.24, 0.24, 0.015),
        Material::pbr([0.5; 3], 0.85, 0.0),
    );
    let metamer_b = add_block(
        s,
        slab,
        Vec3::new(0.56, 1.24, -2.12),
        Vec3::new(0.24, 0.24, 0.015),
        Material::pbr([0.5; 3], 0.85, 0.0),
    );
    s.set_surface_reflectance(metamer_a, &pair.original);
    s.set_surface_reflectance(metamer_b, &pair.copy);

    (metamer_a, metamer_b, PIGMENTS.len() + 2)
}

/// Adds `MAX_LIGHTS` (8) physical lights — one window skylight (`Sun`), five
/// studio lamps (`Point`), and two gallery accents (`Spot`) — and attaches
/// `spectra` to every light.
fn add_eight_spectral_lights(s: &mut Scene, spectra: &[Spectrum; MAX_LIGHTS]) {
    s.lights.push(LightSource::Sun {
        direction: Vec3::new(0.35, 0.65, 0.68).normalize().unwrap_or(Vec3::Y),
        lux: 320.0,
        color: [1.0; 3],
    });
    let point_positions = [
        Vec3::new(-1.2, 2.2, -1.0),
        Vec3::new(-0.4, 2.3, -0.9),
        Vec3::new(0.4, 2.3, -0.9),
        Vec3::new(1.2, 2.2, -1.0),
        Vec3::new(0.0, 1.8, -0.6),
    ];
    for pos in point_positions {
        s.lights.push(LightSource::Point {
            position: pos,
            lumens: 650.0,
            range: f64::INFINITY,
            color: [1.0; 3],
        });
    }
    let spot_targets = [
        (Vec3::new(-0.6, 2.5, -0.8), Vec3::new(-0.2, 1.4, -2.12)),
        (Vec3::new(0.9, 2.5, -0.8), Vec3::new(0.56, 1.4, -2.12)),
    ];
    for (pos, target) in spot_targets {
        s.lights.push(LightSource::Spot {
            position: pos,
            direction: (target - pos).normalize().unwrap_or(-Vec3::Z),
            lumens: 900.0,
            inner: 0.35,
            outer: 0.72,
            range: f64::INFINITY,
            color: [1.0; 3],
        });
    }
    assert_eq!(s.lights.len(), MAX_LIGHTS);
    apply_light_spectra(s, spectra);
}

/// Builds the 1440p spectral painter's studio with 23 historical pigment
/// swatches, the metameric green pair, a plain RGB room shell, and 8 spectral
/// lights.
pub fn spectral_studio_scene(spectra: &[Spectrum; MAX_LIGHTS]) -> SpectralStudio {
    let mut scene = Scene::new();
    scene.ambient_lux = 12.0;
    scene.post = Post::filmic();

    let slab = scene.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0)));
    let plain_wall = add_studio_shell(&mut scene, slab);
    let (metamer_a, metamer_b, spectral_surface_count) = add_spectral_swatches(&mut scene, slab);
    add_eight_spectral_lights(&mut scene, spectra);

    SpectralStudio {
        scene,
        metamer_a,
        metamer_b,
        plain_wall,
        spectral_surface_count,
    }
}

/// Default orbit camera framing the pigment swatch board and metameric pair.
pub fn default_spectral_camera() -> OrbitCamera {
    OrbitCamera {
        target: Vec3::new(0.0, 1.4, -1.7),
        yaw: 0.0,
        pitch: 0.06,
        distance: 2.9,
        ..OrbitCamera::default()
    }
}

/// Maximum per-channel difference between two RGB albedos.
fn max_channel_diff(a: [f32; 3], b: [f32; 3]) -> f32 {
    (0..3).map(|k| (a[k] - b[k]).abs()).fold(0.0f32, f32::max)
}
