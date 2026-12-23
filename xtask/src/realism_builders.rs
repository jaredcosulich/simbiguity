//! Canonical and flagship 3D demo builders plus headless browser capture
//! specifications (`route`, `hash`, settle/stability frame counts).

use std::path::Path;

use repo_rules::readme_demos::load_3d_demos;
use simbiguity_circuits_view::CircuitView;
use simbiguity_fireflies_wasm::{MeadowScene, PresetKind as FireflyPreset};
use simbiguity_house_wasm::house::HouseView;
use simbiguity_lightning_wasm::scene::LightningRender;
use simbiguity_lightning_wasm::scenes::{LightningScene, SceneKind as LightningKind};
use simbiguity_locomotion::Species as LocomotionSpecies;
use simbiguity_locomotion_wasm::PaddockView;
use simbiguity_math::{Mat4, Vec3};
use simbiguity_optics::caustic_irradiance_grid_rgb;
use simbiguity_optics_wasm::CausticsView;
use simbiguity_physics::constraints::Ground;
use simbiguity_physics::{RigidBody, Shape, World};
use simbiguity_physics_view::PhysicsView;
use simbiguity_plants_wasm::{ForestPreset, ForestView};
use simbiguity_quakes_wasm::QuakesView3d;
use simbiguity_render::camera::Camera;
use simbiguity_render::scene::Scene;
use simbiguity_render::{FirstPersonCamera, Heightfield, OrbitCamera, ProceduralTerrain};
use simbiguity_render_wasm::camera::{CameraView, Dials};
use simbiguity_render_wasm::flagship::FlagshipView;
use simbiguity_render_wasm::flagship_scene::{FlagshipPreset, FlagshipViewMode, DEFAULT_SEED};
use simbiguity_render_wasm::gallery::GalleryView;
use simbiguity_render_wasm::gallery_scene::Mode as GalleryMode;
use simbiguity_render_wasm::indirect::{IndirectView, Shot, FLAG_ALL};
use simbiguity_render_wasm::landscape_scene::{
    build_landscape_scene, ActiveHeightfield, WorldKind as LandscapeWorldKind,
};
use simbiguity_render_wasm::materials::MaterialsView;
use simbiguity_render_wasm::shadows::ShadowsView;
use simbiguity_render_wasm::shadows_scene::Room;
use simbiguity_render_wasm::world::{WorldPlace, WorldView};
use simbiguity_walk_wasm::view::WalkView;
use simbiguity_waves_wasm::ocean_scene::OceanWorld;
use simbiguity_weather_wasm::cloud_scene::CloudSceneView;

/// Camera wrapper unifying orbit and first-person canonical 3D demos.
pub enum DemoCamera {
    Orbit(OrbitCamera),
    FirstPerson(FirstPersonCamera),
}

impl Camera for DemoCamera {
    fn view_projection(&self, aspect: f64) -> Mat4 {
        match self {
            DemoCamera::Orbit(c) => c.view_projection(aspect),
            DemoCamera::FirstPerson(c) => c.view_projection(aspect),
        }
    }
    fn eye(&self) -> Vec3 {
        match self {
            DemoCamera::Orbit(c) => c.eye(),
            DemoCamera::FirstPerson(c) => c.eye(),
        }
    }
    fn fov_y(&self) -> f64 {
        match self {
            DemoCamera::Orbit(c) => c.fov_y(),
            DemoCamera::FirstPerson(c) => c.fov_y(),
        }
    }
}

/// One canonical 3D demo built natively for realism evaluation.
pub struct CanonicalDemo {
    pub slug: &'static str,
    pub title: &'static str,
    pub scene: Scene,
    pub camera: DemoCamera,
}

/// Headless browser and reference capture specification for one 3D demo,
/// derived from `site/demos/<slug>/demo.toml`'s `[realism]` table.
#[derive(Debug, Clone, PartialEq)]
pub struct DemoCaptureSpec {
    pub slug: String,
    pub title: String,
    pub route: String,
    pub pose: String,
    pub hash: String,
    pub seed: u64,
    pub time: f64,
    pub settle_frames: u32,
    pub stability_frames: u32,
}

/// Every photorealistic flagship demo featured on the landing page plus the
/// outdoor volumetric/nocturnal showcase demos (`fireflies`, `clouds`).
pub const FLAGSHIP_DEMO_SLUGS: &[&str] = &[
    "flagship-room",
    "sea",
    "landscape",
    "lightning",
    "caustics",
    "forest",
    "house",
    "materials",
    "fireflies",
    "clouds",
];

/// Ordered list of canonical 3D demos scored in the status report and floor gate.
pub const CANONICAL_DEMO_SLUGS: &[&str] = &[
    "flagship-room",
    "walk",
    "house",
    "materials",
    "shadows",
    "indirect",
    "camera",
    "circuit-3d",
    "physics",
    "fireflies",
    "quakes",
    "gaits",
    "forest",
    "sea",
    "landscape",
    "clouds",
    "caustics",
    "lightning",
];

/// Derives the ordered list of every 3D demo capture spec from
/// `site/demos/*/demo.toml` (`[realism] view_3d = true`).
pub fn derived_3d_demos(root: &Path) -> Result<Vec<DemoCaptureSpec>, String> {
    let demos = load_3d_demos(root)?;
    let mut specs = Vec::with_capacity(demos.len());
    for demo in demos {
        let Some(realism) = demo.realism else {
            continue;
        };
        specs.push(DemoCaptureSpec {
            route: format!("demos/{}/", demo.slug),
            title: demo.manifest_title.unwrap_or(demo.title),
            slug: demo.slug,
            pose: realism.pose,
            hash: realism.hash,
            seed: realism.seed,
            time: realism.time,
            settle_frames: realism.settle_frames,
            stability_frames: realism.stability_frames,
        });
    }
    Ok(specs)
}

/// Loads one 3D demo's capture spec from `site/demos/<slug>/demo.toml` under
/// `root` (supporting `"gallery"` as an alias for `"material-library"`).
pub fn demo_capture_spec_from_manifest(
    root: &Path,
    slug: &str,
) -> Result<Option<DemoCaptureSpec>, String> {
    let canonical = if slug == "gallery" {
        "material-library"
    } else {
        slug
    };
    Ok(derived_3d_demos(root)?
        .into_iter()
        .find(|s| s.slug == canonical))
}

/// Returns the deterministic capture spec for `slug` derived from
/// `site/demos/<slug>/demo.toml` under the workspace root.
pub fn demo_capture_spec(slug: &str) -> Option<DemoCaptureSpec> {
    let root = crate::paths::repo_root();
    demo_capture_spec_from_manifest(&root, slug).ok().flatten()
}

pub(crate) fn build_physics_demo() -> CanonicalDemo {
    let mut world = World::new();
    world.ground = Some(Ground {
        y: 0.0,
        restitution: 0.5,
        friction: 0.6,
    });
    if let Ok(mut body) = RigidBody::new(
        1.0,
        Shape::Box {
            half_extents: Vec3::new(0.4, 0.4, 0.4),
        },
        Vec3::new(0.0, 0.4, 0.0),
    ) {
        body.restitution = 0.2;
        world.bodies.push(body);
    }
    let mut view = PhysicsView::new();
    view.camera = OrbitCamera {
        target: Vec3::new(0.0, 0.4, 0.0),
        yaw: 35f64.to_radians(),
        pitch: 22f64.to_radians(),
        distance: 3.2,
        ..OrbitCamera::default()
    };
    view.update(&world);
    CanonicalDemo {
        slug: "physics",
        title: "Physics Engine",
        scene: view.scene,
        camera: DemoCamera::Orbit(view.camera),
    }
}

fn build_sea_demo() -> Option<CanonicalDemo> {
    let mut world = OceanWorld::new(9.0, 80.0, 250_000.0, 18.85, 42).ok()?;
    world.step(4.5);
    Some(CanonicalDemo {
        slug: "sea",
        title: "Open Sea and Lakes",
        scene: world.scene().clone(),
        camera: DemoCamera::Orbit(world.camera()),
    })
}

fn build_landscape_demo() -> CanonicalDemo {
    let hf = ActiveHeightfield::Hills(ProceduralTerrain::default());
    let (mut scene, _lighting) = build_landscape_scene(&hf, LandscapeWorldKind::Hills, 17.75, 2.0);
    let ground_y = hf.height_at(0.0, 0.0);
    if let Some(t) = scene.terrain.as_mut() {
        t.clipmap.update(0.0, 0.0, &hf);
    }
    let camera = FirstPersonCamera {
        position: Vec3::new(0.0, ground_y + 1.65, 0.0),
        yaw: 0.0,
        pitch: -0.08,
        fov_y: 62f64.to_radians(),
        near: 0.35,
        far: 9_000.0,
        ..FirstPersonCamera::default()
    };
    CanonicalDemo {
        slug: "landscape",
        title: "Outdoor Worlds to the Horizon",
        scene,
        camera: DemoCamera::FirstPerson(camera),
    }
}

fn build_world_demo() -> CanonicalDemo {
    let mut view = WorldView::new(1, 12.0);
    let _ = view.stream_step(f64::INFINITY);
    view.set_place(WorldPlace::LookBack);
    let _ = view.encode(320, 200);
    CanonicalDemo {
        slug: "world",
        title: "One Walkable World",
        scene: view.scene,
        camera: DemoCamera::FirstPerson(view.camera),
    }
}

fn build_clouds_demo() -> Option<CanonicalDemo> {
    let v = CloudSceneView::new().ok()?;
    Some(CanonicalDemo {
        slug: "clouds",
        title: "Volumetric Clouds & Valley Fog",
        scene: v.scene,
        camera: DemoCamera::Orbit(v.camera),
    })
}

fn build_caustics_demo() -> Option<CanonicalDemo> {
    let (nx, ny, span, depth) = (32usize, 32usize, 1.9, 1.0);
    let cell = span / nx as f64;
    let mut heights = vec![0.0; nx * ny];
    for j in 0..ny {
        for i in 0..nx {
            let x = (i as f64 + 0.5) * cell - span * 0.5;
            let z = (j as f64 + 0.5) * cell - span * 0.5;
            let r = (x * x + z * z).sqrt();
            heights[j * nx + i] =
                0.014 * (r * 14.0).cos() * (-r * 1.4).exp() + 0.006 * (x * 8.0 + z * 6.0).sin();
        }
    }
    let alt = 75.0_f64.to_radians();
    let az = 28.0_f64.to_radians();
    let sun_dir = Vec3::new(alt.cos() * az.sin(), alt.sin(), alt.cos() * az.cos());
    let spectral = caustic_irradiance_grid_rgb(
        &heights,
        nx,
        ny,
        cell,
        sun_dir,
        depth,
        [1.331, 1.334, 1.338],
    )
    .ok()?;
    let mut view = CausticsView::new(nx, ny, span);
    view.update_from_caustics(&heights, nx, ny, cell, &spectral, 75.0, 28.0, depth, 1.0);
    Some(CanonicalDemo {
        slug: "caustics",
        title: "Pool Floor Caustics",
        scene: view.scene().clone(),
        camera: DemoCamera::Orbit(view.camera()),
    })
}

fn build_lightning_demo() -> Option<CanonicalDemo> {
    let ls = LightningScene::build(LightningKind::Storm, 2.0, 42, 12.0, 45.0, 1029.0).ok()?;
    let lr = LightningRender::build(&ls, false, false).ok()?;
    Some(CanonicalDemo {
        slug: "lightning",
        title: "Night Lightning Storm",
        scene: lr.scene,
        camera: DemoCamera::Orbit(lr.camera),
    })
}

fn build_interior_demo(slug: &str) -> Option<CanonicalDemo> {
    match slug {
        "flagship-room" => {
            let v = FlagshipView::new(FlagshipPreset::Noon, FlagshipViewMode::Room, DEFAULT_SEED);
            Some(CanonicalDemo {
                slug: "flagship-room",
                title: "Flagship Period Room",
                scene: v.room.scene,
                camera: DemoCamera::FirstPerson(v.camera),
            })
        }
        "walk" => {
            let v = WalkView::new().ok()?;
            Some(CanonicalDemo {
                slug: "walk",
                title: "Walkable worlds",
                scene: v.scene().clone(),
                camera: DemoCamera::FirstPerson(v.camera()),
            })
        }
        "house" => {
            let v = HouseView::new();
            Some(CanonicalDemo {
                slug: "house",
                title: "Walk Through a House",
                scene: v.scene,
                camera: DemoCamera::FirstPerson(v.player),
            })
        }
        "materials" => {
            let v = MaterialsView::new(1.5, 1);
            Some(CanonicalDemo {
                slug: "materials",
                title: "Materials and Light",
                scene: v.scene,
                camera: DemoCamera::Orbit(v.camera),
            })
        }
        "shadows" => {
            let v = ShadowsView::new(Room::Bulb, 1);
            Some(CanonicalDemo {
                slug: "shadows",
                title: "Soft shadows",
                scene: v.scene,
                camera: DemoCamera::Orbit(v.camera),
            })
        }
        "indirect" => {
            let v = IndirectView::new(Shot::Foyer, FLAG_ALL);
            Some(CanonicalDemo {
                slug: "indirect",
                title: "Indirect light",
                scene: v.foyer.scene,
                camera: DemoCamera::Orbit(v.camera),
            })
        }
        "camera" => {
            let dials = Dials {
                aperture: 2.8,
                shutter: 1.0 / 30.0,
                iso: 200.0,
            };
            let v = CameraView::new(dials, false, true);
            Some(CanonicalDemo {
                slug: "camera",
                title: "A camera in a dark room",
                scene: v.scene,
                camera: DemoCamera::Orbit(v.camera),
            })
        }
        "circuit-3d" => {
            let mut v = CircuitView::new(12.0, true);
            v.seek(0.5);
            let _ = v.encode(64, 40);
            Some(CanonicalDemo {
                slug: "circuit-3d",
                title: "Circuit in 3D",
                scene: v.scene().clone(),
                camera: DemoCamera::Orbit(v.camera),
            })
        }
        "gallery" | "material-library" => {
            let v = GalleryView::new(GalleryMode::Gallery, 1, 64).ok()?;
            Some(CanonicalDemo {
                slug: if slug == "gallery" {
                    "gallery"
                } else {
                    "material-library"
                },
                title: "Material Library",
                scene: v.gallery.scene,
                camera: DemoCamera::Orbit(v.camera),
            })
        }
        _ => None,
    }
}

fn build_outdoor_demo(slug: &str) -> Option<CanonicalDemo> {
    match slug {
        "physics" => Some(build_physics_demo()),
        "fireflies" => {
            let mut v = MeadowScene::new(FireflyPreset::Dusk, 0).ok()?;
            let _ = v.advance(40.2);
            v.set_eye_level(true);
            Some(CanonicalDemo {
                slug: "fireflies",
                title: "Firefly Meadow at Night",
                scene: v.scene,
                camera: DemoCamera::FirstPerson(v.eye_cam),
            })
        }
        "quakes" => {
            let mut v = QuakesView3d::new();
            v.configure_for_scene(4);
            Some(CanonicalDemo {
                slug: "quakes",
                title: "3D Earthquakes & Building Resonance",
                scene: v.scene,
                camera: DemoCamera::Orbit(v.camera),
            })
        }
        "gaits" => {
            let mut v = PaddockView::new(LocomotionSpecies::Horse, 0, 42).ok()?;
            let _ = v.set_speed(3.8);
            v.advance(2.6);
            Some(CanonicalDemo {
                slug: "gaits",
                title: "3D Walking & Running Animals",
                scene: v.scene,
                camera: DemoCamera::Orbit(v.camera),
            })
        }
        "forest" => {
            let mut v = ForestView::new(ForestPreset::StormGap, 42).ok()?;
            v.set_year(260);
            let _ = v.set_sun_hour_3d(16.5);
            let _ = v.set_season_3d(185.0, 21.0);
            let _ = v.encode_3d(320, 200);
            let sc = v.scene_3d()?;
            Some(CanonicalDemo {
                slug: "forest",
                title: "3D Forest Succession & Gap Dynamics",
                scene: sc.scene.clone(),
                camera: DemoCamera::Orbit(sc.camera),
            })
        }
        "sea" => build_sea_demo(),
        "landscape" => Some(build_landscape_demo()),
        "world" => Some(build_world_demo()),
        "clouds" => build_clouds_demo(),
        "caustics" => build_caustics_demo(),
        "lightning" => build_lightning_demo(),
        _ => None,
    }
}

/// Builds a canonical 3D demo scene by slug, or `None` if unknown.
pub fn build_demo(slug: &str) -> Option<CanonicalDemo> {
    build_interior_demo(slug)
        .or_else(|| build_outdoor_demo(slug))
        .or_else(|| crate::realism_builders_extended::build_extended_demo(slug))
}
