//! Unit, physics-parity, perceptual-vision, and frame-pacing tests for
//! `simbiguity-fireflies-wasm`.

use std::path::PathBuf;
use std::slice;
use std::string::String;
use std::vec::Vec;

use simbiguity_core::alloc_count::{count_allocations, CountingAllocator};
use simbiguity_core::{Rng, Seconds, Simulation};
use simbiguity_math::Vec3;
use simbiguity_render::blackbody::cie_xyz_bar;
use simbiguity_render::vision::{perceive, photopic_luminance, saturation};
use simbiguity_rhythms::{FireflyParams, LineOccluder, Swarm};

#[global_allocator]
static ALLOC: CountingAllocator = CountingAllocator::new();

use crate::firelight::firelight_into;
use crate::foliage::{
    build_conifer_canopy_hi, build_conifer_canopy_lo, build_conifer_trunk, build_grass_instances,
    build_treeline_instances, pack_breeze_texels, BREEZE_GRID_H, BREEZE_GRID_W,
    FIREFLY_BLADES_PER_CLUMP, MEADOW_GRASS_TUFTS,
};
use crate::geometry::{build_orb_mesh, build_torch_stake_mesh};
use crate::glow::{
    bin_flashes, bin_flashes_into, bin_flashes_with_ground_into, emissive_ratio_for_flash,
    firefly_rgb, firelight, flash_bin_index, MAX_FIRELIGHTS, NUM_BRIGHTNESS_BINS,
};
use crate::presets::{
    build_meadow_positions, build_swarm, default_night_jd, meadow_wall, resolve_visibility_radius,
    smoky_mountains_place, PresetConfig, PresetKind, FIELD_SIZE, FULL_MOON_JD, NEW_MOON_JD,
    QUARTER_MOON_JD, SUBSTEP_S,
};
use crate::readouts::{HistoryRing, HISTORY_CAPACITY};
use crate::scene::{MeadowControls, MeadowScene};
use crate::scene_sync::{reserve_dynamic_buffers, sync_breeze_to_scene, SwarmVisualScratch};
use crate::sky::{horizontal_to_dir, meadow_ev100, MEADOW_GRASS_ALBEDO};
use crate::terrain::{
    build_stone_wall_mesh, build_stone_wall_texture, build_terrain_mesh, build_terrain_texture,
    is_on_mown_path, meadow_height,
};
use crate::{
    fireflies_abi_version, fireflies_advance, fireflies_commands_len, fireflies_commands_ptr,
    fireflies_encode, fireflies_fingerprint, fireflies_free, fireflies_last_error_len,
    fireflies_last_error_ptr, fireflies_mean_frequency_hz, fireflies_mesh_count,
    fireflies_mesh_indices_len, fireflies_mesh_indices_ptr, fireflies_mesh_surface_len,
    fireflies_mesh_surface_ptr, fireflies_mesh_version, fireflies_mesh_vertices_len,
    fireflies_mesh_vertices_ptr, fireflies_moon_lux, fireflies_new, fireflies_orbit,
    fireflies_order_r, fireflies_pick_torch, fireflies_readouts, fireflies_set_controls,
    fireflies_set_eye_level, fireflies_set_night, fireflies_text_ptr, fireflies_texture_count,
    fireflies_texture_height, fireflies_texture_pixels_len, fireflies_texture_pixels_ptr,
    fireflies_texture_srgb, fireflies_texture_width, fireflies_torch_pulse, fireflies_zoom,
    ABI_VERSION,
};

fn hash_phases(phases: &[f64]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &p in phases {
        for b in p.to_le_bytes() {
            h ^= u64::from(b);
            h = h.wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
    h
}

/// Builds the reference 2D `Swarm` using the exact construction parameters of
/// `crates/simbiguity-rhythms-wasm/src/fireflies.rs`.
fn build_reference_2d_swarm(cfg: &PresetConfig) -> Swarm {
    let mut rng = Rng::with_stream(cfg.seed, 0x51a7_f1ef_1e50_0001);
    let half = 0.5 * FIELD_SIZE;
    let mut positions = Vec::with_capacity(cfg.count);
    for _ in 0..cfg.count {
        positions.push(Vec3::new(
            rng.range(-half, half),
            rng.range(0.4, 2.2),
            rng.range(-half, half),
        ));
    }
    let radius = if cfg.visibility_radius <= 0.0 || cfg.visibility_radius >= FIELD_SIZE * 1.45 {
        f64::INFINITY
    } else {
        cfg.visibility_radius
    };
    let params = FireflyParams {
        natural_period_s: 1.0,
        period_spread: 0.04,
        epsilon: cfg.epsilon,
        concavity: 3.0,
        visibility_radius: radius,
        adaptation_rate: cfg.adaptation_rate,
        min_frequency_ratio: 0.65,
        max_frequency_ratio: 1.50,
        flash_decay_s: 0.14,
        refractory_s: 0.04,
    };
    let mut swarm = Swarm::new(positions, params, cfg.seed).expect("reference swarm");
    if cfg.torch_enabled {
        swarm.add_led(cfg.torch_period).expect("reference led");
    }
    if cfg.occluder_enabled {
        // Exact LineOccluder from `crates/simbiguity-rhythms-wasm/src/fireflies.rs`.
        swarm.add_occluder(LineOccluder {
            min: Vec3::new(-0.4, 0.0, -FIELD_SIZE),
            max: Vec3::new(0.4, 5.0, FIELD_SIZE),
        });
    }
    swarm
}

/// Recovers dominant wavelength (nm) of a linear sRGB colour by intersecting the
/// ray from D65 white `(0.3127, 0.3290)` through the colour's CIE 1931 xy
/// chromaticity with the spectral locus.
fn dominant_wavelength_nm(rgb: [f32; 3]) -> f64 {
    let r = f64::from(rgb[0]);
    let g = f64::from(rgb[1]);
    let b = f64::from(rgb[2]);
    let x_big = 0.4124 * r + 0.3576 * g + 0.1805 * b;
    let y_big = 0.2126 * r + 0.7152 * g + 0.0722 * b;
    let z_big = 0.0193 * r + 0.1192 * g + 0.9505 * b;
    let sum = (x_big + y_big + z_big).max(1e-12);
    let (cx, cy) = (x_big / sum, y_big / sum);
    let (wx, wy) = (0.3127, 0.3290);
    let target_angle = (cy - wy).atan2(cx - wx);

    let mut best_nm = 555.0;
    let mut best_err = f64::INFINITY;
    for step in 0..=4000 {
        let nm = 400.0 + 0.075 * (step as f64); // 400..700 nm in 0.075 nm steps
        let xyz = cie_xyz_bar(nm);
        let s = xyz[0] + xyz[1] + xyz[2];
        if s <= 1e-12 {
            continue;
        }
        let lx = xyz[0] / s;
        let ly = xyz[1] / s;
        let angle = (ly - wy).atan2(lx - wx);
        let mut diff = (angle - target_angle).abs();
        if diff > core::f64::consts::PI {
            diff = core::f64::consts::TAU - diff;
        }
        if diff < best_err {
            best_err = diff;
            best_nm = nm;
        }
    }
    best_nm
}

/// Acceptance test: the 8 brightness bins account for every single firefly in the
/// 240-fly Waves preset with zero dropped or duplicated instances.
#[test]
fn firefly_bins_cover_every_fly() {
    let mut scene =
        MeadowScene::from_config(PresetKind::Waves, PresetKind::Waves.default_config(), 64)
            .expect("waves scene");
    scene.advance(6.0).expect("advance");

    let bins = bin_flashes(&scene.swarm);
    let total: usize = bins.iter().map(Vec::len).sum();
    assert_eq!(total - scene.swarm.len(), 0);

    let scene_total: usize = (0..NUM_BRIGHTNESS_BINS)
        .map(|k| scene.scene.instances[k].offsets.len())
        .sum();
    assert_eq!(scene_total - scene.swarm.len(), 0);
}

/// Acceptance test: one `flash_decay_s` after a firefly flashes, its binned
/// emissive ratio equals `e^-1 ≈ 0.3679` within the ±0.07 bin-quantisation tolerance.
#[test]
fn firefly_glow_one_decay_time_after_flash() {
    let decay = 0.14;
    let params = FireflyParams {
        natural_period_s: 1.0,
        period_spread: 0.0,
        epsilon: 0.0,
        concavity: 3.0,
        visibility_radius: f64::INFINITY,
        adaptation_rate: 0.0,
        min_frequency_ratio: 0.65,
        max_frequency_ratio: 1.50,
        flash_decay_s: decay,
        refractory_s: 0.04,
    };
    let mut swarm =
        Swarm::with_phases(vec![Vec3::new(0.0, 1.0, 0.0)], vec![0.995], params, 1).expect("swarm");
    // Trigger the flash, then step forward by one exact flash_decay_s.
    swarm.try_step(Seconds(0.01)).expect("trigger flash");
    assert!(
        swarm.flashes()[0] > 0.9,
        "expected fresh flash near 1.0, got {}",
        swarm.flashes()[0]
    );
    swarm.try_step(Seconds(decay)).expect("decay one tau");

    let ratio = f64::from(emissive_ratio_for_flash(swarm.flashes()[0]));
    let expected = 0.3679_f64; // e^-1
    assert!(
        (ratio - expected).abs() <= 0.07,
        "expected emissive ratio {expected:.4} ± 0.07, got {ratio:.4} (flash = {:.4})",
        swarm.flashes()[0]
    );
}

/// Acceptance test: a fully synchronous 600-fly flash never adds more than 7
/// dynamic firelight point lights, reserving slot 0 for the moon (`MAX_LIGHTS = 8`).
#[test]
fn firelight_never_exceeds_light_slots() {
    let mut cfg = PresetKind::Dusk.default_config();
    cfg.count = 600;
    cfg.epsilon = 0.02;
    let positions = build_meadow_positions(600, FIELD_SIZE, cfg.seed);
    let params = FireflyParams {
        natural_period_s: 1.0,
        period_spread: 0.0,
        epsilon: 0.02,
        concavity: 3.0,
        visibility_radius: f64::INFINITY,
        adaptation_rate: 0.0,
        min_frequency_ratio: 0.65,
        max_frequency_ratio: 1.50,
        flash_decay_s: 0.14,
        refractory_s: 0.04,
    };
    let mut swarm =
        Swarm::with_phases(positions, vec![0.995; 600], params, cfg.seed).expect("600-fly swarm");
    swarm.try_step(Seconds(0.01)).expect("synchronous flash");

    let lights = firelight(&swarm, FIELD_SIZE, firefly_rgb());
    assert!(!lights.is_empty(), "expected active cluster firelights");
    assert!(
        lights.len() <= 7 && lights.len() <= MAX_FIRELIGHTS,
        "expected <= 7 firelights, got {}",
        lights.len()
    );

    let mut scene = MeadowScene::from_config(PresetKind::Dusk, cfg, 32).expect("600-fly scene");
    scene.swarm = swarm;
    scene.sync_swarm_visuals();
    assert!(
        scene.scene.lights.len() <= simbiguity_render::MAX_LIGHTS,
        "total scene lights {} exceeded MAX_LIGHTS",
        scene.scene.lights.len()
    );
}

/// Acceptance test: the 562 nm Gaussian *Photinus* bioluminescence spectrum
/// converts to a yellow-green linear sRGB colour whose dominant wavelength is
/// `562 ± 3 nm`.
#[test]
fn firefly_colour_is_yellow_green() {
    let rgb = firefly_rgb();
    assert!(
        rgb[1] > rgb[0] * 0.7 && rgb[0] > rgb[2] * 4.0,
        "rgb = {rgb:?}"
    );
    let dom_nm = dominant_wavelength_nm(rgb);
    assert!(
        (dom_nm - 562.0).abs() <= 3.0,
        "expected dominant wavelength 562 ± 3 nm, got {dom_nm:.2} nm (rgb={rgb:?})"
    );
}

/// Acceptance test: under full moon (`E ≈ 0.2 lux`) over grass of albedo 0.4,
/// physical exposure `EV100` equals `-2.3 ± 0.5 EV`.
#[test]
fn moonlit_meadow_ev100() {
    let formula_ev = meadow_ev100(0.2);
    assert!(
        (formula_ev - (-2.3)).abs() <= 0.05,
        "meadow_ev100(0.2) = {formula_ev:.3}"
    );
    let scene = MeadowScene::from_config(PresetKind::Dusk, PresetKind::Dusk.default_config(), 32)
        .expect("dusk scene");
    let lux = scene.moon_lux();
    assert!(lux > 0.12 && lux < 0.30, "full moon lux = {lux:.4}");
    assert!(
        (scene.scene.ev100 - (-2.3)).abs() <= 0.5,
        "expected EV100 -2.3 ± 0.5, got {:.3} (lux={lux:.4})",
        scene.scene.ev100
    );
}

/// Acceptance test: CIE mesopic night vision drains colour from moonlit grass
/// at 0.0255 cd/m² to at most half of its daylight (100 cd/m²) saturation, while
/// a flashing firefly retains photopic colour.
#[test]
fn moonlight_drains_grass_colour() {
    let grass_albedo = [0.24_f64, 0.46, 0.16];
    let y0 = photopic_luminance(grass_albedo);
    let scale_to = |lum: f64| grass_albedo.map(|c| c * (lum / y0));

    let moon_lum = 0.2 * MEADOW_GRASS_ALBEDO / core::f64::consts::PI; // ~0.02546 cd/m²
    let moon_grass = scale_to(moon_lum);
    let day_grass = scale_to(100.0);

    let sat_moon = saturation(perceive(moon_grass));
    let sat_day = saturation(perceive(day_grass));
    let ratio = sat_moon / sat_day;
    assert!(
        ratio <= 0.5,
        "expected moonlit/daylight grass saturation <= 0.5, got {ratio:.4} (moon={sat_moon:.4}, day={sat_day:.4})"
    );

    // By contrast, a flashing firefly core (> 5 cd/m²) remains fully photopic.
    let fly = firefly_rgb().map(|c| f64::from(c) * 10.0);
    assert!(
        saturation(perceive(fly)) > 0.95,
        "firefly flash should remain coloured under mesopic vision"
    );
}

/// Acceptance test: the 3D dry-stone wall's world AABB matches the engine's
/// `LineOccluder` min and max corners within 0.001 m (exact 0.000 m).
#[test]
fn wall_matches_engine_occluder() {
    let scene = MeadowScene::from_config(PresetKind::Wall, PresetKind::Wall.default_config(), 32)
        .expect("wall scene");
    let (wmin, wmax) = scene.wall_world_aabb();
    let occ = scene.wall_occluder;
    let min_err = (wmin - occ.min).length();
    let max_err = (wmax - occ.max).length();
    assert!(
        (min_err - 0.0).abs() <= 0.001,
        "wall min {wmin:?} vs occluder min {:?} (err={min_err})",
        occ.min
    );
    assert!(
        (max_err - 0.0).abs() <= 0.001,
        "wall max {wmax:?} vs occluder max {:?} (err={max_err})",
        occ.max
    );
}

/// Acceptance test: after 30 s, every 3D preset produces the exact bit-for-bit
/// phase-vector hash of the reference 2D `simbiguity-rhythms-wasm` swarm.
#[test]
fn fireflies_3d_preset_matches_2d_swarm() {
    for preset in [
        PresetKind::Dusk,
        PresetKind::Waves,
        PresetKind::Torch,
        PresetKind::Wall,
    ] {
        let cfg = preset.default_config();
        let mut scene = MeadowScene::from_config(preset, cfg, 16).expect("3d scene");
        scene.advance(30.0).expect("advance 30s");

        let mut ref_swarm = build_reference_2d_swarm(&cfg);
        let steps = (30.0 / SUBSTEP_S).round() as usize;
        for _ in 0..steps {
            ref_swarm.step(Seconds(SUBSTEP_S));
        }

        let h3d = hash_phases(scene.swarm.phases());
        let h2d = hash_phases(ref_swarm.phases());
        assert_eq!(
            h3d ^ h2d,
            0,
            "preset {:?} phase-vector hash diverged from 2D reference swarm",
            preset
        );
    }
}

/// Acceptance test: two independent runs with the same preset, seed, and inputs
/// yield bit-identical `fireflies_fingerprint` values.
#[test]
fn fireflies_3d_deterministic_replay() {
    let run = || {
        let h = fireflies_new(PresetKind::Waves as u32, 19);
        assert_ne!(h, 0);
        assert_eq!(fireflies_advance(h, 4.5), 0);
        assert_eq!(fireflies_torch_pulse(h, 0.14), 0);
        assert_eq!(fireflies_advance(h, 2.0), 0);
        let fp = fireflies_fingerprint(h);
        fireflies_free(h);
        fp
    };
    let a = run();
    let b = run();
    assert_ne!(a, 0);
    assert_eq!(a ^ b, 0);
}

/// Acceptance test: measures raw per-frame CPU stepping and 2560×1440 frame
/// encoding for 600 fireflies + 40,002 grass blades over 120 frames, asserting
/// raw p99 <= 16.7 ms (60 fps budget).
/// Calibrated for the reference machine; run in the serial real-time group.
#[test]
#[ignore = "realtime_budget"]
fn fireflies_meadow_frame_pacing() {
    const BUDGET_MS: f64 = 16.7;
    const FRAMES: usize = 120;
    let mut cfg = PresetKind::Waves.default_config();
    cfg.count = 600;
    let mut view = MeadowScene::from_config(PresetKind::Waves, cfg, MEADOW_GRASS_TUFTS)
        .expect("600-fly scene");
    // Warm up caches and buffers before recording raw per-frame pacing.
    view.advance(1.0 / 60.0).expect("warmup step");
    assert!(view.encode(2560, 1440) > 0);

    let stats = simbiguity_core::timing::FramePacingStats::record(FRAMES, |_| {
        view.advance(1.0 / 60.0).expect("frame step");
        let words = view.encode(2560, 1440);
        assert!(words > 0);
    });
    std::println!("{}", stats.summary("fireflies_meadow_frame_pacing"));
    if cfg!(not(coverage)) {
        stats
            .check_budget(BUDGET_MS, false, "fireflies_meadow_frame_pacing")
            .unwrap_or_else(|e| panic!("{e}"));
    }
}

/// Acceptance test: verifies built scalar WASM artifacts in `site/pkg` stay
/// within the 240,000 B fireflies budget and the 84,418 B rhythms budget.
#[test]
fn simbiguity_fireflies_wasm_scalar_size_within_budget() {
    let pkg_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../site/pkg");
    let fireflies_wasm = pkg_dir.join("simbiguity_fireflies_wasm.wasm");
    if let Ok(meta) = std::fs::metadata(&fireflies_wasm) {
        assert!(
            meta.len() <= 240_000,
            "simbiguity_fireflies_wasm.wasm is {} B (> 240,000 B budget)",
            meta.len()
        );
    }
    let rhythms_wasm = pkg_dir.join("simbiguity_rhythms_wasm.wasm");
    if let Ok(meta) = std::fs::metadata(&rhythms_wasm) {
        assert!(
            meta.len() <= 84_418,
            "simbiguity_rhythms_wasm.wasm is {} B (> 84,418 B budget)",
            meta.len()
        );
    }
}

/// Verifies terrain elevation flattening along the wall corridor, footpath detection,
/// terrain mesh/texture generation, and stone-wall texture/mesh builders.
#[test]
fn terrain_and_wall_geometry_helpers() {
    assert!(meadow_height(0.0, 0.0).abs() < 1e-12);
    assert!(meadow_height(0.5, 10.0).abs() < 1e-12);
    assert!(meadow_height(35.0, 0.0) > 0.0);

    assert!(is_on_mown_path(5.5, 0.0));
    assert!(!is_on_mown_path(-15.0, 0.0));

    let terrain = build_terrain_mesh(42.0);
    assert_eq!(terrain.vertices.len(), 44 * 44 * 6);
    assert_eq!(terrain.surface.len(), 44 * 44 * 6);
    assert_eq!(terrain.indices.len(), 43 * 43 * 6);

    let ground_tex = build_terrain_texture(42.0);
    assert_eq!((ground_tex.width, ground_tex.height), (64, 64));
    assert!(ground_tex.srgb);
    assert_eq!(ground_tex.pixels.len(), 64 * 64 * 4);

    let wall_tex = build_stone_wall_texture();
    assert_eq!((wall_tex.width, wall_tex.height), (64, 64));
    assert!(wall_tex.srgb);

    let occ = meadow_wall(FIELD_SIZE);
    let wall_mesh = build_stone_wall_mesh(&occ);
    let bounds = wall_mesh.bounds();
    assert!((bounds.min - occ.min).length() < 1e-5);
    assert!((bounds.max - occ.max).length() < 1e-5);
}

/// Verifies grass tuft geometry, meadow grass instancing, breeze bend texels,
/// conifer LOD meshes, treeline instances, orb sphere, and torch stake geometry.
#[test]
fn foliage_and_geometry_primitives() {
    let clump = simbiguity_render::meadow::build_blade_clump_mesh(FIREFLY_BLADES_PER_CLUMP, 3);
    assert_eq!(
        clump.indices.len(),
        (FIREFLY_BLADES_PER_CLUMP as usize) * 15
    );
    assert_eq!(
        clump.vertices.len(),
        (FIREFLY_BLADES_PER_CLUMP as usize) * 7 * 6
    );

    let grass = build_grass_instances(500, FIELD_SIZE, 42);
    assert!(!grass.is_empty() && grass.len() <= 500);
    assert!(grass.iter().all(|g| g.translation.x.abs() >= 0.48));

    let mut texels = Vec::new();
    pack_breeze_texels(1.25, BREEZE_GRID_W, BREEZE_GRID_H, &mut texels);
    assert_eq!(texels.len(), (BREEZE_GRID_W * BREEZE_GRID_H) as usize);
    assert!(texels.iter().all(|&px| (px >> 24) == 255));

    let hi = build_conifer_canopy_hi();
    let lo = build_conifer_canopy_lo();
    let trunk = build_conifer_trunk();
    assert!(hi.indices.len() > lo.indices.len());
    assert!(!trunk.indices.is_empty());

    let (trunks, canopies) = build_treeline_instances(FIELD_SIZE, 42);
    assert_eq!(trunks.len(), 112);
    assert_eq!(canopies.len(), 112);

    let orb = build_orb_mesh(5, 8);
    assert!(!orb.indices.is_empty());
    let stake = build_torch_stake_mesh();
    assert!(!stake.indices.is_empty());
}

/// Verifies preset lookup, visibility radius resolution, swarm validation,
/// Smoky Mountains observer coordinates, and horizontal-to-world directions.
#[test]
fn presets_and_sky_helpers() {
    assert_eq!(PresetKind::from_code(0), Some(PresetKind::Dusk));
    assert_eq!(PresetKind::from_code(1), Some(PresetKind::Waves));
    assert_eq!(PresetKind::from_code(2), Some(PresetKind::Torch));
    assert_eq!(PresetKind::from_code(3), Some(PresetKind::Wall));
    assert_eq!(PresetKind::from_code(4), None);

    assert_eq!(PresetKind::Dusk.slug(), "dusk");
    assert_eq!(PresetKind::Waves.slug(), "waves");
    assert_eq!(PresetKind::Torch.slug(), "torch");
    assert_eq!(PresetKind::Wall.slug(), "wall");

    assert!(resolve_visibility_radius(0.0, FIELD_SIZE).is_infinite());
    assert!(resolve_visibility_radius(90.0, FIELD_SIZE).is_infinite());
    assert!(resolve_visibility_radius(f64::NAN, FIELD_SIZE).is_infinite());
    assert_eq!(resolve_visibility_radius(9.0, FIELD_SIZE), 9.0);

    assert!(build_swarm(&PresetKind::Dusk.default_config(), -1.0).is_err());
    assert!(smoky_mountains_place().is_ok());
    assert_eq!(default_night_jd(), FULL_MOON_JD);

    let zenith = horizontal_to_dir(90.0, 0.0);
    assert!((zenith - Vec3::Y).length() < 1e-12);
    let north = horizontal_to_dir(0.0, 0.0);
    assert!((north - Vec3::new(0.0, 0.0, -1.0)).length() < 1e-12);
    assert!(meadow_ev100(f64::NAN).is_finite());
    assert!(meadow_ev100(0.0).is_finite());
}

/// Verifies flash bin indexing edge cases (negative, NaN, zero, mid, saturated)
/// and empty/invalid inputs to `firelight`.
#[test]
fn glow_binning_and_emissive_ratios() {
    assert_eq!(flash_bin_index(-0.5), 0);
    assert_eq!(flash_bin_index(f64::NAN), 0);
    assert_eq!(flash_bin_index(0.0), 0);
    assert_eq!(flash_bin_index(0.5), 4);
    assert_eq!(flash_bin_index(1.0), NUM_BRIGHTNESS_BINS - 1);
    assert_eq!(flash_bin_index(4.0), NUM_BRIGHTNESS_BINS - 1);
    assert_eq!(emissive_ratio_for_flash(0.0), 0.0);
    assert!((emissive_ratio_for_flash(1.0) - 1.0).abs() < 1e-6);

    let swarm = build_swarm(&PresetKind::Dusk.default_config(), FIELD_SIZE).expect("swarm");
    assert!(firelight(&swarm, 0.0, firefly_rgb()).is_empty());
    assert!(firelight(&swarm, f64::NAN, firefly_rgb()).is_empty());
}

/// Exercises every exported `fireflies_*` C-ABI symbol including error paths,
/// controls, moon phases, camera navigation, ray picking, encoding, and JSON readouts.
#[test]
fn c_abi_lifecycle_controls_and_picking() {
    assert_eq!(fireflies_abi_version(), ABI_VERSION);
    assert_eq!(fireflies_new(99, 0), 0);
    assert!(fireflies_last_error_len() > 0);
    assert!(!fireflies_last_error_ptr().is_null());

    // Null-handle guards return error codes cleanly without panicking.
    assert_eq!(fireflies_advance(0, 0.1), -1);
    assert_eq!(fireflies_set_controls(0, 0.01, 9.0, 0.02, 0, 1.2, 0), -1);
    assert_eq!(fireflies_torch_pulse(0, 0.14), -1);
    assert_eq!(fireflies_pick_torch(0, 100.0, 100.0, 640, 480), -1);
    assert_eq!(fireflies_orbit(0, 0.1, 0.1), -1);
    assert_eq!(fireflies_zoom(0, 0.9), -1);
    assert_eq!(fireflies_set_eye_level(0, 1), -1);
    assert_eq!(fireflies_set_night(0, FULL_MOON_JD), -1);
    assert_eq!(fireflies_mesh_count(0), -1);
    assert_eq!(fireflies_texture_count(0), -1);
    assert_eq!(fireflies_texture_srgb(0, 0), -1);
    assert_eq!(fireflies_encode(0, 320, 200), -1);
    assert_eq!(fireflies_readouts(0), -1);
    assert_eq!(fireflies_mesh_version(0), 0);
    assert_eq!(fireflies_commands_len(0), 0);
    assert!(fireflies_commands_ptr(0).is_null());
    assert!(fireflies_text_ptr(0).is_null());
    assert_eq!(fireflies_order_r(0), 0.0);
    assert_eq!(fireflies_mean_frequency_hz(0), 0.0);
    assert_eq!(fireflies_moon_lux(0), 0.0);
    assert_eq!(fireflies_fingerprint(0), 0);

    let h = fireflies_new(PresetKind::Dusk as u32, 42);
    assert_ne!(h, 0);
    assert_eq!(fireflies_mesh_version(h), 1);

    let mesh_count = fireflies_mesh_count(h);
    assert!(mesh_count >= 6);
    assert!(!fireflies_mesh_vertices_ptr(h, 0).is_null());
    assert!(fireflies_mesh_vertices_len(h, 0) > 0);
    assert!(!fireflies_mesh_indices_ptr(h, 0).is_null());
    assert!(fireflies_mesh_indices_len(h, 0) > 0);
    assert!(!fireflies_mesh_surface_ptr(h, 0).is_null());
    assert!(fireflies_mesh_surface_len(h, 0) > 0);

    let tex_count = fireflies_texture_count(h);
    assert!(tex_count >= 2);
    assert_eq!(fireflies_texture_width(h, 0), 64);
    assert_eq!(fireflies_texture_height(h, 0), 64);
    assert_eq!(fireflies_texture_srgb(h, 0), 1);
    assert!(!fireflies_texture_pixels_ptr(h, 0).is_null());
    assert_eq!(fireflies_texture_pixels_len(h, 0), 64 * 64 * 4);

    assert_eq!(fireflies_advance(h, -1.0), -1);
    assert_eq!(fireflies_advance(h, 0.25), 0);
    assert_eq!(fireflies_set_controls(h, 0.015, 9.0, 0.05, 1, 1.15, 1), 0);
    assert_eq!(fireflies_torch_pulse(h, 0.14), 0);

    // Switch to hillside orbit, pick centre of meadow, orbit, zoom, and switch back.
    assert_eq!(fireflies_set_eye_level(h, 0), 0);
    assert_eq!(fireflies_pick_torch(h, 320.0, 240.0, 640, 480), 1);
    assert_eq!(fireflies_pick_torch(h, 320.0, 0.0, 0, 0), 0);
    assert_eq!(fireflies_orbit(h, 0.2, 0.1), 0);
    assert_eq!(fireflies_zoom(h, 0.9), 0);
    assert_eq!(fireflies_set_eye_level(h, 1), 0);
    assert_eq!(fireflies_orbit(h, 0.1, -0.05), 0);
    assert_eq!(fireflies_zoom(h, 0.95), 0);

    assert_eq!(fireflies_set_night(h, f64::NAN), -1);
    assert_eq!(fireflies_set_night(h, QUARTER_MOON_JD), 0);
    assert_eq!(fireflies_set_night(h, NEW_MOON_JD), 0);
    assert!(fireflies_moon_lux(h) < 0.01);
    assert_eq!(fireflies_set_night(h, FULL_MOON_JD), 0);
    assert!(fireflies_moon_lux(h) > 0.1);

    let words = fireflies_encode(h, 320, 200);
    assert!(words > 0);
    assert_eq!(fireflies_commands_len(h), words as usize);
    assert!(!fireflies_commands_ptr(h).is_null());

    assert!(fireflies_order_r(h).is_finite());
    assert!(fireflies_mean_frequency_hz(h) > 0.5);

    let json_len = fireflies_readouts(h);
    assert!(json_len > 40);
    let ptr = fireflies_text_ptr(h);
    let bytes = unsafe { slice::from_raw_parts(ptr, json_len as usize) };
    let text = String::from_utf8(bytes.to_vec()).expect("valid utf8 json");
    assert!(text.contains("\"preset\":\"dusk\""));
    assert!(text.contains("\"ev100\":"));
    assert!(text.contains("\"history\":["));

    fireflies_free(h);
}

/// Verifies `MeadowControls` live toggling of torch, occluder, and visibility
/// updates scene node visibility and swarm state cleanly.
#[test]
fn scene_controls_toggle_wall_and_torch() {
    let mut scene = MeadowScene::new(PresetKind::Dusk, 42).expect("dusk");
    scene
        .set_controls(MeadowControls {
            epsilon: 0.015,
            visibility_radius: 9.0,
            adaptation_rate: 0.12,
            torch_enabled: true,
            torch_period: 1.2,
            occluder_enabled: true,
        })
        .expect("enable wall and torch");
    assert_eq!(scene.swarm.leds().len(), 1);
    assert!(scene.swarm.leds()[0].enabled);

    scene
        .set_controls(MeadowControls {
            epsilon: 0.005,
            visibility_radius: 90.0,
            adaptation_rate: 0.04,
            torch_enabled: false,
            torch_period: 1.2,
            occluder_enabled: false,
        })
        .expect("disable wall and torch");
    assert!(!scene.swarm.leds()[0].enabled);
    assert!(scene.swarm.state().params.visibility_radius.is_infinite());

    scene
        .place_torch_world(12.0, -8.0)
        .expect("place torch world");
    assert!((scene.torch_pos.x - 12.0).abs() < 1e-9);
    assert!((scene.torch_pos.z - (-8.0)).abs() < 1e-9);
    assert!(scene.controls.torch_enabled);
}

fn fnv1a_words(words: &[u32]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &w in words {
        for b in w.to_le_bytes() {
            h ^= u64::from(b);
            h = h.wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
    h
}

/// Acceptance test: after 120 live advances (`1/60 s` each) and a `720×450`
/// encode, every preset's encoded command-buffer hash (including the 54-word
/// `Look::realistic()` GPU luminance-reduction pass) and swarm fingerprint
/// match the recorded golden values bit-for-bit (`XOR == 0`).
#[test]
fn fireflies_live_frame_hash_unchanged_from_golden() {
    const GOLDENS: [(PresetKind, u64, u64); 4] = [
        (
            PresetKind::Dusk,
            0x321f_f4d2_6e5d_c016,
            0x4f9b_5f2a_46e7_3b2a,
        ),
        (
            PresetKind::Waves,
            0x30ac_f57a_6ed3_bd7f,
            0x1405_b64e_ead9_08fd,
        ),
        (
            PresetKind::Torch,
            0x1edf_9151_38ff_21f6,
            0xd381_bfba_9a29_9a3c,
        ),
        (
            PresetKind::Wall,
            0x464d_7809_1256_928e,
            0x10e9_1158_e74c_b171,
        ),
    ];

    for (preset, expected_frame_hash, expected_fp) in GOLDENS {
        let mut scene = MeadowScene::new(preset, 0).expect("preset scene");
        for _ in 0..120 {
            scene.advance(1.0 / 60.0).expect("advance");
        }
        let len = scene.encode(720, 450);
        assert!(len > 0);
        // SAFETY: `commands_ptr` points to `commands_len` valid `u32` words owned by `scene`.
        let words = unsafe { slice::from_raw_parts(scene.commands_ptr(), scene.commands_len()) };
        let frame_hash = fnv1a_words(words);
        let fp = scene.fingerprint();
        assert_eq!(
            frame_hash ^ expected_frame_hash,
            0,
            "preset {preset:?} encoded frame hash drifted: got {frame_hash:#018x}, expected {expected_frame_hash:#018x}"
        );
        assert_eq!(
            fp ^ expected_fp,
            0,
            "preset {preset:?} fingerprint drifted: got {fp:#018x}, expected {expected_fp:#018x}"
        );
    }
}

/// Acceptance test: after warming up buffers and filling the rolling history
/// ring past capacity, warm `MeadowScene::advance(1/60)` calls perform zero
/// heap allocations across all four presets.
#[test]
fn fireflies_warm_advance_allocates_nothing() {
    for preset in [
        PresetKind::Dusk,
        PresetKind::Waves,
        PresetKind::Torch,
        PresetKind::Wall,
    ] {
        let mut scene =
            MeadowScene::from_config(preset, preset.default_config(), 32).expect("scene");
        // Fill history ring past capacity so wrap-around paths are warmed too.
        for _ in 0..(HISTORY_CAPACITY + 5) {
            scene.advance(1.0 / 60.0).expect("warmup");
        }
        let (allocs, ()) = count_allocations(|| {
            for _ in 0..30 {
                scene.advance(1.0 / 60.0).expect("warm advance");
            }
        });
        assert_eq!(
            allocs, 0,
            "preset {preset:?} performed {allocs} heap allocations during 30 warm advances"
        );
    }
}

/// Simulates the pre-optimisation per-advance visual sync work (allocating
/// fresh bins/lights, per-fly `meadow_height`, 8×8 point-query scans, history
/// drain, and breeze rebake) so the same-run ratio test compares against the
/// original cost on the exact same machine and CPU load.
fn uncached_reference_advance(
    swarm: &mut Swarm,
    history: &mut Vec<[f64; 4]>,
    bend_texels: &mut Vec<u32>,
    time_s: &mut f64,
    color: [f32; 3],
) -> usize {
    for _ in 0..2 {
        swarm.try_step(Seconds(SUBSTEP_S)).expect("ref substep");
        *time_s += SUBSTEP_S;
    }
    let order = swarm.order();
    let lit = swarm.flashes().iter().filter(|&&f| f > 0.25).count();
    history.push([
        swarm.state().time,
        order.r,
        lit as f64 / swarm.flashes().len().max(1) as f64,
        swarm.mean_frequency_hz(),
    ]);
    if history.len() > HISTORY_CAPACITY {
        let excess = history.len() - HISTORY_CAPACITY;
        history.drain(0..excess);
    }
    let bins = bin_flashes(swarm);
    let mut lifted = 0usize;
    for bin in &bins {
        let mut out = Vec::with_capacity(bin.len());
        for &p in bin {
            out.push(Vec3::new(p.x, p.y + meadow_height(p.x, p.z), p.z));
        }
        lifted += out.len();
    }
    // Pre-optimisation 64-cell `flash_intensity_at` + `local_order_at` grid pass.
    let half = 0.5 * FIELD_SIZE;
    let cell = FIELD_SIZE / 8.0;
    let query_r = cell * 0.85;
    let mut active = 0usize;
    for gz in 0..8 {
        for gx in 0..8 {
            let center = Vec3::new(
                -half + (gx as f64 + 0.5) * cell,
                1.1,
                -half + (gz as f64 + 0.5) * cell,
            );
            let intensity = swarm.flash_intensity_at(center, query_r);
            if intensity >= 0.08 {
                let _ = swarm.local_order_at(center, query_r);
                active += 1;
            }
        }
    }
    let lights = firelight(swarm, FIELD_SIZE, color);
    pack_breeze_texels(*time_s, BREEZE_GRID_W, BREEZE_GRID_H, bend_texels);
    lifted + active + lights.len()
}

/// Same-run interleaved ratio regression guard verifying that a warm 240-firefly
/// live `MeadowScene::advance(1/60)` runs under 2 ms, achieves >= 2.0× speedup
/// (`median_ratio <= 0.50`) over the uncached reference path in the same run,
/// and performs zero heap allocations.
#[test]
#[ignore = "same_run_ratio"]
fn fireflies_live_advance_cost() {
    use simbiguity_core::timing::{check_ratio_budget, measure_interleaved_ratio};

    const ROUNDS: usize = 9;
    const FRAMES_PER_ROUND: usize = 20;
    const MAX_RATIO: f64 = 0.50;
    const TARGET_ADVANCE_MS: f64 = 2.0;

    let cfg = PresetKind::Waves.default_config();
    let mut scene = MeadowScene::from_config(PresetKind::Waves, cfg, 32).expect("waves scene");
    let mut ref_swarm = build_swarm(&cfg, FIELD_SIZE).expect("ref swarm");
    let mut ref_history = Vec::new();
    let mut ref_breeze = Vec::new();
    let mut ref_time = 0.0;
    let color = firefly_rgb();

    // Warm up both paths past history capacity so both run in steady state.
    for _ in 0..(HISTORY_CAPACITY + 10) {
        scene.advance(1.0 / 60.0).expect("warm subject");
        std::hint::black_box(uncached_reference_advance(
            &mut ref_swarm,
            &mut ref_history,
            &mut ref_breeze,
            &mut ref_time,
            color,
        ));
    }

    let (warm_allocs, ()) = count_allocations(|| {
        for _ in 0..FRAMES_PER_ROUND {
            scene.advance(1.0 / 60.0).expect("alloc check");
        }
    });
    assert_eq!(
        warm_allocs, 0,
        "expected 0 heap allocations during warm advance, got {warm_allocs}"
    );

    let measurement = measure_interleaved_ratio(
        ROUNDS,
        || {
            for _ in 0..FRAMES_PER_ROUND {
                scene.advance(1.0 / 60.0).expect("subject advance");
            }
        },
        || {
            for _ in 0..FRAMES_PER_ROUND {
                std::hint::black_box(uncached_reference_advance(
                    &mut ref_swarm,
                    &mut ref_history,
                    &mut ref_breeze,
                    &mut ref_time,
                    color,
                ));
            }
        },
    );

    let per_advance_ms = measurement.median_subject_ms / FRAMES_PER_ROUND as f64;
    let speedup = 1.0 / measurement.median_ratio.max(1e-9);
    std::eprintln!(
        "fireflies_live_advance_cost: median_ratio={:.4}x speedup={:.2}x per_advance={:.4}ms (target <= {:.1}ms) warm_allocs={warm_allocs} (subject={:.3}ms ref={:.3}ms)",
        measurement.median_ratio,
        speedup,
        per_advance_ms,
        TARGET_ADVANCE_MS,
        measurement.median_subject_ms,
        measurement.median_reference_ms,
    );

    if let Err(msg) = check_ratio_budget(
        &measurement,
        MAX_RATIO,
        cfg!(not(coverage)),
        "fireflies_live_advance_cost",
    ) {
        panic!("{msg}");
    }
    if cfg!(not(coverage)) {
        assert!(
            per_advance_ms <= TARGET_ADVANCE_MS,
            "expected <= {TARGET_ADVANCE_MS} ms per live advance, got {per_advance_ms:.4} ms"
        );
    }
}

/// Diagnostic breakdown printing per-phase wall time across 120 warm live
/// frames of the 240-firefly `Waves` preset (swarm substeps, history ring,
/// ground-height cache, flash binning, cluster firelights, breeze bake, encode).
#[test]
#[ignore = "profile_breakdown"]
fn fireflies_advance_phase_breakdown() {
    use std::time::Instant;

    const FRAMES: usize = 120;
    let cfg = PresetKind::Waves.default_config();
    let mut scene = MeadowScene::from_config(PresetKind::Waves, cfg, 32).expect("waves scene");
    for _ in 0..60 {
        scene.advance(1.0 / 60.0).expect("warm");
    }

    let mut scratch = SwarmVisualScratch::with_capacity(scene.swarm.len());
    let mut history = HistoryRing::new();
    let color = firefly_rgb();
    let (mut t_swarm, mut t_hist, mut t_height, mut t_bins, mut t_lights, mut t_breeze, mut t_enc) =
        (0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0);

    for _ in 0..FRAMES {
        let t0 = Instant::now();
        scene.swarm.try_step(Seconds(SUBSTEP_S)).expect("step1");
        scene.swarm.try_step(Seconds(SUBSTEP_S)).expect("step2");
        scene.time_s += 2.0 * SUBSTEP_S;
        t_swarm += t0.elapsed().as_secs_f64() * 1e3;

        let t1 = Instant::now();
        history.push(crate::readouts::sample_history(&scene.swarm));
        t_hist += t1.elapsed().as_secs_f64() * 1e3;

        let t2 = Instant::now();
        scratch.sync_ground_heights(scene.swarm.positions());
        t_height += t2.elapsed().as_secs_f64() * 1e3;

        let t3 = Instant::now();
        bin_flashes_with_ground_into(&scene.swarm, &scratch.cached_ground_y, &mut scratch.bins);
        t_bins += t3.elapsed().as_secs_f64() * 1e3;

        let t4 = Instant::now();
        firelight_into(&scene.swarm, FIELD_SIZE, color, &mut scratch.lights);
        t_lights += t4.elapsed().as_secs_f64() * 1e3;

        let t5 = Instant::now();
        sync_breeze_to_scene(&mut scene.scene, scene.time_s, &mut scratch);
        t_breeze += t5.elapsed().as_secs_f64() * 1e3;

        let t6 = Instant::now();
        std::hint::black_box(scene.encode(720, 450));
        t_enc += t6.elapsed().as_secs_f64() * 1e3;
    }

    let n = FRAMES as f64;
    std::eprintln!(
        "fireflies_advance_phase_breakdown (ms/frame over {FRAMES}): swarm={:.4} hist={:.4} height={:.4} bins={:.4} firelight={:.4} breeze={:.4} encode={:.4}",
        t_swarm / n,
        t_hist / n,
        t_height / n,
        t_bins / n,
        t_lights / n,
        t_breeze / n,
        t_enc / n
    );
}

/// Verifies `HistoryRing` preserves chronological order across empty, partial,
/// exact-capacity, and wrapped states while never exceeding `HISTORY_CAPACITY`.
#[test]
fn history_ring_preserves_chronological_order_and_bounds_capacity() {
    let mut ring = HistoryRing::new();
    assert_eq!(ring.as_slices(), (&[][..], &[][..]));

    // Partial fill before wrap-around.
    for i in 0..5 {
        ring.push([i as f64, 0.1, 0.2, 1.0]);
    }
    let (a, b) = ring.as_slices();
    assert_eq!(a.len(), 5);
    assert!(b.is_empty());
    assert_eq!(a[0][0], 0.0);
    assert_eq!(a[4][0], 4.0);

    // Fill to exact capacity and verify zero wrap split.
    for i in 5..HISTORY_CAPACITY {
        ring.push([i as f64, 0.1, 0.2, 1.0]);
    }
    let (a, b) = ring.as_slices();
    assert_eq!(a.len(), HISTORY_CAPACITY);
    assert!(b.is_empty());

    // Push past capacity twice; chronological order stays strictly consecutive with zero allocations.
    let (allocs, ()) = count_allocations(|| {
        for i in HISTORY_CAPACITY..(HISTORY_CAPACITY * 2 + 17) {
            ring.push([i as f64, 0.1, 0.2, 1.0]);
        }
    });
    assert_eq!(allocs, 0);
    let (first, second) = ring.as_slices();
    assert_eq!(first.len() + second.len(), HISTORY_CAPACITY);
    let all: Vec<f64> = first.iter().chain(second.iter()).map(|r| r[0]).collect();
    let expected_start = (HISTORY_CAPACITY + 17) as f64;
    assert_eq!(all[0], expected_start);
    assert_eq!(
        all[HISTORY_CAPACITY - 1],
        expected_start + (HISTORY_CAPACITY - 1) as f64
    );
}

/// Verifies `firelight_into` handles invalid/dark inputs, matches `firelight`
/// identically on active clusters, and reuses caller-owned light storage with
/// zero heap allocations.
#[test]
fn firelight_into_reuses_buffer_and_matches_firelight() {
    let color = firefly_rgb();
    let mut out = Vec::with_capacity(MAX_FIRELIGHTS);

    // Dark swarm and invalid field sizes clear output to empty.
    let mut swarm = build_swarm(&PresetKind::Waves.default_config(), FIELD_SIZE).expect("swarm");
    firelight_into(&swarm, 0.0, color, &mut out);
    assert!(out.is_empty());
    firelight_into(&swarm, f64::NAN, color, &mut out);
    assert!(out.is_empty());
    firelight_into(&swarm, FIELD_SIZE, color, &mut out);
    assert!(out.is_empty());

    // Advance until active firefly clusters illuminate the meadow.
    for _ in 0..240 {
        swarm.try_step(Seconds(SUBSTEP_S)).expect("step");
    }
    let expected = firelight(&swarm, FIELD_SIZE, color);
    let (allocs, ()) = count_allocations(|| {
        firelight_into(&swarm, FIELD_SIZE, color, &mut out);
        firelight_into(&swarm, FIELD_SIZE, color, &mut out);
    });
    assert_eq!(allocs, 0, "firelight_into allocated {allocs}x on warm Vec");
    assert_eq!(out.len(), expected.len());
    assert!(out.len() <= MAX_FIRELIGHTS);
    assert_eq!(out, expected);
}

/// Verifies `bin_flashes_into` and `bin_flashes_with_ground_into` partition
/// every fly accurately, apply exact ground elevation offsets, and reuse bin
/// capacity across frames with zero allocations.
#[test]
fn bin_flashes_into_and_with_ground_into_reuse_bins() {
    let mut swarm = build_swarm(&PresetKind::Dusk.default_config(), FIELD_SIZE).expect("swarm");
    for _ in 0..180 {
        swarm.try_step(Seconds(SUBSTEP_S)).expect("step");
    }
    let n = swarm.len();
    let mut bins: [Vec<Vec3>; NUM_BRIGHTNESS_BINS] =
        core::array::from_fn(|_| Vec::with_capacity(n));
    let ground_y: Vec<f64> = swarm
        .positions()
        .iter()
        .map(|p| meadow_height(p.x, p.z))
        .collect();

    let reference = bin_flashes(&swarm);
    let (allocs, ()) = count_allocations(|| {
        bin_flashes_into(&swarm, &mut bins);
        assert_eq!(bins, reference);
        bin_flashes_with_ground_into(&swarm, &ground_y, &mut bins);
    });
    assert_eq!(allocs, 0);

    let total: usize = bins.iter().map(Vec::len).sum();
    assert_eq!(total, n);
    for (bin_with_ground, ref_bin) in bins.iter().zip(reference.iter()) {
        assert_eq!(bin_with_ground.len(), ref_bin.len());
        for (&lifted, &raw) in bin_with_ground.iter().zip(ref_bin.iter()) {
            assert_eq!(lifted.x.to_bits(), raw.x.to_bits());
            assert_eq!(lifted.z.to_bits(), raw.z.to_bits());
            assert_eq!(
                lifted.y.to_bits(),
                (raw.y + meadow_height(raw.x, raw.z)).to_bits()
            );
        }
    }
}

/// Verifies `SwarmVisualScratch` caches per-fly `meadow_height` bit-identically,
/// invalidates moved or resized swarms, pre-reserves dynamic scene buffers, and
/// skips redundant breeze texel rebakes at unchanged timestamps.
#[test]
fn swarm_visual_scratch_caches_ground_heights_and_lazy_breeze() {
    let mut positions = vec![
        Vec3::new(-12.0, 1.0, 7.0),
        Vec3::new(0.2, 1.2, -4.0),
        Vec3::new(18.5, 0.9, 14.0),
    ];
    let mut scratch = SwarmVisualScratch::with_capacity(positions.len());
    scratch.sync_ground_heights(&positions);
    for (i, &p) in positions.iter().enumerate() {
        assert_eq!(
            scratch.cached_ground_y[i].to_bits(),
            meadow_height(p.x, p.z).to_bits()
        );
    }

    // Stationary hit allocates nothing and preserves heights.
    let (allocs, ()) = count_allocations(|| {
        scratch.sync_ground_heights(&positions);
    });
    assert_eq!(allocs, 0);

    // Moving one fly refreshes only that entry bit-identically.
    positions[1] = Vec3::new(9.5, 1.2, -11.0);
    let (move_allocs, ()) = count_allocations(|| {
        scratch.sync_ground_heights(&positions);
    });
    assert_eq!(move_allocs, 0);
    assert_eq!(
        scratch.cached_ground_y[1].to_bits(),
        meadow_height(9.5, -11.0).to_bits()
    );

    // Resizing the swarm rebuilds the table cleanly.
    positions.push(Vec3::new(-28.0, 1.1, 20.0));
    scratch.sync_ground_heights(&positions);
    assert_eq!(scratch.cached_ground_y.len(), 4);
    assert_eq!(
        scratch.cached_ground_y[3].to_bits(),
        meadow_height(-28.0, 20.0).to_bits()
    );

    // Lazy breeze sync updates once per distinct timestamp and skips duplicates.
    let mut scene =
        MeadowScene::from_config(PresetKind::Dusk, PresetKind::Dusk.default_config(), 16)
            .expect("dusk");
    reserve_dynamic_buffers(&mut scene.scene, [0, 1, 2, 3, 4, 5, 6, 7], 8, 240);
    assert!(scene.scene.lights.capacity() > MAX_FIRELIGHTS);

    sync_breeze_to_scene(&mut scene.scene, 1.5, &mut scratch);
    let first_texels = scene.scene.grass.as_ref().unwrap().bend_texels.clone();
    let (breeze_allocs, ()) = count_allocations(|| {
        sync_breeze_to_scene(&mut scene.scene, 1.5, &mut scratch);
    });
    assert_eq!(breeze_allocs, 0);
    assert_eq!(
        scene.scene.grass.as_ref().unwrap().bend_texels,
        first_texels
    );

    sync_breeze_to_scene(&mut scene.scene, 2.75, &mut scratch);
    assert_ne!(
        scene.scene.grass.as_ref().unwrap().bend_texels,
        first_texels
    );
}
