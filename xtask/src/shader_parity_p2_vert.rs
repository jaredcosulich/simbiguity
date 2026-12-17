//! Exact `f64` Rust reference emitters for P2 clipmap surface vertex GLSL
//! shaders (`terrain.vert` and `ocean.vert`) evaluated via Transform Feedback.

use std::fmt::Write as _;

use simbiguity_math::{float, Vec3};
use simbiguity_render::clipmap::{Clipmap, ClipmapConfig, ProceduralTerrain};

use crate::shader_parity_json::{write_arr3, write_u32_slice, write_u8_slice, write_vec3};
use crate::shader_parity_p1::smoothstep;

/// Appends `"terrain":{...}` verifying `terrain.vert` against `Clipmap::morphed_height`,
/// toroidal atlas height decode, and central-difference normals.
pub(crate) fn write_terrain_section(out: &mut String) {
    let cfg = ClipmapConfig {
        grid_size: 16,
        levels: 3,
        base_spacing: 2.0,
        min_height: -20.0,
        max_height: 380.0,
    };
    let hf = ProceduralTerrain::default();
    let mut cm = Clipmap::new(cfg);
    cm.update(10.0, -6.0, &hf);
    let (aw, ah) = cm.atlas_size();
    let tile = cfg.tile_size() as i64;
    let half_n = (cfg.validated_grid_size() / 2) as i32;

    let queries = [
        ("l0_interior", 0usize, 2i32, -3i32),
        ("l0_odd_morph_x", 0, 7, 2),
        ("l0_odd_morph_diag", 0, 7, 7),
        ("l0_even_border", 0, 8, 2),
        ("l1_odd_morph", 1, -7, 4),
        ("l2_coarsest_border", 2, 7, -7),
    ];

    let _ = write!(
        out,
        ",\"terrain\":{{\"atlasWidth\":{aw},\"atlasHeight\":{ah},\"tileSize\":{tile},\
        \"minHeight\":{},\"heightScale\":{},\"levels\":{},\"halfN\":{half_n},\"atlasWords\":",
        cfg.min_height,
        cfg.max_height - cfg.min_height,
        cfg.levels
    );
    write_u32_slice(out, cm.atlas_words());
    out.push_str(",\"cases\":[");
    for (i, &(name, level, ix, iz)) in queries.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        let lv = &cm.levels[level];
        let (rx, rz) = lv.world_origin();
        let h = cm.morphed_height(level, ix, iz);
        let fetch = |ox: i32, oz: i32| {
            cfg.decode_height_u16(
                lv.cached_u16(lv.origin_gx + i64::from(ox), lv.origin_gz + i64::from(oz)),
            )
        };
        let hx = (fetch(ix + 1, iz) - fetch(ix - 1, iz)) / (2.0 * lv.spacing);
        let hz = (fetch(ix, iz + 1) - fetch(ix, iz - 1)) / (2.0 * lv.spacing);
        let normal = Vec3::new(-hx, 1.0, -hz).normalize().unwrap_or(Vec3::Y);
        let world = Vec3::new(
            rx + f64::from(ix) * lv.spacing,
            h,
            rz + f64::from(iz) * lv.spacing,
        );
        let base_x = lv.origin_gx.rem_euclid(tile);
        let base_z = lv.origin_gz.rem_euclid(tile);
        let _ = write!(
            out,
            "{{\"name\":\"{name}\",\"ix\":{ix},\"iz\":{iz},\"level\":{level},\
            \"ring\":[{rx},{rz},{},{half_n}],\"atlas\":[{base_x},{base_z},{tile},{level}],\
            \"expectedWorld\":",
            lv.spacing
        );
        write_vec3(out, world);
        out.push_str(",\"expectedNormal\":");
        write_vec3(out, normal);
        out.push('}');
    }
    out.push_str("]}");
}

/// Evaluates one cascade bilinear sample from a `3N x 2N` RGBA8 ocean atlas matching `ocean.vert`.
pub(crate) fn sample_ocean_cascade(
    atlas: &[u8],
    n_i: usize,
    cascade: usize,
    world_xz: (f64, f64),
    inv_size: f64,
    max_disp_xz: f64,
    max_height: f64,
) -> (Vec3, Vec3, f64) {
    let w = 3 * n_i;
    let fract = |v: f64| v - float::floor(v);
    let fx = fract(world_xz.0 * inv_size) * n_i as f64;
    let fz = fract(world_xz.1 * inv_size) * n_i as f64;
    let x0 = (float::floor(fx) as i64).rem_euclid(n_i as i64) as usize;
    let z0 = (float::floor(fz) as i64).rem_euclid(n_i as i64) as usize;
    let x1 = (x0 + 1) % n_i;
    let z1 = (z0 + 1) % n_i;
    let tx = fract(fx);
    let tz = fract(fz);
    let x_off = cascade * n_i;
    let fetch = |x: usize, y: usize| -> [f64; 4] {
        let idx = (y * w + x) * 4;
        core::array::from_fn(|k| f64::from(atlas[idx + k]) / 255.0)
    };
    let bilerp = |y_off: usize| -> [f64; 4] {
        let a = fetch(x_off + x0, y_off + z0);
        let b = fetch(x_off + x1, y_off + z0);
        let c = fetch(x_off + x0, y_off + z1);
        let d = fetch(x_off + x1, y_off + z1);
        core::array::from_fn(|k| {
            let t0 = a[k] * (1.0 - tx) + b[k] * tx;
            let t1 = c[k] * (1.0 - tx) + d[k] * tx;
            t0 * (1.0 - tz) + t1 * tz
        })
    };
    let df = bilerp(0);
    let nf = bilerp(n_i);
    let disp = Vec3::new(
        (df[0] * 2.0 - 1.0) * max_disp_xz,
        (df[1] * 2.0 - 1.0) * max_height,
        (df[2] * 2.0 - 1.0) * max_disp_xz,
    );
    let norm = Vec3::new(nf[0] * 2.0 - 1.0, nf[1].max(0.08), nf[2] * 2.0 - 1.0)
        .normalize()
        .unwrap_or(Vec3::Y);
    (disp, norm, df[3])
}

/// Evaluates `ocean.vert::eval_ocean` across all 3 cascades with distance attenuation.
pub(crate) fn eval_ocean_cpu(
    atlas: &[u8],
    n_i: usize,
    inv_sizes: [f64; 3],
    scales: (f64, f64, f64),
    world_xz: (f64, f64),
    dist: f64,
) -> (Vec3, Vec3, f64) {
    let (max_disp_xz, max_height, foam_strength) = scales;
    let ws = [
        smoothstep(3200.0, 800.0, dist),
        smoothstep(750.0, 140.0, dist),
        smoothstep(180.0, 35.0, dist),
    ];
    let mut disp = Vec3::ZERO;
    let mut sx = 0.0;
    let mut sz = 0.0;
    let mut foam = 0.0;
    for c in 0..3 {
        if ws[c] > 0.001 {
            let (dc, nc, fc) = sample_ocean_cascade(
                atlas,
                n_i,
                c,
                world_xz,
                inv_sizes[c],
                max_disp_xz,
                max_height,
            );
            disp += dc * ws[c];
            let ny = nc.y.max(0.12);
            sx += (nc.x / ny) * ws[c];
            sz += (nc.z / ny) * ws[c];
            foam += fc * ws[c];
        }
    }
    let norm = Vec3::new(sx, 1.0, sz).normalize().unwrap_or(Vec3::Y);
    (disp, norm, (foam * foam_strength).clamp(0.0, 1.0))
}

/// Evaluates one `ocean.vert` clipmap vertex including odd-border morphing and water/foam tint.
#[allow(clippy::too_many_arguments)]
pub(crate) fn eval_ocean_morphed_case(
    atlas: &[u8],
    n_i: usize,
    inv_sizes: [f64; 3],
    scales: (f64, f64, f64),
    water: [f64; 4],
    level: i32,
    levels: i32,
    half_n: f64,
    ix: i32,
    iz: i32,
    spacing: f64,
    rx0: f64,
    rz0: f64,
) -> (Vec3, Vec3, [f64; 3]) {
    let rel = (rx0 + f64::from(ix) * spacing, rz0 + f64::from(iz) * spacing);
    let dist = float::sqrt(rel.0 * rel.0 + rel.1 * rel.1);
    let (d_fine, n_fine, f_fine) = eval_ocean_cpu(atlas, n_i, inv_sizes, scales, rel, dist);
    let d_ring = f64::from(ix.abs().max(iz.abs()));
    let start = half_n * 0.75;
    let alpha = if level + 1 < levels {
        ((d_ring - start) / (half_n - start).max(1.0)).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let odd_x = ix.abs() & 1;
    let odd_z = iz.abs() & 1;
    let (disp, norm, foam) = if alpha > 0.0 && (odd_x != 0 || odd_z != 0) {
        let ox = f64::from(odd_x) * spacing;
        let oz = f64::from(odd_z) * spacing;
        let pa = (rel.0 - ox, rel.1 - oz);
        let pb = (rel.0 + ox, rel.1 + oz);
        let (da, na, fa) = eval_ocean_cpu(
            atlas,
            n_i,
            inv_sizes,
            scales,
            pa,
            float::sqrt(pa.0 * pa.0 + pa.1 * pa.1),
        );
        let (db, nb, fb) = eval_ocean_cpu(
            atlas,
            n_i,
            inv_sizes,
            scales,
            pb,
            float::sqrt(pb.0 * pb.0 + pb.1 * pb.1),
        );
        let dm = d_fine * (1.0 - alpha) + (da + db) * (0.5 * alpha);
        let nab = (na + nb).normalize().unwrap_or(Vec3::Y);
        let nm = (n_fine * (1.0 - alpha) + nab * alpha)
            .normalize()
            .unwrap_or(Vec3::Y);
        let fm = f_fine * (1.0 - alpha) + 0.5 * (fa + fb) * alpha;
        (dm, nm, fm)
    } else {
        (d_fine, n_fine, f_fine)
    };
    let world = Vec3::new(rel.0 + disp.x, disp.y, rel.1 + disp.z);
    let crest = smoothstep(0.05, 0.65, disp.y / (scales.1 * 0.35).max(0.08))
        * (1.0 - norm.y * 0.85).clamp(0.0, 1.0);
    let depth_t = (1.0 - water[3] / 12.0).clamp(0.0, 1.0);
    let scatter = [
        0.03 + (0.08 - 0.03) * depth_t,
        0.22 + (0.36 - 0.22) * depth_t,
        0.24 + (0.34 - 0.24) * depth_t,
    ];
    let foam_col = [0.94, 0.96, 0.99];
    let foam_mask = smoothstep(0.08, 0.58, foam);
    let tint = core::array::from_fn(|k| {
        let wc = water[k] + scatter[k] * crest * 0.55;
        wc * (1.0 - foam_mask) + foam_col[k] * foam_mask
    });
    (world, norm, tint)
}

/// Appends `"ocean":{...}` verifying `ocean.vert` 3-cascade displacement, distance
/// attenuation, clipmap border morphing, and water/foam tinting.
pub(crate) fn write_ocean_section(out: &mut String) {
    let n_i = 8usize;
    let (aw, ah) = (3 * n_i, 2 * n_i);
    let mut atlas = vec![0u8; aw * ah * 4];
    for c in 0..3 {
        for z in 0..n_i {
            for x in 0..n_i {
                let ph = (x as f64 * 0.75 + z as f64 * 0.55 + c as f64 * 1.3).sin();
                let ch = (x as f64 * 0.45 - z as f64 * 0.85 + c as f64 * 0.7).cos();
                let dx = ((0.5 + 0.35 * ph) * 255.0).round() as u8;
                let dy = ((0.5 + 0.4 * ch) * 255.0).round() as u8;
                let dz = ((0.5 - 0.3 * ph) * 255.0).round() as u8;
                let fm = ((0.2 + 0.5 * ph.max(0.0)) * 255.0).round() as u8;
                let top = (z * aw + c * n_i + x) * 4;
                atlas[top..top + 4].copy_from_slice(&[dx, dy, dz, fm]);
                let nx = ((0.5 + 0.25 * ph) * 255.0).round() as u8;
                let ny = 240u8;
                let nz = ((0.5 - 0.22 * ch) * 255.0).round() as u8;
                let bot = ((n_i + z) * aw + c * n_i + x) * 4;
                atlas[bot..bot + 4].copy_from_slice(&[nx, ny, nz, 128]);
            }
        }
    }
    let inv_sizes = [1.0 / 250.0, 1.0 / 67.0, 1.0 / 17.0];
    let scales = (3.0, 2.5, 1.2);
    let water = [0.02_f64, 0.12, 0.22, 6.0];
    let half_n = 8.0_f64;
    let levels = 3i32;
    let cases: [(&str, i32, i32, i32, f64, f64, f64); 4] = [
        ("near_all_cascades", 0, 2, 1, 2.0, 0.0, 0.0),
        ("near_odd_morph", 0, 7, 3, 2.0, 0.0, 0.0),
        ("mid_two_cascades", 1, 4, 2, 40.0, 120.0, 80.0),
        ("far_swell_only", 2, 3, -2, 200.0, 600.0, -400.0),
    ];

    let _ = write!(
        out,
        ",\"ocean\":{{\"atlasWidth\":{aw},\"atlasHeight\":{ah},\"atlasRes\":{n_i},\
        \"cascade\":[{},{},{},{n_i}],\"scale\":[{},{},1.1,{}],\
        \"water\":[{},{},{},{}],\"atlasBytes\":",
        inv_sizes[0],
        inv_sizes[1],
        inv_sizes[2],
        scales.0,
        scales.1,
        scales.2,
        water[0],
        water[1],
        water[2],
        water[3]
    );
    write_u8_slice(out, &atlas);
    out.push_str(",\"cases\":[");
    for (i, &(name, level, ix, iz, spacing, rx0, rz0)) in cases.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        let (world, norm, tint) = eval_ocean_morphed_case(
            &atlas, n_i, inv_sizes, scales, water, level, levels, half_n, ix, iz, spacing, rx0, rz0,
        );
        let _ = write!(
            out,
            "{{\"name\":\"{name}\",\"ix\":{ix},\"iz\":{iz},\
            \"ring\":[{rx0},{rz0},{spacing},{half_n}],\"atlas\":[0,0,{levels},{level}],\
            \"expectedWorld\":",
        );
        write_vec3(out, world);
        out.push_str(",\"expectedNormal\":");
        write_vec3(out, norm);
        out.push_str(",\"expectedTint\":");
        write_arr3(out, tint);
        out.push('}');
    }
    out.push_str("]}");
}
