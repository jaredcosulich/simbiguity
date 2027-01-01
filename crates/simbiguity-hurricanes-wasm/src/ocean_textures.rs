//! Tropical spectral ocean clipmap attachment and dynamic wave atlas baking
//! using precomputed 1D separable trigonometric tables.

use std::vec;

use simbiguity_math::float::{clamp_f64, sin_cos, sqrt};
use simbiguity_render::clipmap::{build_center_mesh, build_ring_mesh, Clipmap, ClipmapConfig};
use simbiguity_render::{FlatHeightfield, Maps, Material, OceanLayer, Scene, Texture, TextureId};

/// Per-cascade resolution of the procedural ocean wave atlas (`32`, total `96 × 64`).
pub(crate) const OCEAN_ATLAS_RES: usize = 32;

const OCEAN_CASCADE_FREQS: [f64; 3] = [1.0, 2.0, 3.0];

/// Precomputed 1D separable trigonometric tables for the 3-cascade ocean wave
/// atlas so [`bake_ocean_textures`] evaluates 6 `sin_cos` calls per frame
/// instead of 15,360 per-pixel transcendentals.
pub(crate) struct OceanWaveTables {
    u_sin1: [[f64; OCEAN_ATLAS_RES]; 3],
    u_cos1: [[f64; OCEAN_ATLAS_RES]; 3],
    u_sin2: [[f64; OCEAN_ATLAS_RES]; 3],
    u_cos2: [[f64; OCEAN_ATLAS_RES]; 3],
    u_sin3: [[f64; OCEAN_ATLAS_RES]; 3],
    u_cos3: [[f64; OCEAN_ATLAS_RES]; 3],
    v_sin1: [[f64; OCEAN_ATLAS_RES]; 3],
    v_cos1: [[f64; OCEAN_ATLAS_RES]; 3],
    v_sin2: [[f64; OCEAN_ATLAS_RES]; 3],
    v_cos2: [[f64; OCEAN_ATLAS_RES]; 3],
    v_sin3: [[f64; OCEAN_ATLAS_RES]; 3],
    v_cos3: [[f64; OCEAN_ATLAS_RES]; 3],
}

impl OceanWaveTables {
    /// Builds the fixed spatial `(u, v)` wave harmonic tables once at startup.
    pub(crate) fn new() -> Self {
        let mut t = Self {
            u_sin1: [[0.0; OCEAN_ATLAS_RES]; 3],
            u_cos1: [[0.0; OCEAN_ATLAS_RES]; 3],
            u_sin2: [[0.0; OCEAN_ATLAS_RES]; 3],
            u_cos2: [[0.0; OCEAN_ATLAS_RES]; 3],
            u_sin3: [[0.0; OCEAN_ATLAS_RES]; 3],
            u_cos3: [[0.0; OCEAN_ATLAS_RES]; 3],
            v_sin1: [[0.0; OCEAN_ATLAS_RES]; 3],
            v_cos1: [[0.0; OCEAN_ATLAS_RES]; 3],
            v_sin2: [[0.0; OCEAN_ATLAS_RES]; 3],
            v_cos2: [[0.0; OCEAN_ATLAS_RES]; 3],
            v_sin3: [[0.0; OCEAN_ATLAS_RES]; 3],
            v_cos3: [[0.0; OCEAN_ATLAS_RES]; 3],
        };
        let tau = core::f64::consts::TAU;
        let inv_n = 1.0 / OCEAN_ATLAS_RES as f64;
        for (cascade, &freq) in OCEAN_CASCADE_FREQS.iter().enumerate() {
            for idx in 0..OCEAN_ATLAS_RES {
                let coord = idx as f64 * inv_n;
                let (su1, cu1) = sin_cos(tau * coord * freq);
                let (su2, cu2) = sin_cos(tau * (-0.5 * coord * freq));
                let (su3, cu3) = sin_cos(tau * (2.0 * coord * freq));
                t.u_sin1[cascade][idx] = su1;
                t.u_cos1[cascade][idx] = cu1;
                t.u_sin2[cascade][idx] = su2;
                t.u_cos2[cascade][idx] = cu2;
                t.u_sin3[cascade][idx] = su3;
                t.u_cos3[cascade][idx] = cu3;

                let (sv1, cv1) = sin_cos(tau * (0.5 * coord * freq));
                let (sv2, cv2) = sin_cos(tau * (coord * freq));
                let (sv3, cv3) = sin_cos(tau * (-coord * freq));
                t.v_sin1[cascade][idx] = sv1;
                t.v_cos1[cascade][idx] = cv1;
                t.v_sin2[cascade][idx] = sv2;
                t.v_cos2[cascade][idx] = cv2;
                t.v_sin3[cascade][idx] = sv3;
                t.v_cos3[cascade][idx] = cv3;
            }
        }
        t
    }
}

/// Attaches the 7-level spectral [`OceanLayer`] clipmap and wave/normal/roughness
/// textures to `scene`.
pub(crate) fn attach_tropical_ocean(scene: &mut Scene) -> (TextureId, TextureId, TextureId) {
    let cfg = ClipmapConfig {
        grid_size: 32,
        levels: 7,
        base_spacing: 18.0,
        min_height: -40.0,
        max_height: 40.0,
    };
    let mut clipmap = Clipmap::new(cfg);
    clipmap.update(0.0, 0.0, &FlatHeightfield::default());
    let center_mesh = scene.add_mesh(build_center_mesh(cfg.validated_grid_size()));
    let (ring_m, _) = build_ring_mesh(cfg.validated_grid_size());
    let ring_mesh = scene.add_mesh(ring_m);

    let atlas_w = (OCEAN_ATLAS_RES * 3) as u32;
    let atlas_h = (OCEAN_ATLAS_RES * 2) as u32;
    let atlas_tex = scene.add_texture(Texture {
        width: atlas_w,
        height: atlas_h,
        pixels: vec![128u8; (atlas_w * atlas_h * 4) as usize],
        srgb: false,
    });
    let normal_tex = scene.add_texture(Texture {
        width: OCEAN_ATLAS_RES as u32,
        height: OCEAN_ATLAS_RES as u32,
        pixels: vec![128u8; OCEAN_ATLAS_RES * OCEAN_ATLAS_RES * 4],
        srgb: false,
    });
    let mr_tex = scene.add_texture(Texture {
        width: OCEAN_ATLAS_RES as u32,
        height: OCEAN_ATLAS_RES as u32,
        pixels: vec![255u8; OCEAN_ATLAS_RES * OCEAN_ATLAS_RES * 4],
        srgb: false,
    });

    let water_mat = Material::textured(
        Maps {
            albedo: None,
            metal_rough: Some(mr_tex),
            normal: Some(normal_tex),
            height: None,
            uv_scale: [1.0, 1.0],
            normal_strength: 0.95,
            parallax_scale: 0.0,
            ..Maps::NONE
        },
        0.26,
        0.0,
    )
    .with_ior(1.333);

    scene.ocean = Some(OceanLayer {
        clipmap,
        center_mesh,
        ring_mesh,
        material: water_mat,
        atlas_texture: atlas_tex,
        cascade_sizes: [260.0, 72.0, 18.0],
        atlas_res: OCEAN_ATLAS_RES as u32,
        max_disp_xz: 4.5,
        max_height: 5.0,
        choppiness: 1.2,
        foam_strength: 1.35,
        water_color: [0.018, 0.145, 0.285],
        depth: 45.0,
        visible: true,
        detail: simbiguity_render::OceanDetail::default(),
    });

    (atlas_tex, normal_tex, mr_tex)
}

/// Safely borrows three distinct textures from `textures` mutably in place.
pub(crate) fn borrow_three_textures_mut(
    textures: &mut [Texture],
    a: usize,
    b: usize,
    c: usize,
) -> Option<(&mut Texture, &mut Texture, &mut Texture)> {
    if a == b
        || b == c
        || a == c
        || a >= textures.len()
        || b >= textures.len()
        || c >= textures.len()
    {
        return None;
    }
    let mut order = [(a, 0usize), (b, 1usize), (c, 2usize)];
    if order[0].0 > order[1].0 {
        order.swap(0, 1);
    }
    if order[1].0 > order[2].0 {
        order.swap(1, 2);
    }
    if order[0].0 > order[1].0 {
        order.swap(0, 1);
    }
    let (i0, r0) = order[0];
    let (i1, r1) = order[1];
    let (i2, r2) = order[2];

    let (s0, rest) = textures.split_at_mut(i1);
    let (s1, s2) = rest.split_at_mut(i2 - i1);
    let mut refs = [Some(&mut s0[i0]), Some(&mut s1[0]), Some(&mut s2[0])];
    let mut out: [Option<&mut Texture>; 3] = [None, None, None];
    out[r0] = refs[0].take();
    out[r1] = refs[1].take();
    out[r2] = refs[2].take();
    Some((out[0].take()?, out[1].take()?, out[2].take()?))
}

struct OceanPhaseTrig {
    phase: f64,
    sp_dx: f64,
    cp_dx: f64,
    sp2: f64,
    cp2: f64,
    sp3: f64,
    cp3: f64,
    wind_norm: f64,
    foam_scale: f64,
    base_rough: f64,
}

#[allow(clippy::too_many_arguments)]
#[inline]
fn bake_ocean_cascade(
    cascade: usize,
    freq: f64,
    trig: &OceanPhaseTrig,
    tables: &OceanWaveTables,
    atlas: &mut [u8],
    normal: &mut [u8],
    mr: &mut [u8],
) {
    let n = OCEAN_ATLAS_RES;
    let atlas_w = n * 3;
    let amp = match cascade {
        0 => 0.42 * trig.wind_norm,
        1 => 0.28 * trig.wind_norm,
        _ => 0.16 * trig.wind_norm,
    };
    let inv_amp = 1.0 / amp.max(0.05);
    let disp_scale = amp * 0.35;
    let slope_scale = -amp * 0.65;
    let (sp1, cp1) = sin_cos(trig.phase * (1.0 + 0.3 * freq));

    let u_s1 = &tables.u_sin1[cascade];
    let u_c1 = &tables.u_cos1[cascade];
    let u_s2 = &tables.u_sin2[cascade];
    let u_c2 = &tables.u_cos2[cascade];
    let u_s3 = &tables.u_sin3[cascade];
    let u_c3 = &tables.u_cos3[cascade];

    let v_s1 = &tables.v_sin1[cascade];
    let v_c1 = &tables.v_cos1[cascade];
    let v_s2 = &tables.v_sin2[cascade];
    let v_c2 = &tables.v_cos2[cascade];
    let v_s3 = &tables.v_sin3[cascade];
    let v_c3 = &tables.v_cos3[cascade];

    for j in 0..n {
        let sr1 = v_s1[j] * cp1 + v_c1[j] * sp1;
        let cr1 = v_c1[j] * cp1 - v_s1[j] * sp1;
        let sr_dx = v_s1[j] * trig.cp_dx + v_c1[j] * trig.sp_dx;
        let cr_dx = v_c1[j] * trig.cp_dx - v_s1[j] * trig.sp_dx;
        let sr2 = v_s2[j] * trig.cp2 + v_c2[j] * trig.sp2;
        let cr2 = v_c2[j] * trig.cp2 - v_s2[j] * trig.sp2;
        let sr3 = v_s3[j] * trig.cp3 + v_c3[j] * trig.sp3;
        let cr3 = v_c3[j] * trig.cp3 - v_s3[j] * trig.sp3;

        let top_row = (j * atlas_w + cascade * n) * 4;
        let bot_row = ((n + j) * atlas_w + cascade * n) * 4;
        let detail_row = j * n * 4;

        for i in 0..n {
            let w1 = u_s1[i] * cr1 + u_c1[i] * sr1;
            let w2 = u_c2[i] * cr2 - u_s2[i] * sr2;
            let w3 = u_s3[i] * cr3 + u_c3[i] * sr3;
            let h = amp * (0.55 * w1 + 0.30 * w2 + 0.15 * w3);

            let cos_dx = u_c1[i] * cr_dx - u_s1[i] * sr_dx;
            let sin_dz = u_s2[i] * cr2 + u_c2[i] * sr2;
            let dx = disp_scale * cos_dx;
            let dz = disp_scale * sin_dz;
            let foam = clamp_f64((h * inv_amp - 0.35) * trig.foam_scale, 0.0, 1.0);
            let foam_u8 = to_u8(foam);

            // Top half (row 0..n): displacement (dx, dy, dz, foam).
            let top_off = top_row + i * 4;
            atlas[top_off] = to_u8(0.5 + 0.45 * dx);
            atlas[top_off + 1] = to_u8(0.5 + 0.45 * h);
            atlas[top_off + 2] = to_u8(0.5 + 0.45 * dz);
            atlas[top_off + 3] = foam_u8;

            // Bottom half (row n..2n): slope normals (nx, ny, nz, foam).
            let sx = slope_scale * cos_dx;
            let sz = slope_scale * sin_dz;
            let inv_l = 1.0 / sqrt(sx * sx + 1.0 + sz * sz);
            let sx_n = sx * inv_l;
            let sz_n = sz * inv_l;
            let bot_off = bot_row + i * 4;
            atlas[bot_off] = to_u8(0.5 + 0.5 * sx_n);
            atlas[bot_off + 1] = to_u8(0.5 + 0.5 * inv_l);
            atlas[bot_off + 2] = to_u8(0.5 + 0.5 * sz_n);
            atlas[bot_off + 3] = foam_u8;

            if cascade == 2 {
                let off = detail_row + i * 4;
                normal[off] = to_u8(0.5 + 0.45 * sx_n);
                normal[off + 1] = to_u8(0.5 + 0.45 * sz_n);
                normal[off + 2] = 240;
                normal[off + 3] = 255;

                // Crisp low-roughness sea surface for realistic orbital sun glint,
                // roughening locally where high winds and whitecaps churn the waves.
                let rough = clamp_f64(trig.base_rough + 0.18 * foam, 0.06, 0.44);
                mr[off] = 255;
                mr[off + 1] = to_u8(rough);
                mr[off + 2] = 0;
                mr[off + 3] = 255;
            }
        }
    }
}

/// Bakes deterministic multi-harmonic tropical ocean waves and wind-roughened
/// whitecap foam into the `3N × 2N` OceanLayer atlas and detail maps in place.
#[allow(clippy::too_many_arguments)]
pub(crate) fn bake_ocean_textures(
    scene: &mut Scene,
    atlas_tex: TextureId,
    normal_tex: TextureId,
    mr_tex: TextureId,
    vmax_m_s: f64,
    time_s: f64,
    tables: &OceanWaveTables,
) {
    let n = OCEAN_ATLAS_RES;
    let atlas_w = n * 3;
    let atlas_h = n * 2;
    let Some((atlas_t, normal_t, mr_t)) = borrow_three_textures_mut(
        &mut scene.textures,
        atlas_tex.0 as usize,
        normal_tex.0 as usize,
        mr_tex.0 as usize,
    ) else {
        return;
    };
    if atlas_t.pixels.len() != atlas_w * atlas_h * 4 {
        atlas_t.pixels.resize(atlas_w * atlas_h * 4, 128);
    }
    if normal_t.pixels.len() != n * n * 4 {
        normal_t.pixels.resize(n * n * 4, 128);
    }
    if mr_t.pixels.len() != n * n * 4 {
        mr_t.pixels.resize(n * n * 4, 255);
    }
    let atlas = &mut atlas_t.pixels;
    let normal = &mut normal_t.pixels;
    let mr = &mut mr_t.pixels;

    let wind_norm = clamp_f64(vmax_m_s / 62.0, 0.18, 1.3);
    let phase = time_s * 0.4;
    let (sp_dx, cp_dx) = sin_cos(phase);
    let (sp2, cp2) = sin_cos(phase * 0.7);
    let (sp3, cp3) = sin_cos(-phase * 1.2);
    let trig = OceanPhaseTrig {
        phase,
        sp_dx,
        cp_dx,
        sp2,
        cp2,
        sp3,
        cp3,
        wind_norm,
        foam_scale: 1.4 * wind_norm,
        base_rough: 0.065 + 0.14 * wind_norm,
    };

    for (cascade, &freq) in OCEAN_CASCADE_FREQS.iter().enumerate() {
        bake_ocean_cascade(cascade, freq, &trig, tables, atlas, normal, mr);
    }
}

#[inline]
pub(crate) fn to_u8(v: f64) -> u8 {
    (clamp_f64(v, 0.0, 1.0) * 255.0 + 0.5).min(255.0) as u8
}

#[cfg(test)]
mod tests {
    use simbiguity_math::float::{cos, sin};

    use super::*;

    /// Verifies `borrow_three_textures_mut` returns the exact textures in requested
    /// order for every index permutation and rejects duplicate or out-of-bounds indices.
    #[test]
    fn borrow_three_textures_mut_handles_permutations_duplicates_and_oob() {
        let mut textures = vec![
            Texture {
                width: 1,
                height: 1,
                pixels: vec![10, 0, 0, 255],
                srgb: false,
            },
            Texture {
                width: 2,
                height: 2,
                pixels: vec![20, 0, 0, 255],
                srgb: false,
            },
            Texture {
                width: 3,
                height: 3,
                pixels: vec![30, 0, 0, 255],
                srgb: false,
            },
        ];
        for (a, b, c) in [
            (0, 1, 2),
            (0, 2, 1),
            (1, 0, 2),
            (1, 2, 0),
            (2, 0, 1),
            (2, 1, 0),
        ] {
            let (ta, tb, tc) =
                borrow_three_textures_mut(&mut textures, a, b, c).expect("distinct indices");
            assert_eq!(ta.width as usize, a + 1);
            assert_eq!(tb.width as usize, b + 1);
            assert_eq!(tc.width as usize, c + 1);
        }
        assert!(borrow_three_textures_mut(&mut textures, 0, 0, 1).is_none());
        assert!(borrow_three_textures_mut(&mut textures, 0, 1, 1).is_none());
        assert!(borrow_three_textures_mut(&mut textures, 0, 1, 3).is_none());
    }

    /// Verifies separable `OceanWaveTables` + `bake_ocean_textures` matches direct
    /// per-pixel `sin`/`cos` wave evaluation within 1 ULP-quantized byte and updates
    /// existing pixel buffers in place without reallocating.
    #[test]
    fn bake_ocean_textures_matches_direct_trig_and_updates_in_place() {
        let mut scene = Scene::new();
        let (atlas_id, normal_id, mr_id) = attach_tropical_ocean(&mut scene);
        let atlas_ptr = scene.textures[atlas_id.0 as usize].pixels.as_ptr();
        let normal_ptr = scene.textures[normal_id.0 as usize].pixels.as_ptr();
        let mr_ptr = scene.textures[mr_id.0 as usize].pixels.as_ptr();

        let tables = OceanWaveTables::new();
        let vmax = 58.0;
        let time_s = 17.25;
        bake_ocean_textures(
            &mut scene, atlas_id, normal_id, mr_id, vmax, time_s, &tables,
        );

        assert_eq!(
            scene.textures[atlas_id.0 as usize].pixels.as_ptr(),
            atlas_ptr
        );
        assert_eq!(
            scene.textures[normal_id.0 as usize].pixels.as_ptr(),
            normal_ptr
        );
        assert_eq!(scene.textures[mr_id.0 as usize].pixels.as_ptr(), mr_ptr);

        // Cross-check a sample pixel in each cascade against direct 2D sin/cos formulas.
        let n = OCEAN_ATLAS_RES;
        let atlas_w = n * 3;
        let wind_norm = clamp_f64(vmax / 62.0, 0.18, 1.3);
        let phase = time_s * 0.4;
        let tau = core::f64::consts::TAU;
        let atlas = &scene.textures[atlas_id.0 as usize].pixels;
        for (cascade, &freq) in OCEAN_CASCADE_FREQS.iter().enumerate() {
            let amp = [0.42, 0.28, 0.16][cascade] * wind_norm;
            for (i, j) in [(0, 0), (7, 13), (31, 29)] {
                let u = i as f64 / n as f64;
                let v = j as f64 / n as f64;
                let w1 = sin(tau * (u * freq + 0.5 * v * freq) + phase * (1.0 + 0.3 * freq));
                let w2 = cos(tau * (-0.5 * u * freq + v * freq) + phase * 0.7);
                let w3 = sin(tau * (2.0 * u * freq - v * freq) - phase * 1.2);
                let h = amp * (0.55 * w1 + 0.30 * w2 + 0.15 * w3);
                let expected_y = to_u8(0.5 + 0.45 * h);
                let off = (j * atlas_w + cascade * n + i) * 4;
                let diff = atlas[off + 1].abs_diff(expected_y);
                assert!(
                    diff <= 1,
                    "cascade={cascade} ({i},{j}): got {} expected {expected_y}",
                    atlas[off + 1]
                );
            }
        }
    }

    /// Verifies `to_u8` clamps out-of-range inputs and rounds midpoints deterministically.
    #[test]
    fn to_u8_clamps_and_rounds_boundaries() {
        assert_eq!(to_u8(-1.0), 0);
        assert_eq!(to_u8(0.0), 0);
        assert_eq!(to_u8(0.5), 128);
        assert_eq!(to_u8(1.0), 255);
        assert_eq!(to_u8(2.5), 255);
    }
}
