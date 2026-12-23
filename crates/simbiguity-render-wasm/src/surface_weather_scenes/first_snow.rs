//! First snowfall showcase (`#scene=firstsnow`) driven by `simbiguity-snow`.

use simbiguity_math::float::clamp_f64;
use simbiguity_math::{Mat4, Quat, Vec3};
use simbiguity_render::{Look, Mesh, Scene, SurfaceWeather};
use simbiguity_snow::accumulate::accumulate_element;
use simbiguity_snow::SnowElement;

use super::{add_boxes, add_unit_cube, MatSpec};

/// Steps `simbiguity-snow::accumulate::accumulate_element` for a 5-hour winter
/// snowfall on flat ground, returning the resulting `(snow_accumulation,
/// snow_albedo)` for [`first_snow_scene`].
#[inline(never)]
pub fn simulate_first_snow() -> (f64, f64) {
    if let Ok(mut flat) = SnowElement::new(Vec3::Y, 1.0) {
        for _ in 0..30 {
            let _ = accumulate_element(&mut flat, -2.6, 4.5, 0.72, 0.84, 600.0);
            flat.age_s += 600.0;
        }
        return (
            clamp_f64(flat.coverage(), 0.0, 1.0),
            clamp_f64(flat.albedo(), 0.55, 0.92),
        );
    }
    (0.95, 0.85)
}

fn branch_transform(start: Vec3, end: Vec3, radius: f64) -> Mat4 {
    let dir = end - start;
    let len = dir.length().max(1e-4);
    let u = dir / len;
    let ref_v = if u.x.abs() < 0.9 { Vec3::X } else { Vec3::Z };
    let t1 = ref_v.cross(u).normalize().unwrap_or(Vec3::X);
    let t2 = u.cross(t1).normalize().unwrap_or(Vec3::Z);
    let mid = (start + end) * 0.5;
    Mat4 {
        m: [
            t1.x * radius,
            t1.y * radius,
            t1.z * radius,
            0.0,
            u.x * len,
            u.y * len,
            u.z * len,
            0.0,
            t2.x * radius,
            t2.y * radius,
            t2.z * radius,
            0.0,
            mid.x,
            mid.y,
            mid.z,
            1.0,
        ],
    }
}

#[cfg(any(target_arch = "wasm32", test))]
pub(super) const FIRST_SNOW_ACC: f64 = 1.0;
#[cfg(any(target_arch = "wasm32", test))]
pub(super) const FIRST_SNOW_ALB: f64 = 0.846_252_842_063_872_9;

/// First snow settling on a cottage's pitched roof, windowsill ledge, fence
/// rail and the upper faces of winter tree branches while vertical brick walls,
/// trunk and overhanging roof eaves stay completely snow-free (`#scene=firstsnow`).
#[inline(never)]
pub fn first_snow_scene() -> Scene {
    let mut s = Scene::new();
    s.ev100 = 13.4;
    s.ambient_lux = 11_000.0;
    s.clear = [0.58, 0.72, 0.88, 1.0];
    #[cfg(target_arch = "wasm32")]
    let (snow_acc, snow_alb) = (FIRST_SNOW_ACC, FIRST_SNOW_ALB);
    #[cfg(not(target_arch = "wasm32"))]
    let (snow_acc, snow_alb) = simulate_first_snow();
    s.surface_weather = SurfaceWeather {
        snow_accumulation: snow_acc,
        snow_albedo: snow_alb,
        snow_glint: 0.85,
        ..SurfaceWeather::NONE
    };

    let slab = add_unit_cube(&mut s);
    let cyl = s.add_mesh(Mesh::cylinder(1.0, 1.0, 22));

    const SPECS: &[MatSpec] = &[
        MatSpec::catalog("sandstone", 51, 0.88, true).tint([0.36, 0.34, 0.30]),
        MatSpec::catalog("brick", 52, 0.85, true),
        MatSpec::catalog("slate", 53, 0.74, true),
        MatSpec::catalog("walnut", 55, 0.75, true),
        MatSpec::catalog("oak", 54, 0.88, true).tint([0.34, 0.24, 0.16]),
    ];
    const EMISSIVES: &[([f32; 3], f32, f32)] = &[([1.0, 0.72, 0.30], 0.18, 1_900.0)];
    let mats = MatSpec::build_list(SPECS, EMISSIVES);
    let slate = mats[2];
    let bark = mats[4];
    // 0 ground, 1 brick, 2 slate, 3 timber, 4 bark, 5 cottage_window.
    const BOXES: &[([f32; 3], [f32; 3], u8)] = &[
        ([0.0, -0.05, -0.5], [22.0, 0.10, 22.0], 0),
        ([-1.15, 1.05, -1.0], [3.1, 2.1, 2.3], 1),
        ([-1.70, 1.18, 0.16], [0.95, 0.85, 0.06], 5),
        ([-1.70, 0.72, 0.26], [1.12, 0.08, 0.22], 3),
        ([-0.43, 0.90, 0.16], [0.78, 1.80, 0.06], 3),
        ([-0.43, 1.88, 0.32], [1.06, 0.09, 0.38], 2),
        ([-1.15, 2.24, -1.0], [3.04, 0.34, 1.48], 1),
        ([-1.15, 2.52, -1.0], [3.04, 0.28, 0.68], 1),
        ([-2.00, 3.05, -1.35], [0.46, 1.05, 0.46], 1),
        ([-2.00, 3.60, -1.35], [0.58, 0.08, 0.58], 2),
        ([0.95, 0.42, 1.15], [0.11, 0.84, 0.11], 3),
        ([1.95, 0.42, 1.15], [0.11, 0.84, 0.11], 3),
        ([2.95, 0.42, 1.15], [0.11, 0.84, 0.11], 3),
        ([1.95, 0.68, 1.15], [2.15, 0.09, 0.08], 3),
        ([1.95, 0.34, 1.15], [2.15, 0.09, 0.08], 3),
    ];
    add_boxes(&mut s, slab, &mats, BOXES);

    let pitch = 28.0_f64.to_radians();
    for &sign in &[1.0_f64, -1.0_f64] {
        let roof = Mat4::translation(Vec3::new(-1.15, 2.52, -1.0 + 0.72 * sign))
            * Mat4::rotation(Quat::from_axis_angle(Vec3::X, pitch * sign))
            * Mat4::scale(Vec3::new(3.75, 0.14, 1.96));
        s.add_node(slab, roof, slate);
    }

    const BRANCHES: &[([f32; 3], [f32; 3], f32)] = &[
        ([1.95, 0.0, -0.65], [1.95, 2.25, -0.65], 0.19),
        ([1.95, 1.68, -0.65], [0.83, 2.02, -0.13], 0.125),
        ([1.95, 1.80, -0.65], [3.27, 2.08, -0.33], 0.125),
        ([1.95, 1.96, -0.65], [2.87, 2.38, -1.57], 0.110),
        ([1.95, 2.04, -0.65], [1.13, 2.52, -1.37], 0.110),
        ([1.95, 2.15, -0.65], [2.17, 2.95, 0.25], 0.095),
        ([1.43, 1.85, -0.41], [0.60, 1.92, 0.43], 0.085),
        ([2.57, 1.95, -0.50], [3.57, 2.00, 0.21], 0.085),
        ([2.45, 2.18, -1.15], [3.37, 2.32, -1.80], 0.075),
        ([1.57, 2.28, -1.00], [0.73, 2.55, -1.75], 0.075),
    ];
    for &(a, b, r) in BRANCHES {
        let xf = branch_transform(
            Vec3::new(f64::from(a[0]), f64::from(a[1]), f64::from(a[2])),
            Vec3::new(f64::from(b[0]), f64::from(b[1]), f64::from(b[2])),
            f64::from(r),
        );
        s.add_node(cyl, xf, bark);
    }

    MatSpec::finish_outdoor_sun(&mut s, 24.0, 38.0, 0.32, 0x5700_0027, 36_000.0);
    Look::realistic()
        .with_render_scale(0.65)
        .apply_to_scene(&mut s);
    s
}
