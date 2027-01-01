//! Acceptance and performance-ratio tests for dunes boot optimization:
//! - `dunes_boot_matches_legacy_boot` (all 4 presets + `setMaterial`/`setWind` hashes)
//! - `dunes_warm_field_matches_legacy_warm_field` (all 4 presets + 48 live hours)
//! - `dunes_boot_phase_breakdown` (`#[ignore]`)
//! - `dunes_boot_cost_ratio` (`#[ignore = "same_run_ratio"]`, `<= 0.5`)

use std::time::Instant;
use std::vec;
use std::vec::Vec;

use simbiguity_aeolian::{
    saltation_hop_cells, threshold_friction_velocity, volumetric_flux, AeolianError, BoundaryMode,
    DuneField,
};
use simbiguity_core::timing::{check_ratio_budget, measure_interleaved_ratio};
use simbiguity_core::Rng;
use simbiguity_math::float::{clamp_f64, cos, exp, floor, sin, sqrt};
use simbiguity_math::{Mat4, Vec3};
use simbiguity_render::{
    attach_layered_ground, eval_ground_layers, ClipmapConfig, GroundFieldSample,
    GroundLayerWeights, Heightfield, Look, Maps, Material, Scene,
};

use crate::geometry::{
    bake_dune_texture, build_saltation_ribbons, build_snow_fence_mesh, create_dune_texture,
    create_fence_wood_texture,
};
use crate::ground::DunesGroundHeightfield;
use crate::presets::{
    build_preset_field, seed_preset_heights, wind_dir_from_deg, MaterialKind, SceneKind,
    CELL_SIZE_M, GRID_N, METRES_PER_UNIT, VERTICAL_EXAGGERATION, WORLD_SPAN_M,
};
use crate::scene::{apply_sky_and_lights, ribbon_material, AeolianView};

/// Pre-optimization `DunesGroundHeightfield` reference (no `full_sand_weights`
/// shortcut, no 1-slot/512-slot height cache, always samples bedrock + `sqrt`).
struct LegacyDunesGroundHeightfield<'a> {
    field: &'a DuneField,
    material_kind: MaterialKind,
}

impl<'a> LegacyDunesGroundHeightfield<'a> {
    fn sample_grid(arr: &[f64], u: f64, v: f64) -> f64 {
        let max_idx = GRID_N - 1;
        let max_f = max_idx as f64;
        let gx = clamp_f64(u * max_f, 0.0, max_f);
        let gz = clamp_f64(v * max_f, 0.0, max_f);
        let x0 = (gx as usize).min(max_idx);
        let z0 = (gz as usize).min(max_idx);
        let x1 = (x0 + 1).min(max_idx);
        let z1 = (z0 + 1).min(max_idx);
        let tx = gx - x0 as f64;
        let tz = gz - z0 as f64;
        let a = arr[z0 * GRID_N + x0];
        let b = arr[z0 * GRID_N + x1];
        let c = arr[z1 * GRID_N + x0];
        let d = arr[z1 * GRID_N + x1];
        (a + (b - a) * tx) * (1.0 - tz) + (c + (d - c) * tx) * tz
    }

    fn sample_state(&self, rx: f64, rz: f64) -> (f64, f64, bool) {
        let half = 0.5 * WORLD_SPAN_M;
        let wx = rx * METRES_PER_UNIT + half;
        let wz = rz * METRES_PER_UNIT + half;
        let inside = (0.0..=WORLD_SPAN_M).contains(&wx) && (0.0..=WORLD_SPAN_M).contains(&wz);
        let u = clamp_f64(wx / WORLD_SPAN_M, 0.0, 1.0);
        let v = clamp_f64(wz / WORLD_SPAN_M, 0.0, 1.0);
        let sand = Self::sample_grid(self.field.sand_depths(), u, v);
        let total = Self::sample_grid(self.field.bedrock(), u, v) + sand;
        let base_y = (total * VERTICAL_EXAGGERATION) / METRES_PER_UNIT;
        if !inside {
            let cx = clamp_f64(wx, 0.0, WORLD_SPAN_M);
            let cz = clamp_f64(wz, 0.0, WORLD_SPAN_M);
            let ox = (wx - cx) / METRES_PER_UNIT;
            let oz = (wz - cz) / METRES_PER_UNIT;
            let dist = sqrt(ox * ox + oz * oz);
            let fade = clamp_f64(dist / 6.0, 0.0, 1.0);
            let swells =
                (0.55 * sin(rx * 0.14 + rz * 0.09) + 0.35 * cos(rx * 0.23 - rz * 0.16)) * fade;
            return ((base_y + swells).clamp(-1.5, 10.0), sand.max(0.25), false);
        }
        (base_y, sand, true)
    }
}

impl Heightfield for LegacyDunesGroundHeightfield<'_> {
    fn height_at(&self, x: f64, z: f64) -> f64 {
        self.sample_state(x, z).0
    }

    fn ground_layers_at(&self, x: f64, z: f64, spacing: f64) -> Option<GroundLayerWeights> {
        let (y, depth, _) = self.sample_state(x, z);
        let s = spacing.max(0.05);
        let hx = (self.height_at(x + s, z) - self.height_at(x - s, z)) / (2.0 * s);
        let hz = (self.height_at(x, z + s) - self.height_at(x, z - s)) / (2.0 * s);
        let n = Vec3::new(-hx, 1.0, -hz).normalize().unwrap_or(Vec3::Y);
        let slope = sqrt((1.0 - n.y * n.y).max(0.0)) as f32;

        if self.material_kind.is_snow() {
            Some(eval_ground_layers(&GroundFieldSample {
                elevation: (y as f32) * 20.0 + 180.0,
                slope: (slope * 0.85).clamp(0.0, 0.72),
                moisture: 0.35,
                snow_depth_m: (depth as f32 * 2.2).max(0.0),
                sediment: 0.35,
                ..GroundFieldSample::default()
            }))
        } else {
            let sand_cover = clamp_f64(depth / 0.10, 0.18, 1.0) as f32;
            Some(eval_ground_layers(&GroundFieldSample {
                elevation: (y as f32) * 18.0 + 125.0,
                slope: (slope * 0.65).clamp(0.0, 0.55),
                moisture: 0.06,
                sand_cover,
                sediment: 0.75,
                ..GroundFieldSample::default()
            }))
        }
    }
}

/// Pre-optimization `seed_preset_heights` reference.
fn legacy_seed_preset_heights(kind: SceneKind) -> (Vec<f64>, Vec<f64>) {
    let n = GRID_N * GRID_N;
    let mut heights = vec![0.0; n];
    let mut obstacles = vec![0.0; n];
    let mut rng = Rng::new(kind.seed());

    match kind {
        SceneKind::Barchans => {
            for iz in 0..GRID_N {
                for ix in 0..GRID_N {
                    let x = ix as f64;
                    let z = iz as f64;
                    let noise = 0.02 * (rng.next_f64() - 0.5);
                    let ripple = 0.04 * sin(x * 0.35 + 0.25 * sin(z * 0.16));
                    let mut h = (0.20 + ripple + noise).max(0.06);
                    for &(cx, cz, amp, sx, sz) in &[
                        (18.0_f64, 20.0_f64, 2.4_f64, 8.5_f64, 8.0_f64),
                        (42.0, 42.0, 2.8, 9.5, 9.0),
                        (16.0, 48.0, 1.9, 7.5, 7.0),
                        (46.0, 16.0, 2.0, 8.0, 7.5),
                    ] {
                        let dx = (x - cx) / sx;
                        let dz = (z - cz) / sz;
                        h += amp * exp(-(dx * dx + dz * dz));
                    }
                    heights[iz * GRID_N + ix] = h;
                }
            }
        }
        SceneKind::BelowThreshold => {
            for iz in 0..GRID_N {
                for ix in 0..GRID_N {
                    let x = ix as f64;
                    let z = iz as f64;
                    let mut h = 0.18 + 0.04 * sin(x * 0.40 + 0.25 * cos(z * 0.2));
                    for &(cx, cz, amp, sx, sz) in &[
                        (24.0_f64, 30.0_f64, 2.9_f64, 10.0_f64, 9.5_f64),
                        (46.0, 22.0, 2.1, 8.5, 8.0),
                        (44.0, 46.0, 2.0, 8.5, 7.5),
                    ] {
                        let dx = (x - cx) / sx;
                        let dz = (z - cz) / sz;
                        h += amp * exp(-(dx * dx + dz * dz));
                    }
                    heights[iz * GRID_N + ix] = h;
                }
            }
        }
        SceneKind::SnowFence => {
            for iz in 0..GRID_N {
                for ix in 0..GRID_N {
                    let jitter = 0.015 * (rng.next_f64() - 0.5);
                    heights[iz * GRID_N + ix] = 0.80 + jitter;
                    if ix == 22 && (12..=52).contains(&iz) {
                        obstacles[iz * GRID_N + ix] = 2.6;
                    }
                }
            }
        }
        SceneKind::WindReversal => {
            for iz in 0..GRID_N {
                for ix in 0..GRID_N {
                    let x = ix as f64;
                    let z = iz as f64;
                    let mut h = 0.20 + 0.02 * (rng.next_f64() - 0.5);
                    for &(cx, cz, amp, sx, sz) in &[
                        (22.0_f64, 32.0_f64, 3.1_f64, 9.5_f64, 14.5_f64),
                        (45.0, 32.0, 2.7, 9.0, 13.5),
                    ] {
                        let dx = (x - cx) / sx;
                        let dz = (z - cz) / sz;
                        h += amp * exp(-(dx * dx + dz * dz));
                    }
                    heights[iz * GRID_N + ix] = h;
                }
            }
        }
    }

    (heights, obstacles)
}

/// Pre-optimization `build_preset_field` + looped `DuneField::advance`
/// reference matching HEAD `25f90759d`.
fn legacy_build_preset_field(
    kind: SceneKind,
    mat_kind: MaterialKind,
    u_star: f64,
    from_deg: f64,
) -> Result<(DuneField, Vec<f64>), AeolianError> {
    let (heights, obstacles) = legacy_seed_preset_heights(kind);
    let mut field = DuneField::new(
        GRID_N,
        GRID_N,
        &heights,
        CELL_SIZE_M,
        mat_kind.to_grain_material(),
    )?
    .with_boundary(BoundaryMode::Periodic)
    .with_obstacles(&obstacles)?
    .with_seed(kind.seed());

    match kind {
        SceneKind::Barchans => {
            field.set_wind_direction(wind_dir_from_deg(270.0))?;
            field.set_uniform_friction_velocity(u_star)?;
            for _ in 0..28 {
                field.advance(43_200.0);
                let _ = core::hint::black_box(field.max_slope_deg());
            }
            field.set_wind_direction(wind_dir_from_deg(from_deg))?;
        }
        SceneKind::BelowThreshold => {
            field.set_wind_direction(wind_dir_from_deg(270.0))?;
            field.set_uniform_friction_velocity(0.48)?;
            for _ in 0..24 {
                field.advance(43_200.0);
                let _ = core::hint::black_box(field.max_slope_deg());
            }
            let sculpted = field.sand_depths().to_vec();
            field = DuneField::new(
                GRID_N,
                GRID_N,
                &sculpted,
                CELL_SIZE_M,
                mat_kind.to_grain_material(),
            )?
            .with_boundary(BoundaryMode::Periodic)
            .with_seed(kind.seed());
            field.set_wind_direction(wind_dir_from_deg(from_deg))?;
            field.set_uniform_friction_velocity(u_star)?;
        }
        SceneKind::SnowFence => {
            field.set_wind_direction(wind_dir_from_deg(from_deg))?;
            field.set_uniform_friction_velocity(u_star)?;
            for _ in 0..10 {
                field.advance(7_200.0);
            }
        }
        SceneKind::WindReversal => {
            field.set_wind_direction(wind_dir_from_deg(270.0))?;
            field.set_uniform_friction_velocity(0.50)?;
            for _ in 0..24 {
                field.advance(43_200.0);
            }
            field.set_wind_direction(wind_dir_from_deg(from_deg))?;
            field.set_uniform_friction_velocity(u_star)?;
            for _ in 0..6 {
                field.advance(43_200.0);
            }
        }
    }
    Ok((field, obstacles))
}

/// Pre-optimization `AeolianView::new` reference for bit-exactness and timing
/// comparisons (`legacy_new`).
fn legacy_new(kind: SceneKind) -> Result<AeolianView, AeolianError> {
    let material_kind = kind.default_material_kind();
    let u_star = kind.default_u_star();
    let from_deg = kind.default_from_deg();
    let (field, obstacles) = legacy_build_preset_field(kind, material_kind, u_star, from_deg)?;
    let initial_volume_m3 = field.total_volume_m3();

    let mut scene = Scene::new();
    apply_sky_and_lights(&mut scene, material_kind, 1);
    Look::realistic().apply_to_scene(&mut scene);

    let clip_cfg = ClipmapConfig {
        grid_size: 36,
        levels: 5,
        base_spacing: 0.48,
        min_height: -2.0,
        max_height: 12.0,
    };
    attach_layered_ground(&mut scene, clip_cfg, 280.0, 0.58, 64, 128, 707);

    let dune_tex = create_dune_texture(&mut scene);
    let ribbon_mesh = scene.add_mesh(build_saltation_ribbons(&field, 0.0));
    scene.dynamic_meshes.push(ribbon_mesh);

    let ribbon_mat = ribbon_material(material_kind);
    let ribbon_node = scene.add_node(ribbon_mesh, Mat4::IDENTITY, ribbon_mat);

    if kind.has_fence() {
        let fence_tex = create_fence_wood_texture(&mut scene);
        let fence_mesh = scene.add_mesh(build_snow_fence_mesh(&obstacles));
        let fence_maps = Maps {
            albedo: Some(fence_tex),
            ..Maps::NONE
        };
        let fence_mat = Material::textured(fence_maps, 0.85, 0.0);
        scene.add_node(fence_mesh, Mat4::IDENTITY, fence_mat);
    }

    {
        let hf = LegacyDunesGroundHeightfield {
            field: &field,
            material_kind,
        };
        if let Some(t) = scene.terrain.as_mut() {
            t.clipmap.update_layered(0.0, 0.0, &hf);
        }
    }

    bake_dune_texture(&mut scene, dune_tex, &field, material_kind);

    Ok(AeolianView::from_boot_parts(
        kind,
        material_kind,
        u_star,
        from_deg,
        field,
        initial_volume_m3,
        scene,
        dune_tex,
        ribbon_mesh,
        ribbon_node,
    ))
}

/// Plan acceptance (`dunes_boot_matches_legacy_boot`): verifies bit-identical
/// fingerprint, encoded frame words, dune texture bytes, ribbon mesh buffers,
/// and readout JSON across all four presets plus shared-link `setMaterial` and
/// `setWind` overrides.
#[test]
fn dunes_boot_matches_legacy_boot() {
    type BootCase = (
        SceneKind,
        Option<MaterialKind>,
        Option<(f64, f64)>,
        &'static str,
    );
    let cases: &[BootCase] = &[
        (SceneKind::Barchans, None, None, "default"),
        (SceneKind::BelowThreshold, None, None, "default"),
        (SceneKind::SnowFence, None, None, "default"),
        (SceneKind::WindReversal, None, None, "default"),
        (
            SceneKind::Barchans,
            Some(MaterialKind::FreshSnow),
            Some((0.55, 135.0)),
            "hash snow+wind",
        ),
        (
            SceneKind::SnowFence,
            Some(MaterialKind::OldSnow),
            Some((0.62, 225.0)),
            "hash old-snow+wind",
        ),
        (
            SceneKind::WindReversal,
            Some(MaterialKind::FineSand),
            Some((0.44, 315.0)),
            "hash fine-sand+wind",
        ),
    ];

    let mut diffs = 0usize;
    for &(kind, mat_override, wind_override, label) in cases {
        let mut fast = AeolianView::new(kind).expect("fast new");
        let mut legacy = legacy_new(kind).expect("legacy new");

        if let Some(m) = mat_override {
            fast.set_material(m).expect("fast set_material");
            legacy.set_material(m).expect("legacy set_material");
        }
        if let Some((u, deg)) = wind_override {
            fast.set_wind(u, deg).expect("fast set_wind");
            legacy.set_wind(u, deg).expect("legacy set_wind");
        }

        if fast.fingerprint() != legacy.fingerprint() {
            diffs += 1;
        }
        assert_eq!(
            fast.fingerprint(),
            legacy.fingerprint(),
            "fingerprint mismatch on {kind:?} ({label})"
        );

        let fast_len = fast.encode(640, 480);
        let legacy_len = legacy.encode(640, 480);
        assert_eq!(fast_len, legacy_len);
        if fast.encoded_words() != legacy.encoded_words() {
            diffs += 1;
        }
        assert_eq!(
            fast.encoded_words(),
            legacy.encoded_words(),
            "frame words mismatch on {kind:?} ({label})"
        );

        let fast_tex = &fast.scene.textures[fast.dune_tex_id().0 as usize].pixels;
        let legacy_tex = &legacy.scene.textures[legacy.dune_tex_id().0 as usize].pixels;
        if fast_tex != legacy_tex {
            diffs += 1;
        }
        assert_eq!(
            fast_tex, legacy_tex,
            "dune texture bytes mismatch on {kind:?} ({label})"
        );

        let fast_rib = &fast.scene.meshes[fast.ribbon_mesh_id().0 as usize];
        let legacy_rib = &legacy.scene.meshes[legacy.ribbon_mesh_id().0 as usize];
        if fast_rib.vertices != legacy_rib.vertices
            || fast_rib.surface != legacy_rib.surface
            || fast_rib.indices != legacy_rib.indices
        {
            diffs += 1;
        }
        assert_eq!(
            fast_rib.vertices, legacy_rib.vertices,
            "ribbon vertices mismatch on {kind:?} ({label})"
        );
        assert_eq!(
            fast_rib.indices, legacy_rib.indices,
            "ribbon indices mismatch on {kind:?} ({label})"
        );

        if fast.readout_text() != legacy.readout_text() {
            diffs += 1;
        }
        assert_eq!(
            fast.readout_text(),
            legacy.readout_text(),
            "readout text mismatch on {kind:?} ({label})"
        );
    }
    assert_eq!(diffs, 0);
}

/// Plan acceptance (`dunes_warm_field_matches_legacy_warm_field`): verifies
/// zero differing height words after each preset's warm-up AND after 48 live
/// hours of stepping (`8 × 6 h`).
#[test]
fn dunes_warm_field_matches_legacy_warm_field() {
    let mut diffs = 0usize;
    for kind in [
        SceneKind::Barchans,
        SceneKind::BelowThreshold,
        SceneKind::SnowFence,
        SceneKind::WindReversal,
    ] {
        let mat = kind.default_material_kind();
        let u_star = kind.default_u_star();
        let from_deg = kind.default_from_deg();

        let (mut fast, _) =
            build_preset_field(kind, mat, u_star, from_deg).expect("fast preset field");
        let (mut legacy, _) =
            legacy_build_preset_field(kind, mat, u_star, from_deg).expect("legacy preset field");

        for (a, b) in fast.sand_depths().iter().zip(legacy.sand_depths()) {
            if a.to_bits() != b.to_bits() {
                diffs += 1;
            }
        }
        assert_eq!(diffs, 0, "warm-up heights differed on {kind:?}");

        // Step 48 live hours (8 × 6 h, matching the demo's LIVE_STEP_HOURS cadence).
        for _ in 0..8 {
            fast.advance(6.0 * 3600.0);
            legacy.advance_scalar(6.0 * 3600.0);
        }
        for (a, b) in fast.sand_depths().iter().zip(legacy.sand_depths()) {
            if a.to_bits() != b.to_bits() {
                diffs += 1;
            }
        }
        assert_eq!(diffs, 0, "post-48h live heights differed on {kind:?}");
    }
    assert_eq!(diffs, 0);
}

struct WarmupBreakdown {
    advances: usize,
    total_substeps: usize,
    flat_x_advances: usize,
    general_advances: usize,
}

fn measure_warmup_substeps_and_paths(
    kind: SceneKind,
    mat: MaterialKind,
    u_star: f64,
    from_deg: f64,
) -> WarmupBreakdown {
    let grain = mat.to_grain_material();
    let u_t = threshold_friction_velocity(&grain);
    let has_obstacles = kind.has_fence();
    let segments: Vec<(usize, f64, f64, f64)> = match kind {
        SceneKind::Barchans => vec![(28, 43_200.0, u_star, 270.0)],
        SceneKind::BelowThreshold => vec![(24, 43_200.0, 0.48, 270.0)],
        SceneKind::SnowFence => vec![(10, 7_200.0, u_star, from_deg)],
        SceneKind::WindReversal => {
            vec![(24, 43_200.0, 0.50, 270.0), (6, 43_200.0, u_star, from_deg)]
        }
    };
    let mut out = WarmupBreakdown {
        advances: 0,
        total_substeps: 0,
        flat_x_advances: 0,
        general_advances: 0,
    };
    let slab_limit = 0.25 * CELL_SIZE_M;
    for (count, dt, seg_u_star, seg_deg) in segments {
        let dir = wind_dir_from_deg(seg_deg);
        let substeps_per_advance = if seg_u_star < u_t || u_t <= 0.0 {
            0
        } else {
            let qv = volumetric_flux(&grain, seg_u_star);
            let hop = saltation_hop_cells(&grain, seg_u_star).max(1) as f64;
            let max_slab = (qv * dt * grain.p_deposit_bed) / (hop * CELL_SIZE_M);
            if max_slab > slab_limit {
                ((floor(max_slab / slab_limit) as usize) + 1).min(32)
            } else {
                1
            }
        };
        let takes_flat_x = !has_obstacles && dir.y.abs() <= 1e-12;
        for _ in 0..count {
            out.advances += 1;
            out.total_substeps += substeps_per_advance;
            if takes_flat_x {
                out.flat_x_advances += 1;
            } else {
                out.general_advances += 1;
            }
        }
    }
    out
}

/// Diagnostic phase breakdown of `AeolianView::new` across all four presets,
/// printing per-phase milliseconds, summed warm-up substeps, per-advance fast
/// vs general path counts, and legacy total.
#[test]
#[ignore]
fn dunes_boot_phase_breakdown() {
    for kind in [
        SceneKind::Barchans,
        SceneKind::BelowThreshold,
        SceneKind::SnowFence,
        SceneKind::WindReversal,
    ] {
        let mat = kind.default_material_kind();
        let u_star = kind.default_u_star();
        let from_deg = kind.default_from_deg();
        let warm_stats = measure_warmup_substeps_and_paths(kind, mat, u_star, from_deg);

        let t0 = Instant::now();
        let (_seed_h, _obs) = seed_preset_heights(kind);
        let seed_ms = t0.elapsed().as_secs_f64() * 1e3;

        let t1 = Instant::now();
        let (field, _obs) = build_preset_field(kind, mat, u_star, from_deg).expect("field");
        let build_field_ms = t1.elapsed().as_secs_f64() * 1e3;

        let t1b = Instant::now();
        let (_leg_field, _) =
            legacy_build_preset_field(kind, mat, u_star, from_deg).expect("leg field");
        let legacy_field_ms = t1b.elapsed().as_secs_f64() * 1e3;

        let t2 = Instant::now();
        let mut scene = Scene::new();
        apply_sky_and_lights(&mut scene, mat, 1);
        Look::realistic().apply_to_scene(&mut scene);
        let sky_ms = t2.elapsed().as_secs_f64() * 1e3;

        let t3 = Instant::now();
        let clip_cfg = ClipmapConfig {
            grid_size: 36,
            levels: 5,
            base_spacing: 0.48,
            min_height: -2.0,
            max_height: 12.0,
        };
        attach_layered_ground(&mut scene, clip_cfg, 280.0, 0.58, 64, 128, 707);
        let attach_ms = t3.elapsed().as_secs_f64() * 1e3;

        let t4 = Instant::now();
        let hf = DunesGroundHeightfield::new(&field, mat);
        if let Some(t) = scene.terrain.as_mut() {
            t.clipmap.update_layered(0.0, 0.0, &hf);
        }
        let clipmap_ms = t4.elapsed().as_secs_f64() * 1e3;

        let t4b = Instant::now();
        let leg_hf = LegacyDunesGroundHeightfield {
            field: &field,
            material_kind: mat,
        };
        if let Some(t) = scene.terrain.as_mut() {
            t.clipmap.invalidate();
            t.clipmap.update_layered(0.0, 0.0, &leg_hf);
        }
        let legacy_clipmap_ms = t4b.elapsed().as_secs_f64() * 1e3;

        let t5 = Instant::now();
        let dune_tex = create_dune_texture(&mut scene);
        bake_dune_texture(&mut scene, dune_tex, &field, mat);
        let tex_ms = t5.elapsed().as_secs_f64() * 1e3;

        let t5b = Instant::now();
        let _rib = build_saltation_ribbons(&field, 0.0);
        let rib_ms = t5b.elapsed().as_secs_f64() * 1e3;

        let t6 = Instant::now();
        let mut view = AeolianView::new(kind).expect("new");
        let new_ms = t6.elapsed().as_secs_f64() * 1e3;

        let t6b = Instant::now();
        let _ = core::hint::black_box(view.refresh_readouts());
        let readouts_ms = t6b.elapsed().as_secs_f64() * 1e3;

        let t7 = Instant::now();
        let _ = core::hint::black_box(view.encode(640, 480));
        let encode_ms = t7.elapsed().as_secs_f64() * 1e3;

        let t8 = Instant::now();
        let leg = legacy_new(kind).expect("legacy");
        let legacy_ms = t8.elapsed().as_secs_f64() * 1e3;
        assert_eq!(view.fingerprint(), leg.fingerprint());

        std::eprintln!(
            "DUNES_BOOT_PHASE_BREAKDOWN [{kind:?}]:\n  \
             seed={seed_ms:.3}ms  build+warm={build_field_ms:.3}ms(leg={legacy_field_ms:.3}ms, advances={}, substeps={}, advance_flat_x_uniform={}, advance_general={})\n  \
             sky={sky_ms:.3}ms  attach={attach_ms:.3}ms  clipmap={clipmap_ms:.3}ms(leg={legacy_clipmap_ms:.3}ms)  \
             tex={tex_ms:.3}ms  ribbons={rib_ms:.3}ms  readouts={readouts_ms:.3}ms  encode={encode_ms:.3}ms\n  \
             new={new_ms:.3}ms  legacy={legacy_ms:.3}ms  ratio={:.3}x",
            warm_stats.advances,
            warm_stats.total_substeps,
            warm_stats.flat_x_advances,
            warm_stats.general_advances,
            new_ms / legacy_ms
        );
    }
}

/// Plan acceptance (`dunes_boot_cost_ratio <= 0.5`): verifies the interleaved
/// median native ratio of `AeolianView::new(Barchans)` to `legacy_new(Barchans)`
/// stays at or below `0.5x`.
#[test]
#[ignore = "same_run_ratio"]
fn dunes_boot_cost_ratio() {
    let w_new = AeolianView::new(SceneKind::Barchans).expect("warmup new");
    let w_leg = legacy_new(SceneKind::Barchans).expect("warmup legacy");
    assert_eq!(w_new.fingerprint(), w_leg.fingerprint());

    let measurement = measure_interleaved_ratio(
        9,
        || {
            let v = AeolianView::new(SceneKind::Barchans).expect("new barchans");
            let _ = core::hint::black_box(v.fingerprint());
        },
        || {
            let v = legacy_new(SceneKind::Barchans).expect("legacy barchans");
            let _ = core::hint::black_box(v.fingerprint());
        },
    );
    std::eprintln!(
        "DUNES_BOOT_COST_RATIO: median={:.3}x (range {:.3}x..{:.3}x; new={:.3} ms vs legacy={:.3} ms)",
        measurement.median_ratio,
        measurement.min_ratio,
        measurement.max_ratio,
        measurement.median_subject_ms,
        measurement.median_reference_ms,
    );
    check_ratio_budget(&measurement, 0.5, true, "dunes_boot_cost_ratio")
        .unwrap_or_else(|e| panic!("{e}"));
}
