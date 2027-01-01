//! Boot-path bit-identity, phase-breakdown, and interleaved same-run cost
//! ratio tests comparing [`SurfView::new`] against a faithful pre-change
//! reference boot (`surf_view_new_reference`).

use std::string::String;
use std::time::Instant;
use std::{vec, vec::Vec};

use simbiguity_core::timing::{check_ratio_budget, measure_interleaved_ratio};
use simbiguity_core::{Seconds, Simulation};
use simbiguity_math::{clamp_f64, float, Vec3};
use simbiguity_render::ibl::{
    oct_pyramid_atlas_size, oct_pyramid_mip_rect, sample_oct_pyramid, IBL_MIP_COUNT, IBL_TILE_INNER,
};
use simbiguity_render::{
    Atmosphere, CommandBuffer, Daylight, FrameBuf, LightSource, Look, LookFlags, Scene, Sh9, SkyIbl,
};
use simbiguity_sky::atmosphere::{aerosol_depth, rayleigh_depth, sunlight, WAVELENGTHS};
use simbiguity_surf::{
    SurfError, SurfParams, SurfZone, DEFAULT_BOTTOM_FRICTION, DEFAULT_SEED, MCCOWAN_GAMMA,
};

use crate::lighting::apply_coastal_lighting;
use crate::markers::{DriftBuoy, MAX_SPRAY_INSTANCES};
use crate::presets::{
    build_bathymetry, build_preset_surf, preset_camera, PresetKind, CELL_SIZE_M, DOMAIN_X_M,
    DOMAIN_Z_M, GRID_H, GRID_W,
};
use crate::scene::{
    init_scene_instances, init_scene_meshes, water_texture_hashes, InitialMeshes, SurfView,
};
use crate::textures::{
    bake_beach_textures, bake_beach_textures_cached, create_surf_textures, SurfTexCache,
    SurfTextures,
};
use crate::water_textures::{bake_water_textures, bake_water_textures_cached};

#[allow(clippy::too_many_arguments)]
fn assemble_view(
    kind: PresetKind,
    sim: SurfZone,
    hour: f64,
    scene: Scene,
    sun_dir: Vec3,
    textures: SurfTextures,
    meshes: InitialMeshes,
    spray_idx: usize,
    buoy_idx: usize,
    buoys: Vec<DriftBuoy>,
    water_hashes: [u64; 3],
    tex_cache: SurfTexCache,
) -> SurfView {
    let mut buf = FrameBuf::new();
    buf.offsets.reserve(MAX_SPRAY_INSTANCES);
    let mut view = SurfView {
        kind,
        sim,
        hour,
        scene,
        camera: preset_camera(kind),
        sun_dir,
        ibl_version: 1,
        textures,
        beach_mesh: meshes.beach_mesh,
        water_mesh: meshes.water_mesh,
        spray_idx,
        buoy_idx,
        buoys,
        mesh_version: 1,
        texture_versions: [1; 5],
        water_hashes,
        water_positions: meshes.water_positions,
        beach_vis_y: meshes.beach_vis_y,
        tex_cache,
        buf,
        out: CommandBuffer::new(),
        text: String::with_capacity(512),
    };
    view.refresh_readouts();
    view
}

fn legacy_oct_decode(uv: [f64; 2]) -> Vec3 {
    let u = uv[0];
    let v = uv[1];
    let mut n = Vec3::new(u, v, 1.0 - u.abs() - v.abs());
    if n.z < 0.0 {
        let ox = (1.0 - n.y.abs()) * if n.x >= 0.0 { 1.0 } else { -1.0 };
        let oy = (1.0 - n.x.abs()) * if n.y >= 0.0 { 1.0 } else { -1.0 };
        n.x = ox;
        n.y = oy;
    }
    n.normalize().unwrap_or(Vec3::Z)
}

fn legacy_basis(n: Vec3) -> (Vec3, Vec3) {
    let up = if n.x.abs() < 0.9 { Vec3::X } else { Vec3::Y };
    let t = n.cross(up).normalize().unwrap_or(Vec3::Z);
    let b = n.cross(t);
    (t, b)
}

fn legacy_van_der_corput(mut bits: u32) -> f64 {
    bits = bits.rotate_right(16);
    bits = ((bits & 0x5555_5555) << 1) | ((bits & 0xAAAA_AAAA) >> 1);
    bits = ((bits & 0x3333_3333) << 2) | ((bits & 0xCCCC_CCCC) >> 2);
    bits = ((bits & 0x0F0F_0F0F) << 4) | ((bits & 0xF0F0_F0F0) >> 4);
    bits = ((bits & 0x00FF_00FF) << 8) | ((bits & 0xFF00_FF00) >> 8);
    f64::from(bits) * (1.0 / 4_294_967_296.0)
}

fn legacy_write_px(buf: &mut [f32], idx: usize, rgb: [f64; 3]) {
    let f = |v: f64| {
        if v.is_finite() {
            clamp_f64(v, 0.0, 60_000.0) as f32
        } else {
            0.0
        }
    };
    buf[idx] = f(rgb[0]);
    buf[idx + 1] = f(rgb[1]);
    buf[idx + 2] = f(rgb[2]);
    buf[idx + 3] = 1.0;
}

fn legacy_wrap_border(buf: &mut [f32], aw: usize, bx: usize, by: usize, inner: usize) {
    let copy = |b: &mut [f32], sx: usize, sy: usize, dx: usize, dy: usize| {
        let s = ((by + sy) * aw + bx + sx) * 4;
        let d = ((by + dy) * aw + bx + dx) * 4;
        let px = [b[s], b[s + 1], b[s + 2], b[s + 3]];
        b[d..d + 4].copy_from_slice(&px);
    };
    for i in 0..inner {
        let mir = inner - 1 - i;
        copy(buf, 1 + mir, 1, 1 + i, 0);
        copy(buf, 1 + mir, inner, 1 + i, inner + 1);
        copy(buf, 1, 1 + mir, 0, 1 + i);
        copy(buf, inner, 1 + mir, inner + 1, 1 + i);
    }
    copy(buf, inner, inner, 0, 0);
    copy(buf, 1, inner, inner + 1, 0);
    copy(buf, inner, 1, 0, inner + 1);
    copy(buf, 1, 1, inner + 1, inner + 1);
}

/// Faithful pre-change `prefilter_ggx_octahedral_pyramid` calling
/// `sample_oct_pyramid` per GGX sample (matches `HEAD` before this plan).
fn prefilter_ggx_octahedral_pyramid_legacy(
    eval: &dyn Fn(Vec3) -> [f64; 3],
    mips: u32,
    top: u32,
) -> (u32, u32, Vec<f32>) {
    let (aw_u, ah_u) = oct_pyramid_atlas_size(mips, top);
    let aw = aw_u as usize;
    let ah = ah_u as usize;
    let mut box_buf = vec![0.0f32; aw * ah * 4];
    let mut out = vec![0.0f32; aw * ah * 4];

    let top_f = f64::from(top);
    for iy in 0..top {
        let v = ((f64::from(iy) + 0.5) / top_f) * 2.0 - 1.0;
        for ix in 0..top {
            let u = ((f64::from(ix) + 0.5) / top_f) * 2.0 - 1.0;
            let c = eval(legacy_oct_decode([u, v]));
            legacy_write_px(
                &mut box_buf,
                ((iy as usize + 1) * aw + ix as usize + 1) * 4,
                c,
            );
        }
    }
    legacy_wrap_border(&mut box_buf, aw, 0, 0, top as usize);
    let tile0 = (top + 2) as usize;
    for y in 0..tile0 {
        let base = y * aw * 4;
        out[base..base + tile0 * 4].copy_from_slice(&box_buf[base..base + tile0 * 4]);
    }
    for m in 1..mips {
        let (sx0, sy0, si, _) = oct_pyramid_mip_rect(top, m - 1);
        let (dx0, dy0, di, _) = oct_pyramid_mip_rect(top, m);
        let (sx0, sy0, si) = (sx0 as usize, sy0 as usize, si as usize);
        let (dx0, dy0, di) = (dx0 as usize, dy0 as usize, di as usize);
        for iy in 0..di {
            for ix in 0..di {
                let mut sum = [0.0f64; 3];
                for tap in 0..4usize {
                    let py = sy0 + 1 + (iy * 2 + (tap >> 1)).min(si - 1);
                    let px = sx0 + 1 + (ix * 2 + (tap & 1)).min(si - 1);
                    let o = (py * aw + px) * 4;
                    for k in 0..3 {
                        sum[k] += f64::from(box_buf[o + k]) * 0.25;
                    }
                }
                legacy_write_px(&mut box_buf, ((dy0 + iy + 1) * aw + dx0 + ix + 1) * 4, sum);
            }
        }
        legacy_wrap_border(&mut box_buf, aw, dx0, dy0, di);
    }

    let omega_p = 4.0 * core::f64::consts::PI / (top_f * top_f);
    let max_lod = f64::from(mips - 1);
    let inv_max_lod = 1.0 / max_lod;
    const SAMPLES: u32 = 32;
    let inv_n = 1.0 / f64::from(SAMPLES);
    for mip in 1..mips {
        let (rx, ry, inner, _) = oct_pyramid_mip_rect(top, mip);
        let roughness = f64::from(mip) * inv_max_lod;
        let a = (roughness * roughness).max(1e-4);
        let a2 = a * a;
        let inner_f = f64::from(inner);
        let mut samples = [(0.0f64, 0.0f64, 0.0f64, 0.0f64); SAMPLES as usize];
        for s in 0..SAMPLES {
            let u1 = (f64::from(s) + 0.5) * inv_n;
            let u2 = legacy_van_der_corput(s);
            let cos_h2 = clamp_f64((1.0 - u1) / (1.0 + (a2 - 1.0) * u1), 0.0, 1.0);
            let cos_h = float::sqrt(cos_h2);
            let sin_h = float::sqrt((1.0 - cos_h2).max(0.0));
            let (sp, cp) = float::sin_cos(2.0 * core::f64::consts::PI * u2);
            let denom = cos_h2 * (a2 - 1.0) + 1.0;
            let d_h = a2 / (core::f64::consts::PI * denom * denom).max(1e-12);
            let pdf_l = (0.25 * d_h).max(1e-8);
            let ratio = ((inv_n / pdf_l) / omega_p).max(1.0);
            let bits = ratio.to_bits();
            let exp = ((bits >> 52) & 0x7ff) as i32 - 1023;
            let frac = ((bits & 0x000f_ffff_ffff_ffff) as f64) * (1.0 / 4_503_599_627_370_496.0);
            let src_lod = clamp_f64(0.5 * (f64::from(exp) + frac), 0.0, max_lod);
            samples[s as usize] = (sin_h * cp, sin_h * sp, cos_h, src_lod * inv_max_lod);
        }
        for iy in 0..inner {
            let v = ((f64::from(iy) + 0.5) / inner_f) * 2.0 - 1.0;
            for ix in 0..inner {
                let u = ((f64::from(ix) + 0.5) / inner_f) * 2.0 - 1.0;
                let r = legacy_oct_decode([u, v]);
                let (t, b) = legacy_basis(r);
                let mut sum = [0.0f64; 3];
                let mut w_sum = 0.0;
                for &(sx, sy, ch, lod_rough) in &samples {
                    let h = t * sx + b * sy + r * ch;
                    let l = h * (2.0 * r.dot(h)) - r;
                    let nl = r.dot(l);
                    if nl > 0.0 {
                        let rad = sample_oct_pyramid(&box_buf, aw_u, 0, mips, top, l, lod_rough);
                        for k in 0..3 {
                            sum[k] += rad[k] * nl;
                        }
                        w_sum += nl;
                    }
                }
                let color = if w_sum > 1e-12 {
                    [sum[0] / w_sum, sum[1] / w_sum, sum[2] / w_sum]
                } else {
                    sample_oct_pyramid(&box_buf, aw_u, 0, mips, top, r, 0.0)
                };
                let dst =
                    ((ry as usize + iy as usize + 1) * aw + rx as usize + ix as usize + 1) * 4;
                legacy_write_px(&mut out, dst, color);
            }
        }
        legacy_wrap_border(&mut out, aw, rx as usize, ry as usize, inner as usize);
    }
    (aw_u, ah_u, out)
}

fn apply_coastal_lighting_reference(scene: &mut Scene, hour: f64, ibl_version: u32) -> Vec3 {
    let h = hour.clamp(6.0, 19.0);
    let day_frac = ((h - 6.0) / 13.0).clamp(0.0, 1.0);
    let elev_deg = (10.5 + 50.0 * (day_frac * core::f64::consts::PI).sin()).clamp(9.0, 62.0);
    let azim_deg = -115.0 - 45.0 * day_frac;

    let (se, ce) = float::sin_cos(elev_deg.to_radians());
    let (sa, ca) = float::sin_cos(azim_deg.to_radians());
    let sun_dir = Vec3::new(ce * ca, se, ce * sa)
        .normalize()
        .unwrap_or(Vec3::new(-0.82, 0.28, -0.50));

    let golden = (1.0 - ((elev_deg - 9.0) / 26.0).clamp(0.0, 1.0)) as f32;
    let turb = 2.4 + 1.4 * f64::from(golden);
    let (sun_color, sun_lux) = match sunlight(elev_deg, turb) {
        Ok(s) => (
            [
                (s.color[0] as f32).clamp(0.6, 1.0),
                (s.color[1] as f32 * (1.0 - 0.14 * golden)).clamp(0.45, 1.0),
                (s.color[2] as f32 * (1.0 - 0.32 * golden)).clamp(0.25, 1.0),
            ],
            s.lux.clamp(24_000.0, 82_000.0),
        ),
        Err(_) => ([1.0, 0.86, 0.66], 46_000.0),
    };
    let sky_lux = 9_500.0 + 7_500.0 * (1.0 - f64::from(golden));
    scene.set_daylight(&Daylight {
        sun_toward: sun_dir,
        sun_lux,
        sun_color,
        ambient_lux: sky_lux,
    });
    let fill_dir = Vec3::new(0.55, 0.58, 0.60).normalize().unwrap_or(Vec3::Y);
    scene.lights.push(LightSource::Sun {
        direction: fill_dir,
        color: [0.58, 0.82, 1.0],
        lux: 9_200.0,
    });

    let zenith = [
        0.14 + 0.16 * golden,
        0.48 - 0.10 * golden,
        0.94 - 0.24 * golden,
    ];
    let horizon = [
        0.52 + 0.44 * golden,
        0.78 - 0.10 * golden,
        0.98 - 0.36 * golden,
    ];
    let tau_r = [
        rayleigh_depth(WAVELENGTHS[0]),
        rayleigh_depth(WAVELENGTHS[1]),
        rayleigh_depth(WAVELENGTHS[2]),
    ];
    let tau_a = [
        aerosol_depth(WAVELENGTHS[0], turb),
        aerosol_depth(WAVELENGTHS[1], turb),
        aerosol_depth(WAVELENGTHS[2], turb),
    ];
    let sky_nits = (sky_lux / core::f64::consts::PI).max(60.0);
    scene.atmosphere = Some(Atmosphere::from_optical_depths(
        tau_r, tau_a, turb, sun_dir, sun_color, sun_lux, horizon, sky_nits,
    ));

    let eval = |dir: Vec3| -> [f64; 3] {
        let up = dir.y.clamp(-1.0, 1.0);
        if up >= 0.0 {
            let t = float::sqrt(up);
            let dot_sun = dir.dot(sun_dir).clamp(0.0, 1.0);
            let glint = dot_sun.powi(18) * (4.5 + 3.0 * f64::from(golden))
                + dot_sun.powi(4) * (0.45 * f64::from(golden));
            [
                (f64::from(horizon[0]) + (f64::from(zenith[0]) - f64::from(horizon[0])) * t) * 2.6
                    + glint * f64::from(sun_color[0]),
                (f64::from(horizon[1]) + (f64::from(zenith[1]) - f64::from(horizon[1])) * t) * 2.6
                    + glint * f64::from(sun_color[1]),
                (f64::from(horizon[2]) + (f64::from(zenith[2]) - f64::from(horizon[2])) * t) * 2.6
                    + glint * f64::from(sun_color[2]),
            ]
        } else {
            [0.14, 0.22, 0.24]
        }
    };
    let sh = Sh9::from_radiance(8, eval);
    let (atlas_width, atlas_height, texels) =
        prefilter_ggx_octahedral_pyramid_legacy(&eval, IBL_MIP_COUNT, IBL_TILE_INNER);
    scene.sky_ibl = Some(
        SkyIbl {
            sh,
            mip_count: IBL_MIP_COUNT,
            tile_inner: IBL_TILE_INNER,
            tile_size: IBL_TILE_INNER + 2,
            atlas_width,
            atlas_height,
            texels,
            outdoor: true,
            version: u64::from(ibl_version.max(1)),
        }
        .with_outdoor(true),
    );
    scene.ev100 = 13.7 - 0.85 * f64::from(golden);
    scene.clear = [horizon[0] * 0.72, horizon[1] * 0.76, horizon[2] * 0.84, 1.0];
    sun_dir
}

fn build_preset_surf_reference(kind: PresetKind) -> Result<(SurfZone, f64), SurfError> {
    let (h0, period, angle_deg, slope, hour) = kind.defaults();
    let params = SurfParams {
        width: GRID_W,
        height: GRID_H,
        cell_size: CELL_SIZE_M,
        offshore_height: h0,
        wave_period: period,
        offshore_angle_rad: angle_deg.to_radians(),
        beach_slope: slope,
        gamma_b: MCCOWAN_GAMMA,
        bottom_friction: DEFAULT_BOTTOM_FRICTION,
        seed: DEFAULT_SEED ^ ((kind.code() as u64).wrapping_mul(0x9E37_79B9)),
    };
    let bed = build_bathymetry(kind, slope);
    let mut sim = SurfZone::new(params, bed)?;
    let warmup_steps = if kind.has_sandbar() { 135 } else { 75 };
    let dt = Seconds(0.2);
    for step_idx in 0..warmup_steps {
        sim.step_scalar(dt);
        if kind == PresetKind::Rip && (step_idx == 55 || step_idx == 95) {
            sim.inject_dye(DOMAIN_X_M * 0.58, DOMAIN_Z_M * 0.50, 3.8, 1.45);
            sim.inject_dye(DOMAIN_X_M * 0.62, DOMAIN_Z_M * 0.42, 3.0, 1.05);
            sim.inject_dye(DOMAIN_X_M * 0.62, DOMAIN_Z_M * 0.58, 3.0, 1.05);
        } else if kind == PresetKind::Longshore && (step_idx == 30 || step_idx == 52) {
            sim.inject_dye(DOMAIN_X_M * 0.58, DOMAIN_Z_M * 0.28, 3.6, 1.35);
        }
    }
    Ok((sim, hour))
}

/// Faithful pre-change `SurfView::new` reference reconstructing the legacy
/// unoptimized warm-up, legacy `sample_oct_pyramid` GGX prefilter, and legacy
/// beach/water texture bakes.
pub(crate) fn surf_view_new_reference(kind: PresetKind) -> Result<SurfView, SurfError> {
    let (sim, hour) = build_preset_surf_reference(kind)?;
    let mut scene = Scene::new();
    Look::teaching(LookFlags::ALL.without_probes().without_taa()).apply_to_scene(&mut scene);
    let textures = create_surf_textures(&mut scene);
    let meshes = init_scene_meshes(&mut scene, &sim, textures);
    let (spray_idx, buoy_idx, buoys) = init_scene_instances(&mut scene, &sim, kind);
    let sun_dir = apply_coastal_lighting_reference(&mut scene, hour, 1);
    let tex_cache = SurfTexCache::new(&sim);
    bake_beach_textures(&mut scene, textures, &sim);
    bake_water_textures(&mut scene, textures, &sim, sun_dir);
    let water_hashes = water_texture_hashes(&scene, textures);
    Ok(assemble_view(
        kind,
        sim,
        hour,
        scene,
        sun_dir,
        textures,
        meshes,
        spray_idx,
        buoy_idx,
        buoys,
        water_hashes,
        tex_cache,
    ))
}

fn assert_boot_bit_identical(fast: &mut SurfView, legacy: &mut SurfView, label: &str) -> usize {
    let mut differing_bits = 0usize;
    let fast_fp = fast.fingerprint();
    let legacy_fp = legacy.fingerprint();
    differing_bits += (fast_fp ^ legacy_fp).count_ones() as usize;
    assert_eq!(fast_fp, legacy_fp, "{label}: fingerprint mismatch");
    assert_eq!(
        fast.encode(800, 500),
        legacy.encode(800, 500),
        "{label}: encoded command word count mismatch"
    );
    for (&wf, &wl) in fast.out.words().iter().zip(legacy.out.words().iter()) {
        differing_bits += (wf ^ wl).count_ones() as usize;
    }
    assert_eq!(
        fast.out.words(),
        legacy.out.words(),
        "{label}: encoded frame words mismatch"
    );
    assert_eq!(
        fast.water_hashes, legacy.water_hashes,
        "{label}: water texture hashes mismatch"
    );
    assert_eq!(fast.text, legacy.text, "{label}: readouts mismatch");
    assert_eq!(
        fast.scene.textures.len(),
        legacy.scene.textures.len(),
        "{label}: texture count mismatch"
    );
    for (idx, (tf, tl)) in fast
        .scene
        .textures
        .iter()
        .zip(legacy.scene.textures.iter())
        .enumerate()
    {
        for (&pf, &pl) in tf.pixels.iter().zip(tl.pixels.iter()) {
            differing_bits += (pf ^ pl).count_ones() as usize;
        }
        assert_eq!(
            tf.pixels, tl.pixels,
            "{label}: texture {idx} pixels mismatch"
        );
    }
    let ibl_fast = fast.scene.sky_ibl.as_ref().expect("fast sky ibl");
    let ibl_ref = legacy.scene.sky_ibl.as_ref().expect("legacy sky ibl");
    assert_eq!(ibl_fast.sh, ibl_ref.sh, "{label}: sky SH mismatch");
    assert_eq!(
        ibl_fast.texels.len(),
        ibl_ref.texels.len(),
        "{label}: sky IBL texel count mismatch"
    );
    for (i, (&a, &b)) in ibl_fast
        .texels
        .iter()
        .zip(ibl_ref.texels.iter())
        .enumerate()
    {
        differing_bits += (a.to_bits() ^ b.to_bits()).count_ones() as usize;
        assert_eq!(
            a.to_bits(),
            b.to_bits(),
            "{label}: sky IBL texel {i} bit mismatch ({a} vs {b})"
        );
    }
    differing_bits
}

/// Plan acceptance (`surf_boot_matches_legacy_boot`, target `0` differing):
/// verifies the optimized `SurfView::new` matches `surf_view_new_reference`
/// bit-for-bit across fingerprint, encoded frame words, all five textures,
/// SkyIbl atlas, water hashes, and readouts for all four presets plus a
/// shared-link `set_params` override on each preset.
#[test]
fn surf_boot_matches_legacy_boot() {
    let presets = [
        (PresetKind::Plunging, 2.05, 9.2, 12.0, 0.115, 16.8),
        (PresetKind::Rip, 1.85, 9.5, 4.0, 0.065, 14.2),
        (PresetKind::Spilling, 1.15, 7.2, 9.0, 0.040, 15.5),
        (PresetKind::Longshore, 1.65, 8.8, 24.0, 0.072, 16.5),
    ];

    let mut total_differing_bits = 0usize;
    for (kind, h0, period, angle_deg, slope, hour) in presets {
        let mut fast = SurfView::new(kind).expect("fast SurfView::new");
        let mut legacy = surf_view_new_reference(kind).expect("legacy surf_view_new_reference");
        total_differing_bits += assert_boot_bit_identical(&mut fast, &mut legacy, kind.slug());

        // Shared-link override: applying `set_params` once advances only the
        // 8-step settle (1.2 s) without paying a second full warm-up.
        let t_before = fast.sim.state().time;
        fast.set_params(h0, period, angle_deg, slope, hour)
            .expect("fast set_params");
        legacy
            .set_params(h0, period, angle_deg, slope, hour)
            .expect("legacy set_params");
        assert_eq!(
            fast.sim.state().time.to_bits(),
            legacy.sim.state().time.to_bits(),
            "{}: shared-link set_params sim time mismatch",
            kind.slug()
        );
        let dt_settle = fast.sim.state().time - t_before;
        assert!(
            (1.19..=1.21).contains(&dt_settle),
            "{}: shared-link set_params advanced {dt_settle}s instead of 1.2s",
            kind.slug()
        );
        total_differing_bits += assert_boot_bit_identical(
            &mut fast,
            &mut legacy,
            &std::format!("{}-shared-link", kind.slug()),
        );
    }
    assert_eq!(
        total_differing_bits, 0,
        "surf_boot_matches_legacy_boot expected 0 differing bits"
    );
}

/// Ignored native diagnostic printing per-phase boot timings (warm-up, look +
/// textures, meshes + instances, lighting/IBL, tex cache, beach bake, water
/// bake, and first encode) for all four coastal presets.
#[test]
#[ignore]
fn surf_boot_phase_breakdown() {
    for kind in [
        PresetKind::Plunging,
        PresetKind::Rip,
        PresetKind::Spilling,
        PresetKind::Longshore,
    ] {
        let t0 = Instant::now();
        let (sim, hour) = build_preset_surf(kind).expect("preset");
        let warmup_ms = t0.elapsed().as_secs_f64() * 1e3;

        let t1 = Instant::now();
        let mut scene = Scene::new();
        Look::teaching(LookFlags::ALL.without_probes().without_taa()).apply_to_scene(&mut scene);
        let textures = create_surf_textures(&mut scene);
        let look_tex_ms = t1.elapsed().as_secs_f64() * 1e3;

        let t2 = Instant::now();
        let meshes = init_scene_meshes(&mut scene, &sim, textures);
        let (spray_idx, buoy_idx, buoys) = init_scene_instances(&mut scene, &sim, kind);
        let mesh_inst_ms = t2.elapsed().as_secs_f64() * 1e3;

        let t3 = Instant::now();
        let sun_dir = apply_coastal_lighting(&mut scene, hour, 1);
        let light_ms = t3.elapsed().as_secs_f64() * 1e3;

        let t4 = Instant::now();
        let mut tex_cache = SurfTexCache::new(&sim);
        let cache_ms = t4.elapsed().as_secs_f64() * 1e3;

        let t5 = Instant::now();
        bake_beach_textures_cached(&mut scene, textures, &sim, &mut tex_cache);
        let beach_ms = t5.elapsed().as_secs_f64() * 1e3;

        let t6 = Instant::now();
        bake_water_textures_cached(&mut scene, textures, &sim, sun_dir, &mut tex_cache);
        let water_ms = t6.elapsed().as_secs_f64() * 1e3;

        let water_hashes = water_texture_hashes(&scene, textures);
        let mut view = assemble_view(
            kind,
            sim,
            hour,
            scene,
            sun_dir,
            textures,
            meshes,
            spray_idx,
            buoy_idx,
            buoys,
            water_hashes,
            tex_cache,
        );
        let t7 = Instant::now();
        let words = view.encode(800, 500);
        let encode_ms = t7.elapsed().as_secs_f64() * 1e3;

        let total = warmup_ms
            + look_tex_ms
            + mesh_inst_ms
            + light_ms
            + cache_ms
            + beach_ms
            + water_ms
            + encode_ms;
        std::eprintln!(
            "surf_boot_phase_breakdown [{}]: total={total:.2}ms warmup={warmup_ms:.2}ms look+tex={look_tex_ms:.2}ms mesh+inst={mesh_inst_ms:.2}ms light={light_ms:.2}ms cache={cache_ms:.2}ms beach={beach_ms:.2}ms water={water_ms:.2}ms encode={encode_ms:.2}ms words={words}",
            kind.slug()
        );
    }
}

/// Plan acceptance (`surf_boot_cost_ratio <= 0.45`): measures the same-run
/// interleaved ratio of `SurfView::new(PresetKind::Plunging)` to
/// `surf_view_new_reference(PresetKind::Plunging)`.
#[test]
#[ignore = "same_run_ratio"]
fn surf_boot_cost_ratio() {
    // Warm process-wide LUTs once before interleaving.
    let _ = SurfView::new(PresetKind::Plunging).expect("warm fast");
    let _ = surf_view_new_reference(PresetKind::Plunging).expect("warm ref");

    let run_fast = || {
        let mut v = SurfView::new(PresetKind::Plunging).expect("fast boot");
        let words = v.encode(800, 500);
        std::hint::black_box(words);
    };
    let run_ref = || {
        let mut v = surf_view_new_reference(PresetKind::Plunging).expect("ref boot");
        let words = v.encode(800, 500);
        std::hint::black_box(words);
    };

    let sample = measure_interleaved_ratio(5, run_fast, run_ref);
    std::eprintln!(
        "surf_boot_cost_ratio [plunging]: fast={:.2}ms ref={:.2}ms median={:.4} (range {:.4}..{:.4})",
        sample.median_subject_ms,
        sample.median_reference_ms,
        sample.median_ratio,
        sample.min_ratio,
        sample.max_ratio
    );
    check_ratio_budget(&sample, 0.45, true, "surf_boot_cost_ratio")
        .unwrap_or_else(|e| panic!("{e}"));
}
