//! Flattens three- and four-cascade spectral [`OceanLayer`] clipmaps into
//! world-space [`TraceTriangle`]s matching `ocean.vert`.

use simbiguity_math::{float, Vec3};

use crate::ocean::OceanLayer;
use crate::scene::{Scene, Texture};
use crate::trace::outdoor::TraceBuilder;

/// Returns a cloned outdoor [`crate::ibl::SkyIbl`] when it carries a populated
/// specular mip pyramid physically scaled to `scene.ambient_lux`, so path-traced
/// sky misses match live sky reflections without blacking out SH-only skies.
pub(crate) fn trace_outdoor_sky_ibl(scene: &Scene) -> Option<crate::ibl::SkyIbl> {
    let ibl = scene
        .sky_ibl
        .as_ref()
        .filter(|i| i.outdoor && i.mip_count > 0 && !i.texels.is_empty())?;
    if scene.ambient_lux > 0.0 {
        let irr = ibl.sh.irradiance(Vec3::Y);
        let luma = 0.2126 * irr[0] + 0.7152 * irr[1] + 0.0722 * irr[2];
        if luma < scene.ambient_lux * 0.1 {
            return None;
        }
    }
    Some(ibl.clone())
}

fn smoothstep_f64(edge0: f64, edge1: f64, x: f64) -> f64 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[allow(clippy::too_many_arguments)]
fn sample_ocean_cascade(
    atlas: &Texture,
    world_xz: [f64; 2],
    cascade: usize,
    inv_size: f64,
    n_i: usize,
    max_disp_xz: f64,
    max_height: f64,
    float_atlas: bool,
) -> (Vec3, Vec3) {
    let u = world_xz[0] * inv_size;
    let v = world_xz[1] * inv_size;
    let fx = (u - float::floor(u)) * n_i as f64;
    let fz = (v - float::floor(v)) * n_i as f64;
    let x0 = (float::floor(fx) as isize).rem_euclid(n_i as isize) as usize;
    let z0 = (float::floor(fz) as isize).rem_euclid(n_i as isize) as usize;
    let x1 = (x0 + 1) % n_i;
    let z1 = (z0 + 1) % n_i;
    let tx = fx - float::floor(fx);
    let tz = fz - float::floor(fz);
    let x_off = cascade * n_i;
    let w = atlas.width as usize;
    let is_f16 = float_atlas && atlas.pixels.len() >= w * (atlas.height as usize) * 8;

    let fetch = |ax: usize, ay: usize| -> [f64; 4] {
        if is_f16 {
            let base = (ay * w + ax) * 8;
            if base + 7 < atlas.pixels.len() {
                let read_f16 = |k: usize| {
                    let lo = atlas.pixels[base + k * 2];
                    let hi = atlas.pixels[base + k * 2 + 1];
                    f64::from(crate::ocean::f16_to_f32(u16::from_le_bytes([lo, hi])))
                };
                return [read_f16(0), read_f16(1), read_f16(2), read_f16(3)];
            }
            return [0.0, 0.0, 0.0, 0.0];
        }
        let base = (ay * w + ax) * 4;
        if base + 3 < atlas.pixels.len() {
            [
                f64::from(atlas.pixels[base]) / 255.0,
                f64::from(atlas.pixels[base + 1]) / 255.0,
                f64::from(atlas.pixels[base + 2]) / 255.0,
                f64::from(atlas.pixels[base + 3]) / 255.0,
            ]
        } else {
            [0.5, 0.5, 0.5, 0.0]
        }
    };
    let bilerp = |y_off: usize| -> [f64; 4] {
        let c00 = fetch(x_off + x0, y_off + z0);
        let c10 = fetch(x_off + x1, y_off + z0);
        let c01 = fetch(x_off + x0, y_off + z1);
        let c11 = fetch(x_off + x1, y_off + z1);
        core::array::from_fn(|k| {
            let a = c00[k] + (c10[k] - c00[k]) * tx;
            let b = c01[k] + (c11[k] - c01[k]) * tx;
            a + (b - a) * tz
        })
    };

    let df = bilerp(0);
    let nf = bilerp(n_i);
    if is_f16 {
        let disp = Vec3::new(df[0], df[1], df[2]);
        let norm = Vec3::new(nf[0], 1.0, nf[1]).normalize().unwrap_or(Vec3::Y);
        return (disp, norm);
    }
    let disp = Vec3::new(
        (df[0] * 2.0 - 1.0) * max_disp_xz,
        (df[1] * 2.0 - 1.0) * max_height,
        (df[2] * 2.0 - 1.0) * max_disp_xz,
    );
    let norm = Vec3::new(nf[0] * 2.0 - 1.0, nf[1].max(0.08), nf[2] * 2.0 - 1.0)
        .normalize()
        .unwrap_or(Vec3::Y);
    (disp, norm)
}

fn eval_ocean_point(ocean: &OceanLayer, atlas: Option<&Texture>, wx: f64, wz: f64) -> (Vec3, Vec3) {
    let Some(tex) = atlas else {
        return (Vec3::new(wx, 0.0, wz), Vec3::Y);
    };
    let n_i = (ocean.atlas_res as usize).max(4);
    let dist = float::sqrt(wx * wx + wz * wz);
    let has_c4 = ocean.detail.cascade4_size > 0.0 && (tex.width as usize) >= n_i * 4;
    let sizes = [
        ocean.cascade_sizes[0],
        ocean.cascade_sizes[1],
        ocean.cascade_sizes[2],
        ocean.detail.cascade4_size,
    ];
    let weights = if has_c4 {
        [
            smoothstep_f64(3200.0, 700.0, dist),
            smoothstep_f64(900.0, 180.0, dist),
            smoothstep_f64(260.0, 55.0, dist),
            smoothstep_f64(75.0, 16.0, dist),
        ]
    } else {
        [
            smoothstep_f64(3200.0, 800.0, dist),
            smoothstep_f64(750.0, 140.0, dist),
            smoothstep_f64(180.0, 35.0, dist),
            0.0,
        ]
    };
    let mut disp = Vec3::ZERO;
    let mut slope_x = 0.0;
    let mut slope_z = 0.0;
    let count = if has_c4 { 4 } else { 3 };
    for ci in 0..count {
        let w = weights[ci];
        if w <= 0.001 {
            continue;
        }
        let inv_size = 1.0 / f64::from(sizes[ci].max(1e-3));
        let (d, n) = sample_ocean_cascade(
            tex,
            [wx, wz],
            ci,
            inv_size,
            n_i,
            f64::from(ocean.max_disp_xz.max(1e-3)),
            f64::from(ocean.max_height.max(1e-3)),
            ocean.detail.float_atlas,
        );
        disp += d * w;
        let inv_ny = 1.0 / n.y.max(0.12);
        slope_x += n.x * inv_ny * w;
        slope_z += n.z * inv_ny * w;
    }
    let norm = Vec3::new(slope_x, 1.0, slope_z)
        .normalize()
        .unwrap_or(Vec3::Y);
    (Vec3::new(wx + disp.x, disp.y, wz + disp.z), norm)
}

pub(super) fn append_ocean_layer(
    scene: &Scene,
    tex_means: &[[f32; 3]],
    exp: f64,
    out: &mut TraceBuilder<'_>,
) {
    let Some(ocean) = &scene.ocean else {
        return;
    };
    if !ocean.visible {
        return;
    }
    let mut mat = crate::scene::resolve_textured_material(ocean.material, tex_means);
    mat.color = ocean.water_color;
    let mat_idx = out.push_material(&mat, exp, false, 0.0);
    let atlas = scene.textures.get(ocean.atlas_texture.0 as usize);
    let slices = ocean.clipmap.ring_slices;

    for lv in &ocean.clipmap.levels {
        let (ox, oz) = lv.world_origin();
        let mesh = if lv.level == 0 {
            scene.meshes.get(ocean.center_mesh.0 as usize)
        } else {
            scene.meshes.get(ocean.ring_mesh.0 as usize)
        };
        let Some(mesh) = mesh else {
            continue;
        };
        let ranges: [(usize, usize); 2] = if lv.level == 0 {
            [(0, mesh.indices.len()), (0, 0)]
        } else {
            let (tf, tc) = slices.trims[lv.trim_index()];
            [(0, slices.outer_count as usize), (tf as usize, tc as usize)]
        };
        for (first, count) in ranges {
            if count == 0 {
                continue;
            }
            let Some(indices) = mesh.indices.get(first..first + count) else {
                continue;
            };
            for tri in indices.chunks_exact(3) {
                let eval = |vi: usize| {
                    let p = mesh.position(vi);
                    let wx = ox + p.x * lv.spacing;
                    let wz = oz + p.z * lv.spacing;
                    eval_ocean_point(ocean, atlas, wx, wz)
                };
                let (p0, n0) = eval(tri[0] as usize);
                let (p1, n1) = eval(tri[1] as usize);
                let (p2, n2) = eval(tri[2] as usize);
                out.push_triangle([p0, p1, p2], [n0, n1, n2], mat_idx);
            }
        }
    }
}
