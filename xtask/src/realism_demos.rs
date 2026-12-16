//! Canonical 3D demo builders, scoring orchestration, floor file parsing &
//! checking, status-report evaluation, and `xtask realism` / `check-realism`
//! CLI entry points.

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Path, PathBuf};

use simbiguity_circuits_view::CircuitView;
use simbiguity_fireflies_wasm::{MeadowScene, PresetKind as FireflyPreset};
use simbiguity_house_wasm::house::HouseView;
use simbiguity_locomotion::Species as LocomotionSpecies;
use simbiguity_locomotion_wasm::PaddockView;
use simbiguity_math::{Mat4, Vec3};
use simbiguity_physics::constraints::Ground;
use simbiguity_physics::{RigidBody, Shape, World};
use simbiguity_physics_view::PhysicsView;
use simbiguity_plants_wasm::{ForestPreset, ForestView};
use simbiguity_quakes_wasm::QuakesView3d;
use simbiguity_render::camera::Camera;
use simbiguity_render::scene::Scene;
use simbiguity_render::OrbitCamera;
use simbiguity_render_wasm::camera::{CameraView, Dials};
use simbiguity_render_wasm::flagship::FlagshipView;
use simbiguity_render_wasm::flagship_scene::{FlagshipPreset, FlagshipViewMode, DEFAULT_SEED};
use simbiguity_render_wasm::gallery::GalleryView;
use simbiguity_render_wasm::gallery_scene::Mode as GalleryMode;
use simbiguity_render_wasm::indirect::{IndirectView, Shot, FLAG_ALL};
use simbiguity_render_wasm::materials::MaterialsView;
use simbiguity_render_wasm::shadows::ShadowsView;
use simbiguity_render_wasm::shadows_scene::Room;
use simbiguity_walk_wasm::view::WalkView;

use crate::realism::{flip, DEFAULT_HEIGHT, DEFAULT_SAMPLES, DEFAULT_WIDTH};
use crate::realism_checks::{
    clipped_fraction, crushed_fraction, floating_objects, lights_without_shadow, luminance_stats,
    untextured_area_fraction,
};
use crate::realism_ground_truth::check_ground_truth_floor;
use crate::realism_image::{colorize_heatmap, RgbImage};
use crate::realism_render::{render_live, render_reference_cached, render_reference_with_seed};
use crate::report::RealismDemoReport;

/// All realism metrics measured for one 3D demo scenario.
#[derive(Debug, Clone, PartialEq)]
pub struct RealismScore {
    pub slug: String,
    pub title: String,
    pub flip_mean: f64,
    pub clipped: f64,
    pub crushed: f64,
    pub untextured: f64,
    pub lights_without_shadow: usize,
    pub floating_objects: usize,
    pub luminance_median: f64,
    pub luminance_in_range: bool,
    pub samples: u32,
    pub width: u32,
    pub height: u32,
}

/// Evaluates one `(Scene, Camera)` pair against the path-traced reference and
/// all plausibility checks, returning its score and the three rendered images
/// `(live, reference, heatmap)`.
#[allow(clippy::too_many_arguments)]
pub fn score_scene(
    slug: &str,
    title: &str,
    scene: &Scene,
    camera: &impl Camera,
    width: u32,
    height: u32,
    samples: u32,
    cache_dir: Option<&Path>,
) -> (RealismScore, RgbImage, RgbImage, RgbImage) {
    let (live, gbuf) = render_live(scene, camera, width, height);
    let reference = render_reference_cached(scene, camera, width, height, samples, cache_dir);
    let (flip_mean, heatmap_vals) = flip(&reference, &live);
    let heatmap = colorize_heatmap(&heatmap_vals, width, height);

    let clipped = clipped_fraction(&live);
    let crushed = crushed_fraction(&live);
    let untextured = untextured_area_fraction(scene, &gbuf);
    let unshadowed = lights_without_shadow(scene, camera, width, height);
    let floating = floating_objects(scene);
    let luma = luminance_stats(&live);

    let score = RealismScore {
        slug: slug.to_string(),
        title: title.to_string(),
        flip_mean,
        clipped,
        crushed,
        untextured,
        lights_without_shadow: unshadowed,
        floating_objects: floating,
        luminance_median: luma.median,
        luminance_in_range: luma.in_natural_range,
        samples,
        width,
        height,
    };

    (score, live, reference, heatmap)
}

/// Camera wrapper unifying orbit and first-person canonical 3D demos.
pub enum DemoCamera {
    Orbit(OrbitCamera),
    FirstPerson(simbiguity_render::FirstPersonCamera),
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

fn build_physics_demo() -> CanonicalDemo {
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

/// Builds a canonical 3D demo scene by slug, or `None` if unknown.
pub fn build_demo(slug: &str) -> Option<CanonicalDemo> {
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
        "physics" => Some(build_physics_demo()),
        "fireflies" => {
            let mut v = MeadowScene::new(FireflyPreset::Dusk, 0).ok()?;
            // Advance to the first unison flash crest at eye level under full moon.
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
        "gallery" | "material-library" => {
            let v = GalleryView::new(GalleryMode::Gallery, 1, 64).ok()?;
            Some(CanonicalDemo {
                slug: "gallery",
                title: "Material Library",
                scene: v.gallery.scene,
                camera: DemoCamera::Orbit(v.camera),
            })
        }
        _ => None,
    }
}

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
];

/// Parsed ceiling limits for one demo from `site/realism-floor.txt`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DemoFloor {
    pub max_flip: Option<f64>,
    pub max_delta_e: Option<f64>,
    pub max_clipped: Option<f64>,
    pub max_crushed: Option<f64>,
    pub max_untextured: Option<f64>,
    pub max_lights_without_shadow: Option<usize>,
    pub max_floating_objects: Option<usize>,
}

fn parse_f64_limit(val_str: &str, metric: &str, lineno: usize) -> Result<f64, String> {
    let parsed = val_str
        .parse::<f64>()
        .map_err(|_| format!("line {}: invalid {metric} limit `{val_str}`", lineno + 1))?;
    if !parsed.is_finite() || parsed < 0.0 {
        return Err(format!(
            "line {}: invalid {metric} limit `{val_str}`",
            lineno + 1
        ));
    }
    Ok(parsed)
}

fn parse_usize_limit(val_str: &str, metric: &str, lineno: usize) -> Result<usize, String> {
    val_str
        .parse::<usize>()
        .map_err(|_| format!("line {}: invalid {metric} limit `{val_str}`", lineno + 1))
}

/// Parses `site/realism-floor.txt` lines of the form `<demo> <metric> <limit>`.
///
/// Mirrors `xtask/src/bench.rs::parse_budget`: blank lines and `#` comments
/// are ignored; invalid numbers or unknown metric names return an error.
pub fn parse_floors(content: &str) -> Result<BTreeMap<String, DemoFloor>, String> {
    let mut map: BTreeMap<String, DemoFloor> = BTreeMap::new();
    for (lineno, raw) in content.lines().enumerate() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.len() != 3 {
            return Err(format!(
                "line {}: expected `<demo> <metric> <limit>`, got `{line}`",
                lineno + 1
            ));
        }
        let (demo, metric, val_str) = (parts[0], parts[1], parts[2]);
        let entry = map.entry(demo.to_string()).or_default();
        match metric {
            "flip" => entry.max_flip = Some(parse_f64_limit(val_str, metric, lineno)?),
            "deltaE" => entry.max_delta_e = Some(parse_f64_limit(val_str, metric, lineno)?),
            "clipped" => entry.max_clipped = Some(parse_f64_limit(val_str, metric, lineno)?),
            "crushed" => entry.max_crushed = Some(parse_f64_limit(val_str, metric, lineno)?),
            "untextured" => entry.max_untextured = Some(parse_f64_limit(val_str, metric, lineno)?),
            "lights_without_shadow" => {
                entry.max_lights_without_shadow = Some(parse_usize_limit(val_str, metric, lineno)?);
            }
            "floating_objects" => {
                entry.max_floating_objects = Some(parse_usize_limit(val_str, metric, lineno)?);
            }
            other => {
                return Err(format!(
                    "line {}: unknown realism metric `{other}`",
                    lineno + 1
                ));
            }
        }
    }
    Ok(map)
}

fn check_single_demo_floor(
    slug: &str,
    floor: &DemoFloor,
    score: &RealismScore,
    failures: &mut Vec<String>,
) {
    if let Some(limit) = floor.max_flip {
        if score.flip_mean > limit {
            failures.push(format!(
                "{slug}: FLIP {:.4} exceeds floor {:.4}",
                score.flip_mean, limit
            ));
        }
    }
    if let Some(limit) = floor.max_clipped {
        if score.clipped > limit {
            failures.push(format!(
                "{slug}: clipped {:.4} exceeds floor {:.4}",
                score.clipped, limit
            ));
        }
    }
    if let Some(limit) = floor.max_crushed {
        if score.crushed > limit {
            failures.push(format!(
                "{slug}: crushed {:.4} exceeds floor {:.4}",
                score.crushed, limit
            ));
        }
    }
    if let Some(limit) = floor.max_untextured {
        if score.untextured > limit {
            failures.push(format!(
                "{slug}: untextured {:.4} exceeds floor {:.4}",
                score.untextured, limit
            ));
        }
    }
    if let Some(limit) = floor.max_lights_without_shadow {
        if score.lights_without_shadow > limit {
            failures.push(format!(
                "{slug}: lights_without_shadow {} exceeds floor {}",
                score.lights_without_shadow, limit
            ));
        }
    }
    if let Some(limit) = floor.max_floating_objects {
        if score.floating_objects > limit {
            failures.push(format!(
                "{slug}: floating_objects {} exceeds floor {}",
                score.floating_objects, limit
            ));
        }
    }
}

/// Checks measured [`RealismScore`]s against parsed floors. Returns `Ok(())`
/// when every configured floor passes, or `Err` listing every failure.
pub fn check_floors(
    floors: &BTreeMap<String, DemoFloor>,
    scores: &[RealismScore],
) -> Result<(), String> {
    let by_slug: HashMap<&str, &RealismScore> =
        scores.iter().map(|s| (s.slug.as_str(), s)).collect();
    let mut failures = Vec::new();

    for (slug, floor) in floors {
        let Some(score) = by_slug.get(slug.as_str()) else {
            failures.push(format!("missing realism score for demo `{slug}`"));
            continue;
        };
        check_single_demo_floor(slug, floor, score, &mut failures);
    }

    if failures.is_empty() {
        Ok(())
    } else {
        Err(failures.join("\n"))
    }
}

struct DemoImages {
    live: Option<String>,
    reference: Option<String>,
    heatmap: Option<String>,
}

fn write_demo_images(
    dir: &Path,
    slug: &str,
    image_rel_prefix: &str,
    live: &RgbImage,
    reference: &RgbImage,
    heatmap: &RgbImage,
) -> Result<DemoImages, String> {
    let live_name = format!("{slug}-live.png");
    let ref_name = format!("{slug}-ref.png");
    let flip_name = format!("{slug}-flip.png");
    fs::write(dir.join(&live_name), live.encode_png())
        .map_err(|e| format!("writing {live_name}: {e}"))?;
    fs::write(dir.join(&ref_name), reference.encode_png())
        .map_err(|e| format!("writing {ref_name}: {e}"))?;
    fs::write(dir.join(&flip_name), heatmap.encode_png())
        .map_err(|e| format!("writing {flip_name}: {e}"))?;
    Ok(DemoImages {
        live: Some(format!("{image_rel_prefix}{live_name}")),
        reference: Some(format!("{image_rel_prefix}{ref_name}")),
        heatmap: Some(format!("{image_rel_prefix}{flip_name}")),
    })
}

/// Evaluates every canonical 3D demo, writes side-by-side PNGs into
/// `images_dir` (when provided), compares against `site/realism-floor.txt`
/// (when present), and returns [`RealismDemoReport`] entries for
/// `site/status/report.json`.
pub fn evaluate_for_report(
    root: &Path,
    images_dir: Option<&Path>,
    image_rel_prefix: &str,
    samples: u32,
) -> Result<Vec<RealismDemoReport>, String> {
    let cache_dir = root.join("target/xtask/realism-cache");
    let floor_path = root.join("site/realism-floor.txt");
    let floors = match fs::read_to_string(&floor_path) {
        Ok(text) => parse_floors(&text)?,
        Err(_) => BTreeMap::new(),
    };

    if let Some(dir) = images_dir {
        fs::create_dir_all(dir).map_err(|e| format!("creating {}: {e}", dir.display()))?;
    }

    let mut out = Vec::new();
    for &slug in CANONICAL_DEMO_SLUGS {
        let Some(demo) = build_demo(slug) else {
            continue;
        };
        let (score, live, reference, heatmap) = score_scene(
            demo.slug,
            demo.title,
            &demo.scene,
            &demo.camera,
            DEFAULT_WIDTH,
            DEFAULT_HEIGHT,
            samples,
            Some(&cache_dir),
        );

        let images = match images_dir {
            Some(dir) => {
                write_demo_images(dir, slug, image_rel_prefix, &live, &reference, &heatmap)?
            }
            None => DemoImages {
                live: None,
                reference: None,
                heatmap: None,
            },
        };

        let floor = floors.get(slug);
        let floor_flip = floor.and_then(|f| f.max_flip);
        let mut demo_failures = Vec::new();
        if let Some(f) = floor {
            check_single_demo_floor(slug, f, &score, &mut demo_failures);
        }

        out.push(RealismDemoReport {
            slug: score.slug,
            title: score.title,
            flip: score.flip_mean,
            floor_flip,
            clipped: score.clipped,
            crushed: score.crushed,
            untextured: score.untextured,
            lights_without_shadow: score.lights_without_shadow,
            floating_objects: score.floating_objects,
            luminance_median: score.luminance_median,
            luminance_in_range: score.luminance_in_range,
            passed: demo_failures.is_empty(),
            live_image: images.live,
            reference_image: images.reference,
            heatmap_image: images.heatmap,
        });
    }

    Ok(out)
}

pub(crate) fn parse_samples_arg(args: &[String], idx: usize) -> Result<u32, String> {
    let val = args
        .get(idx)
        .ok_or("--samples needs an integer")?
        .parse::<u32>()
        .map_err(|_| "invalid --samples value")?;
    if val == 0 {
        return Err("invalid --samples value".into());
    }
    Ok(val)
}

/// CLI handler for `cargo run -p xtask -- realism [--images-dir <dir>] [--samples <n>]`.
pub fn run_cmd(root: &Path, args: &[String]) -> Result<(), String> {
    let mut images_dir: Option<PathBuf> = Some(root.join("site/status/realism"));
    let mut samples = DEFAULT_SAMPLES;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--images-dir" => {
                i += 1;
                images_dir = Some(PathBuf::from(
                    args.get(i).ok_or("--images-dir needs a path")?,
                ));
            }
            "--no-images" => images_dir = None,
            "--samples" => {
                i += 1;
                samples = parse_samples_arg(args, i)?;
            }
            other => return Err(format!("unknown argument `{other}`")),
        }
        i += 1;
    }

    let reports = evaluate_for_report(root, images_dir.as_deref(), "realism/", samples)?;
    for r in &reports {
        println!(
            "{:<12} flip={:.4} clipped={:.3} crushed={:.3} untextured={:.3} unshadowed={} floating={} luma_med={:.3} ({})",
            r.slug,
            r.flip,
            r.clipped,
            r.crushed,
            r.untextured,
            r.lights_without_shadow,
            r.floating_objects,
            r.luminance_median,
            if r.passed { "pass" } else { "FAIL" }
        );
    }
    Ok(())
}

/// CLI handler for `cargo run -p xtask -- check-realism <floor-file> [--samples <n>]`.
pub fn check_cmd(root: &Path, args: &[String]) -> Result<(), String> {
    let floor_file = args
        .first()
        .ok_or("usage: check-realism <floor-file> [--samples <n>]")?;
    let mut samples = DEFAULT_SAMPLES;
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--samples" => {
                i += 1;
                samples = parse_samples_arg(args, i)?;
            }
            other => return Err(format!("unknown argument `{other}`")),
        }
        i += 1;
    }

    let content =
        fs::read_to_string(floor_file).map_err(|e| format!("reading {floor_file}: {e}"))?;
    let floors = parse_floors(&content)?;
    let cache_dir = root.join("target/xtask/realism-cache");

    let mut scores = Vec::new();
    let mut demo_floors = BTreeMap::new();
    let mut gt_failures = Vec::new();
    for (slug, floor) in &floors {
        if let Some(gt_res) = check_ground_truth_floor(slug, floor) {
            if let Err(msg) = gt_res {
                gt_failures.push(msg);
            }
            continue;
        }
        let Some(demo) = build_demo(slug) else {
            return Err(format!("unknown demo `{slug}` in {floor_file}"));
        };
        let (score, _, _, _) = score_scene(
            demo.slug,
            demo.title,
            &demo.scene,
            &demo.camera,
            DEFAULT_WIDTH,
            DEFAULT_HEIGHT,
            samples,
            Some(&cache_dir),
        );
        scores.push(score);
        demo_floors.insert(slug.clone(), floor.clone());
    }

    let mut all_failures = gt_failures;
    if let Err(msg) = check_floors(&demo_floors, &scores) {
        all_failures.push(msg);
    }
    if all_failures.is_empty() {
        Ok(())
    } else {
        Err(all_failures.join("\n"))
    }
}

/// CLI handler for `cargo run -p xtask -- reference <demo> [--out <path>] [--width <w>] [--height <h>] [--samples <n>] [--seed <seed>] [--compare]`.
pub fn reference_cmd(root: &Path, args: &[String]) -> Result<(), String> {
    let demo_slug = args.first().ok_or(
        "usage: reference <demo> [--out <path>] [--width <w>] [--height <h>] [--samples <n>] [--seed <n>] [--compare]",
    )?;
    let demo = build_demo(demo_slug).ok_or_else(|| {
        format!(
            "unknown demo `{demo_slug}` (known: {}, gallery)",
            CANONICAL_DEMO_SLUGS.join(", ")
        )
    })?;

    let mut out_path = root
        .join("target/xtask/reference")
        .join(format!("{}-ref.png", demo.slug));
    let mut width = DEFAULT_WIDTH;
    let mut height = DEFAULT_HEIGHT;
    let mut samples = DEFAULT_SAMPLES;
    let mut seed = 0u64;
    let mut compare = false;
    let mut convergence = false;

    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--out" => {
                i += 1;
                out_path = PathBuf::from(args.get(i).ok_or("--out needs a path")?);
            }
            "--width" => {
                i += 1;
                width = parse_samples_arg(args, i).map_err(|_| "invalid --width value")?;
            }
            "--height" => {
                i += 1;
                height = parse_samples_arg(args, i).map_err(|_| "invalid --height value")?;
            }
            "--samples" => {
                i += 1;
                samples = parse_samples_arg(args, i)?;
            }
            "--seed" => {
                i += 1;
                seed = args
                    .get(i)
                    .ok_or("--seed needs an integer")?
                    .parse::<u64>()
                    .map_err(|_| "invalid --seed value")?;
            }
            "--compare" => compare = true,
            "--convergence" => convergence = true,
            other => return Err(format!("unknown argument `{other}`")),
        }
        i += 1;
    }

    let start = std::time::Instant::now();
    let reference =
        render_reference_with_seed(&demo.scene, &demo.camera, width, height, samples, seed);
    if let Some(parent) = out_path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("creating {}: {e}", parent.display()))?;
        }
    }
    fs::write(&out_path, reference.encode_png())
        .map_err(|e| format!("writing {}: {e}", out_path.display()))?;

    let elapsed = start.elapsed().as_secs_f64();
    if compare {
        let (live, _) = render_live(&demo.scene, &demo.camera, width, height);
        let (flip_mean, heatmap_vals) = flip(&reference, &live);
        let heatmap = colorize_heatmap(&heatmap_vals, width, height);
        let dir = out_path.parent().unwrap_or_else(|| Path::new("."));
        let live_path = dir.join(format!("{}-live.png", demo.slug));
        let flip_path = dir.join(format!("{}-flip.png", demo.slug));
        fs::write(&live_path, live.encode_png())
            .map_err(|e| format!("writing {}: {e}", live_path.display()))?;
        fs::write(&flip_path, heatmap.encode_png())
            .map_err(|e| format!("writing {}: {e}", flip_path.display()))?;
        println!(
            "reference: {} ({}x{}, {} spp, seed {}) -> {} (flip={:.4}, {:.2}s)",
            demo.slug,
            width,
            height,
            samples,
            seed,
            out_path.display(),
            flip_mean,
            elapsed
        );
    } else {
        println!(
            "reference: {} ({}x{}, {} spp, seed {}) -> {} ({:.2}s)",
            demo.slug,
            width,
            height,
            samples,
            seed,
            out_path.display(),
            elapsed
        );
    }
    if convergence {
        let reference_b = render_reference_with_seed(
            &demo.scene,
            &demo.camera,
            width,
            height,
            samples,
            seed.wrapping_add(1),
        );
        let (conv_flip, _) = flip(&reference, &reference_b);
        println!(
            "convergence: {} ({}x{}, {} spp, seed {} vs {}) flip={:.5}",
            demo.slug,
            width,
            height,
            samples,
            seed,
            seed.wrapping_add(1),
            conv_flip
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Canonical physics demo builds a populated scene with a ground plane,
    /// rigid body, lights, and finite orbit camera projection.
    #[test]
    fn build_physics_demo_creates_scene_and_orbit_camera() {
        let demo = build_physics_demo();
        assert_eq!(demo.slug, "physics");
        assert_eq!(demo.title, "Physics Engine");
        assert!(!demo.scene.nodes.is_empty());
        assert!(!demo.scene.lights.is_empty());
        assert!(demo.camera.eye().length() > 0.0);
        assert!(demo.camera.fov_y() > 0.0);
        let vp = demo.camera.view_projection(16.0 / 10.0);
        assert!(vp.m.iter().all(|v| v.is_finite()));
    }

    /// `write_demo_images` writes valid live, reference, and FLIP heatmap PNGs
    /// into the target directory and returns prefixed relative paths.
    #[test]
    fn write_demo_images_writes_pngs_and_returns_relative_paths() {
        let dir = std::env::temp_dir().join(format!(
            "simbiguity-write-demo-images-test-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("create temp dir");

        let live = RgbImage::solid(4, 4, [0.2, 0.4, 0.6]);
        let reference = RgbImage::solid(4, 4, [0.3, 0.5, 0.7]);
        let heatmap = RgbImage::solid(4, 4, [0.8, 0.1, 0.1]);

        let result = write_demo_images(&dir, "physics", "realism/", &live, &reference, &heatmap);

        let png_sig = [137u8, 80, 78, 71, 13, 10, 26, 10];
        let live_bytes = fs::read(dir.join("physics-live.png"));
        let ref_bytes = fs::read(dir.join("physics-ref.png"));
        let flip_bytes = fs::read(dir.join("physics-flip.png"));
        let _ = fs::remove_dir_all(&dir);

        let imgs = result.expect("write_demo_images should succeed");
        assert_eq!(imgs.live.as_deref(), Some("realism/physics-live.png"));
        assert_eq!(imgs.reference.as_deref(), Some("realism/physics-ref.png"));
        assert_eq!(imgs.heatmap.as_deref(), Some("realism/physics-flip.png"));
        assert!(live_bytes.expect("live png").starts_with(&png_sig));
        assert!(ref_bytes.expect("ref png").starts_with(&png_sig));
        assert!(flip_bytes.expect("flip png").starts_with(&png_sig));
    }

    /// `evaluate_for_report` validates floor files, scores every canonical
    /// demo with cached references, writes PNG artifacts when requested, and
    /// populates report entries cleanly.
    #[test]
    fn evaluate_for_report_scores_demos_writes_images_and_checks_floors() {
        let root = std::env::temp_dir().join(format!(
            "simbiguity-eval-report-test-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&root);
        let site_dir = root.join("site");
        fs::create_dir_all(&site_dir).expect("create temp site dir");

        // Malformed floor file fails fast before rendering.
        fs::write(
            site_dir.join("realism-floor.txt"),
            "walk bogus_metric 0.1\n",
        )
        .expect("write bad floor");
        assert!(evaluate_for_report(&root, None, "realism/", 1).is_err());

        // Valid floor file evaluates all canonical demos and writes PNGs.
        fs::write(site_dir.join("realism-floor.txt"), "physics flip 1.0\n")
            .expect("write valid floor");
        let images_dir = root.join("out-images");
        let reports = evaluate_for_report(&root, Some(&images_dir), "realism/", 1);
        let physics_png_exists = images_dir.join("physics-live.png").exists();
        let _ = fs::remove_dir_all(&root);

        let reports = reports.expect("evaluate_for_report should succeed");
        assert_eq!(reports.len(), CANONICAL_DEMO_SLUGS.len());
        assert!(physics_png_exists);
        let physics = reports
            .iter()
            .find(|r| r.slug == "physics")
            .expect("physics report");
        assert_eq!(physics.floor_flip, Some(1.0));
        assert!(physics.passed);
        assert_eq!(
            physics.live_image.as_deref(),
            Some("realism/physics-live.png")
        );
    }
}
