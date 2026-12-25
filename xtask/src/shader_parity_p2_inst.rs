//! Exact `f64` Rust reference emitters for P2 instanced/billboard vertex GLSL
//! shaders (`impostor.vert` and `grass.vert`) evaluated via Transform Feedback.

use std::fmt::Write as _;

use simbiguity_math::{float, Vec2, Vec3};
use simbiguity_plants::grass::{GrassConfig, GrassField, WindField};
use simbiguity_render::scene::Impostor;

use crate::shader_parity_json::{write_arr3, write_u32_slice, write_vec3};

/// Quaternion-vector rotation `q * v * q^-1` matching `grass.vert::qrot`.
pub(crate) fn qrot(q: [f64; 4], v: Vec3) -> Vec3 {
    let u = Vec3::new(q[0], q[1], q[2]);
    let t = u.cross(v) * 2.0;
    v + t * q[3] + u.cross(t)
}

/// Inverse quaternion rotation matching `impostor.vert::qrot_inv`.
pub(crate) fn qrot_inv(q: [f64; 4], v: Vec3) -> Vec3 {
    qrot([-q[0], -q[1], -q[2], q[3]], v)
}

/// Appends `"impostor":{...}` verifying `impostor.vert`'s 3rd copy of `oct_encode`
/// directly against `Impostor::encode_direction`, plus inverse quaternion rotation.
pub(crate) fn write_impostor_section(out: &mut String) {
    let grid = 8.0;
    let radius = 1.5;
    let q_id = [0.0, 0.0, 0.0, 1.0];
    let ang = 0.7_f64;
    let q_yaw = [0.0, (ang * 0.5).sin(), 0.0, (ang * 0.5).cos()];
    let cases = [
        (
            "upper_front",
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(2.0, 3.0, 4.0),
            q_id,
            [0.5, 0.5],
        ),
        (
            "lower_back_fold",
            Vec3::new(1.0, 2.0, 0.0),
            Vec3::new(-2.0, -3.0, -3.5),
            q_id,
            [0.25, 0.75],
        ),
        (
            "lower_right_fold",
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(4.0, -2.5, 1.5),
            q_id,
            [0.8, 0.2],
        ),
        (
            "rotated_yaw",
            Vec3::new(0.0, 1.0, 0.0),
            Vec3::new(3.0, 1.5, -2.0),
            q_yaw,
            [0.3, 0.6],
        ),
        (
            "zenith_up_hint",
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(0.02, 5.0, 0.01),
            q_id,
            [0.5, 0.5],
        ),
    ];

    let _ = write!(
        out,
        ",\"impostor\":{{\"grid\":{grid},\"radius\":{radius},\"cases\":["
    );
    for (i, &(name, center, eye, q, uv_in)) in cases.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        let view_dir = (eye - center).normalize().expect("unit");
        let up_hint = if view_dir.y.abs() > 0.98 {
            Vec3::Z
        } else {
            Vec3::Y
        };
        let right = up_hint.cross(view_dir).normalize().expect("unit");
        let up = view_dir.cross(right);
        let quad_pos = (0.5, -0.25);
        let world = center + (right * quad_pos.0 + up * quad_pos.1) * radius;
        let normal = (view_dir * 0.45 + Vec3::new(0.0, 0.85, 0.0))
            .normalize()
            .expect("unit");
        let local_view = qrot_inv(q, view_dir).normalize().expect("unit");
        let oct = Impostor::encode_direction(local_view);
        let cx = float::floor((oct[0] * 0.5 + 0.5) * grid).clamp(0.0, grid - 1.0);
        let cy = float::floor((oct[1] * 0.5 + 0.5) * grid).clamp(0.0, grid - 1.0);
        let uv_out = [(cx + uv_in[0]) / grid, (cy + uv_in[1]) / grid];
        let _ = write!(out, "{{\"name\":\"{name}\",\"center\":");
        write_vec3(out, center);
        out.push_str(",\"eye\":");
        write_vec3(out, eye);
        let _ = write!(
            out,
            ",\"rot\":[{},{},{},{}],\"quadPos\":[{},{}],\"uvIn\":[{},{}],\"expectedWorld\":",
            q[0], q[1], q[2], q[3], quad_pos.0, quad_pos.1, uv_in[0], uv_in[1]
        );
        write_vec3(out, world);
        out.push_str(",\"expectedNormal\":");
        write_vec3(out, normal);
        let _ = write!(out, ",\"expectedUv\":[{},{}]}}", uv_out[0], uv_out[1]);
    }
    out.push_str("]}");
}

/// Appends `"grass":{...}` verifying `grass.vert` RGBA8 bend decode, quadratic
/// cantilever displacement & droop, bent normal, and gust tint against `GrassField`.
pub(crate) fn write_grass_section(out: &mut String) {
    let cfg = GrassConfig {
        cols: 4,
        rows: 4,
        origin_xz: Vec2::new(-8.0, -8.0),
        span_xz: Vec2::new(16.0, 16.0),
        ..GrassConfig::default()
    };
    let mut field = GrassField::new(cfg).expect("valid grass config");
    let mut wind = WindField::new(13);
    wind.set_wind(Vec2::new(7.5, -3.5), 2.5);
    for _ in 0..30 {
        wind.step(1.0 / 30.0);
        field.step(1.0 / 30.0, &wind);
    }
    let mut packed = Vec::new();
    field.pack_bend_rgba8(&mut packed);
    let max_bend = 0.65;
    let inv_span = (1.0 / cfg.span_xz.x, 1.0 / cfg.span_xz.y);

    let q_yaw = [0.0, (0.6_f64).sin(), 0.0, (0.6_f64).cos()];
    let queries = [
        (
            "blade_root",
            1usize,
            1usize,
            Vec3::new(0.05, 0.0, 0.0),
            0.8,
            [0.0, 0.0, 0.0, 1.0],
        ),
        ("blade_mid", 2, 1, Vec3::new(0.02, 0.5, 0.01), 1.0, q_yaw),
        ("blade_tip", 2, 2, Vec3::new(0.0, 1.0, 0.0), 1.2, q_yaw),
        (
            "blade_tip_tile33",
            3,
            3,
            Vec3::new(-0.02, 1.0, 0.03),
            0.9,
            [0.0, 0.0, 0.0, 1.0],
        ),
    ];

    let _ = write!(
        out,
        ",\"grass\":{{\"cols\":{},\"rows\":{},\"bounds\":[{},{},{},{}],\"maxBend\":{max_bend},\"bendWords\":",
        cfg.cols, cfg.rows, cfg.origin_xz.x, cfg.origin_xz.y, inv_span.0, inv_span.1
    );
    write_u32_slice(out, &packed);
    out.push_str(",\"cases\":[");
    for (i, &(name, col, row, apos, h, q)) in queries.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        let root = field.tile_center(col, row);
        let word = packed[row * cfg.cols + col];
        let r_b = (word & 0xFF) as f64;
        let g_b = ((word >> 8) & 0xFF) as f64;
        let b_b = ((word >> 16) & 0xFF) as f64;
        let tile_bx = ((r_b - 128.0) / 127.0) * max_bend;
        let tile_bz = ((g_b - 128.0) / 127.0) * max_bend;
        let gust = b_b / 255.0;
        // Mirror per-clump stiffness and phase jitter from `site/js/shaders/grass.vert`.
        let ign = |x: f64, z: f64| -> f64 {
            let d = x * 0.067_110_56 + z * 0.005_837_15;
            let f = 52.982_918_9 * (d - d.floor());
            f - f.floor()
        };
        let h1 = ign(root.x, root.z);
        let h2 = ign(root.x + 17.0, root.z + 31.0);
        let stiffness = 0.78 + 0.44 * h1;
        let phase_angle = (h2 - 0.5) * 0.28;
        let cp = phase_angle.cos();
        let sp = phase_angle.sin();
        let bx = (tile_bx * cp - tile_bz * sp) * stiffness;
        let bz = (tile_bx * sp + tile_bz * cp) * stiffness;
        let t = apos.y.clamp(0.0, 1.0);
        let bend_mag = float::sqrt(bx * bx + bz * bz);
        let droop = (0.42 * bend_mag * bend_mag).min(0.55);
        let local = qrot(q, apos * h);
        let disp = Vec3::new(bx * t * t * h, -droop * t * t * h, bz * t * t * h);
        let world = root + local + disp;
        let anorm = Vec3::new(0.0, 0.2, 0.979_795_897)
            .normalize()
            .expect("unit");
        let n0 = qrot(q, anorm).normalize().expect("unit");
        let tilt = Vec3::new(-bx * 0.65 * t, 0.0, -bz * 0.65 * t);
        let normal = (n0 * 0.42 + Vec3::Y * 0.58 + tilt)
            .normalize()
            .expect("unit");
        let wh = 1.0 + 0.35 * gust * t;
        let tint_in = [0.22, 0.48, 0.14];
        let tint_out = tint_in.map(|c| c * wh);

        let _ = write!(out, "{{\"name\":\"{name}\",\"pos\":");
        write_vec3(out, apos);
        out.push_str(",\"normal\":");
        write_vec3(out, anorm);
        let _ = write!(
            out,
            ",\"instPosScale\":[{},{},{},{h}],\"instRot\":[{},{},{},{}],\
            \"instTint\":[{},{},{},1.0],\"expectedWorld\":",
            root.x, root.y, root.z, q[0], q[1], q[2], q[3], tint_in[0], tint_in[1], tint_in[2]
        );
        write_vec3(out, world);
        out.push_str(",\"expectedNormal\":");
        write_vec3(out, normal);
        out.push_str(",\"expectedTint\":");
        write_arr3(out, tint_out);
        out.push('}');
    }
    out.push_str("]}");
}
