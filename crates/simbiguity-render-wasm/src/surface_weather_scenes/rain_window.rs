//! Rain streaking down a misted window pane over a warm lit room (`#scene=rainwindow`).

use simbiguity_math::Vec3;
use simbiguity_render::{
    catalog_material, Finish, Look, Material, MaterialWeather, Mesh, Scene, SurfaceWeather,
};

use super::{add_at, add_boxes, add_unit_cube, MatSpec};

#[cfg(any(target_arch = "wasm32", test))]
pub(super) const WASM_RAIN_WINDOW_MM_H: f64 = 16.666_666_666_666_668;

/// Rain streaking down a misted window pane with cleared vertical trails and
/// refracting water beads looking into a warm lit interior room (`#scene=rainwindow`).
#[inline(never)]
pub fn rain_window_scene() -> Scene {
    let mut s = Scene::new();
    s.ev100 = 4.6;
    s.ambient_lux = 16.0;
    s.clear = [0.025, 0.032, 0.048, 1.0];

    // Drive storm rain rate and wind slant from `simbiguity-weather::WeatherSim`.
    #[cfg(target_arch = "wasm32")]
    let rain_mm = WASM_RAIN_WINDOW_MM_H;
    #[cfg(not(target_arch = "wasm32"))]
    let rain_mm = {
        const SCRIPT: &[[f32; 5]] = &[
            [0.0, 0.92, 14.0, 8.5, 255.0],
            [1.0, 0.96, 18.0, 10.0, 260.0],
        ];
        MatSpec::step_weather(728, SCRIPT, 8, false)
            .map_or(16.0, |(r, _, _)| r)
            .max(14.0)
    };
    s.surface_weather = SurfaceWeather {
        rain_rate_mm_h: rain_mm,
        time_since_rain_s: 0.0,
        soak: 0.96,
        puddle_level: 0.55,
        dust: 0.08,
        wind_xz: [2.4, 0.0],
        time_s: 2.65,
        ..SurfaceWeather::NONE
    };

    let slab = add_unit_cube(&mut s);
    let cyl = s.add_mesh(Mesh::cylinder(0.18, 0.24, 28));
    let vase = s.add_mesh(Mesh::sphere(0.11, 20, 28));

    const SPECS: &[MatSpec] = &[
        MatSpec::catalog("brick", 61, 0.84, true),
        MatSpec::catalog("walnut", 62, 0.55, true),
        MatSpec::catalog("lime-plaster", 63, 0.86, false).tint([0.92, 0.84, 0.70]),
        MatSpec::catalog("oak", 64, 0.36, false).polished(),
        MatSpec::catalog("walnut", 65, 0.48, false),
        MatSpec::catalog("primed-canvas", 68, 0.55, false).tint([0.10, 0.42, 0.54]),
        MatSpec::catalog("brass", 66, 0.22, false).polished(),
        MatSpec::catalog("leather", 69, 0.72, false).tint([0.70, 0.14, 0.14]),
        MatSpec::catalog("porcelain", 67, 0.18, false)
            .polished()
            .tint([0.14, 0.34, 0.80]),
    ];
    let mut mats = MatSpec::build_list(SPECS, &[]);
    let cobalt_vase = mats[8];
    let lampshade = Material::emissive([1.0, 0.72, 0.32], 0.25, 42.0);
    let pendant = Material::emissive([1.0, 0.80, 0.44], 0.20, 58.0);
    mats.push(
        catalog_material("glass", Finish::Raw, 0.0, 0)
            .with_roughness(0.02)
            .with_transmission(1.0)
            .with_ior(1.52)
            .with_attenuation([0.96, 0.99, 0.97], 0.04)
            .with_weather(MaterialWeather::wet_glass(1.0)),
    );
    // 0 ext_brick, 1 frame_wood, 2 room_wall, 3 room_floor, 4 furniture,
    // 5 teal_art, 6 gold_frame, 7 crimson_book, 8 cobalt_vase, 9 rainy_glass.
    const BOXES: &[([f32; 3], [f32; 3], u8)] = &[
        ([0.0, -0.05, -0.85], [4.4, 0.10, 3.2], 3),
        ([0.0, 2.55, -0.85], [4.4, 0.10, 3.2], 2),
        ([0.0, 1.25, -2.35], [4.4, 2.6, 0.10], 2),
        ([-2.15, 1.25, -0.85], [0.10, 2.6, 3.2], 2),
        ([2.15, 1.25, -0.85], [0.10, 2.6, 3.2], 2),
        ([-0.32, 0.70, -0.78], [1.15, 0.06, 0.65], 4),
        ([-0.82, 0.34, -0.78], [0.07, 0.68, 0.52], 4),
        ([0.18, 0.34, -0.78], [0.07, 0.68, 0.52], 4),
        ([-0.56, 0.86, -0.82], [0.06, 0.28, 0.06], 6),
        ([0.06, 0.78, -0.88], [0.20, 0.10, 0.16], 7),
        ([0.88, 1.05, -2.05], [0.88, 2.1, 0.38], 4),
        ([0.70, 1.28, -1.96], [0.24, 0.26, 0.22], 7),
        ([1.02, 1.28, -1.96], [0.22, 0.22, 0.22], 8),
        ([0.82, 1.68, -1.96], [0.32, 0.20, 0.22], 6),
        ([-0.48, 1.56, -2.27], [0.92, 0.66, 0.04], 6),
        ([-0.48, 1.56, -2.24], [0.80, 0.54, 0.04], 5),
        ([0.0, 0.35, 0.65], [4.6, 0.78, 0.22], 0),
        ([0.0, 2.18, 0.65], [4.6, 0.84, 0.22], 0),
        ([-1.54, 1.25, 0.65], [1.56, 1.08, 0.22], 0),
        ([1.54, 1.25, 0.65], [1.56, 1.08, 0.22], 0),
        ([0.0, 0.74, 0.68], [1.66, 0.08, 0.28], 1),
        ([0.0, 1.76, 0.66], [1.62, 0.08, 0.24], 1),
        ([-0.77, 1.25, 0.66], [0.08, 1.06, 0.24], 1),
        ([0.77, 1.25, 0.66], [0.08, 1.06, 0.24], 1),
        ([0.0, 1.25, 0.66], [0.045, 0.98, 0.08], 1),
        ([0.0, 1.30, 0.66], [1.50, 0.045, 0.08], 1),
        ([0.0, 1.25, 0.65], [1.50, 0.98, 0.020], 9),
    ];
    add_boxes(&mut s, slab, &mats, BOXES);
    add_at(&mut s, cyl, Vec3::new(-0.56, 1.06, -0.82), lampshade);
    add_at(&mut s, vase, Vec3::new(-0.08, 0.84, -0.76), cobalt_vase);
    add_at(&mut s, vase, Vec3::new(0.30, 1.98, -1.25), pendant);

    // Warm interior lamps + dim cool exterior storm highlight to catch droplet glints.
    const POINTS: &[([f32; 3], f32, f32, [f32; 3])] = &[
        ([-0.56, 1.15, -0.78], 1_900.0, 9.0, [1.0, 0.74, 0.38]),
        ([0.30, 1.92, -1.25], 2_100.0, 10.0, [1.0, 0.84, 0.56]),
        ([-0.85, 2.05, 1.55], 420.0, 6.0, [0.66, 0.82, 1.0]),
    ];
    MatSpec::add_points(&mut s, POINTS);

    Look::realistic()
        .with_render_scale(0.65)
        .apply_to_scene(&mut s);
    s
}
