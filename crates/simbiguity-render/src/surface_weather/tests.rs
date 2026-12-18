//! Unit and acceptance tests for the unified surface weather layer.

use simbiguity_math::{Mat4, Vec3};

use crate::camera::OrbitCamera;
use crate::commands::{Command, CommandBuffer, Uniform};
use crate::frame::{encode_frame, FrameBuf};
use crate::mesh::Mesh;
use crate::scene::{Material, Scene};

use super::{
    apply_node_surface_weather, apply_surface_weather_to_material, catalog_porosity,
    evaluate_surface_weather, glass_rain_normal, puddle_coverage, puddle_hollow_height,
    puddle_ripple_normal, smoothstep, snow_slope_retention, wet_albedo, MaterialWeather,
    SurfaceWeather, PUDDLE_ROUGHNESS, SNOW_CRITICAL_SLOPE_COS, WATER_IOR,
};

fn luma(rgb: [f64; 3]) -> f64 {
    0.2126 * rgb[0] + 0.7152 * rgb[1] + 0.0722 * rgb[2]
}

/// Plan acceptance test (`wet_surface_darkens_by_porosity`, required `0`
/// violations): across porous vs sealed `simbiguity-materials` catalog
/// entries, porous wet surfaces darken strictly more than sealed ones, metals
/// and sealed materials never darken, and darkening is strictly monotonic in
/// open porosity.
#[test]
fn wet_surface_darkens_by_porosity() {
    let porous = ["sandstone", "brick", "lime-plaster", "oak", "walnut"];
    let sealed = ["glass", "granite", "marble", "slate", "gold", "brass"];
    let dry = [0.60, 0.52, 0.44];
    let dry_l = luma(dry);

    let mut violations = 0usize;

    for id in sealed {
        let p = catalog_porosity(id);
        if p != 0.0 {
            violations += 1;
        }
        let wet = wet_albedo(dry, 1.0, p, 0.0);
        if (luma(wet) - dry_l).abs() > 1e-12 {
            violations += 1;
        }
    }

    for p_id in porous {
        let p_por = catalog_porosity(p_id);
        if p_por <= 0.0 {
            violations += 1;
            continue;
        }
        let p_wet = wet_albedo(dry, 0.9, p_por, 0.0);
        let p_drop = dry_l - luma(p_wet);
        if p_drop <= 0.05 {
            violations += 1;
        }
        for s_id in sealed {
            let s_por = catalog_porosity(s_id);
            let s_wet = wet_albedo(dry, 0.9, s_por, 0.0);
            let s_drop = dry_l - luma(s_wet);
            if p_drop <= s_drop {
                violations += 1;
            }
        }
    }

    // Monotonicity across increasing porosity levels and metal invariance.
    let mut prev = luma(wet_albedo(dry, 0.85, 0.0, 0.0));
    for step in 1..=10 {
        let cur = luma(wet_albedo(dry, 0.85, f64::from(step) / 10.0, 0.0));
        if cur >= prev {
            violations += 1;
        }
        prev = cur;
    }
    let wet_metal = wet_albedo(dry, 1.0, 1.0, 1.0);
    if (luma(wet_metal) - dry_l).abs() > 1e-12 {
        violations += 1;
    }

    // Unknown catalog ids default safely to zero porosity.
    assert_eq!(catalog_porosity("nonexistent-material-xyz"), 0.0);
    assert_eq!(
        violations, 0,
        "porosity darkening ordering had {violations} violation(s)"
    );
}

/// Plan acceptance test (`snow_settles_on_up_facing_only`, required `0` snow
/// on surfaces facing away from the sky): vertical walls, undersides/eaves,
/// overhangs, and steep roofs (> 50°) accumulate strictly `0.0` snow while
/// horizontal roofs and gentle slopes accumulate full snow.
#[test]
fn snow_settles_on_up_facing_only() {
    let weather = SurfaceWeather::from_simulations(0.0, 0.0, 0.0, 0.12, 0.88, 0.0, [0.0, 0.0], 0.0);
    let mat = MaterialWeather::for_catalog("brick", 1.0);

    let non_up_normals = [
        Vec3::X,
        -Vec3::X,
        Vec3::Z,
        -Vec3::Z,
        -Vec3::Y,
        Vec3::new(0.7, -0.7, 0.0),
        Vec3::new(0.0, SNOW_CRITICAL_SLOPE_COS - 0.01, 0.8),
        Vec3::new(0.0, SNOW_CRITICAL_SLOPE_COS, 0.766044443118978),
        Vec3::ZERO,
    ];

    let mut violations = 0usize;
    for n in non_up_normals {
        if snow_slope_retention(n) != 0.0 {
            violations += 1;
        }
        let res = evaluate_surface_weather(
            [0.45, 0.22, 0.16],
            0.85,
            0.0,
            1.5,
            0.0,
            0.08,
            n,
            n,
            Vec3::new(1.0, 2.0, -1.0),
            0.5,
            1.0,
            &weather,
            &mat,
        );
        if res.snow_coverage != 0.0 {
            violations += 1;
        }
    }
    assert_eq!(
        violations, 0,
        "snow settled on {violations} wall/overhang/steep-slope sample(s)"
    );

    // Gentle 28° roof and flat ground retain full snow.
    let roof_28 = Vec3::new(
        0.0,
        28.0_f64.to_radians().cos(),
        28.0_f64.to_radians().sin(),
    );
    assert_eq!(snow_slope_retention(Vec3::Y), 1.0);
    assert_eq!(snow_slope_retention(roof_28), 1.0);
    let mid_42 = Vec3::new(
        0.0,
        42.0_f64.to_radians().cos(),
        42.0_f64.to_radians().sin(),
    );
    let mid_ret = snow_slope_retention(mid_42);
    assert!(mid_ret > 0.0 && mid_ret < 1.0);

    let flat_eval = evaluate_surface_weather(
        [0.45, 0.22, 0.16],
        0.85,
        0.0,
        1.5,
        0.0,
        0.08,
        Vec3::Y,
        Vec3::Y,
        Vec3::ZERO,
        0.5,
        1.0,
        &weather,
        &mat,
    );
    assert!(flat_eval.snow_coverage > 0.9);
    assert!(luma(flat_eval.albedo) > 0.75);
}

/// Verifies `SurfaceWeather::from_simulations`, builders, NaN sanitization,
/// and faster post-rain surface drying on sealed vs porous materials.
#[test]
fn surface_weather_state_from_simulations_and_builders() {
    assert_eq!(SurfaceWeather::default(), SurfaceWeather::NONE);
    assert!(!SurfaceWeather::NONE.is_active());
    assert!(!SurfaceWeather::NONE.has_lens_rain());
    assert_eq!(SurfaceWeather::NONE.active_rain_strength(), 0.0);
    assert_eq!(SurfaceWeather::NONE.lens_rain_uniform(), [0.0; 4]);

    // Active rain suppresses post-rain drying clock and yields live ripples.
    let storm =
        SurfaceWeather::from_simulations(12.0, 600.0, 0.8, 0.0, 0.86, 0.2, [4.0, -2.0], 2.5)
            .with_lens_rain(0.45)
            .with_puddle_level(0.75)
            .with_dust(0.15);
    assert!(storm.is_active());
    assert!(storm.has_lens_rain());
    assert_eq!(storm.time_since_rain_s, 0.0);
    assert!(storm.active_rain_strength() > 0.8);
    assert_eq!(storm.puddle_level, 0.75);
    assert_eq!(storm.dust, 0.15);
    let lens_u = storm.lens_rain_uniform();
    assert!((lens_u[0] - 0.45).abs() < 1e-6);
    assert!((lens_u[1] - 2.5).abs() < 1e-6);

    // Non-finite inputs sanitize cleanly without NaN propagation.
    let bad = SurfaceWeather::from_simulations(
        f64::NAN,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NAN,
        f64::NAN,
        f64::NAN,
        [f64::NAN, f64::INFINITY],
        f64::NAN,
    )
    .with_lens_rain(f64::NAN)
    .with_puddle_level(f64::INFINITY)
    .with_dust(-1.0);
    assert!(!bad.is_active());
    assert_eq!(bad.snow_albedo, 0.86);

    // Sealed surfaces dry significantly faster than porous ones one hour after rain.
    let after =
        SurfaceWeather::from_simulations(0.0, 3_600.0, 0.95, 0.0, 0.86, 0.0, [0.0, 0.0], 0.0);
    assert_eq!(after.active_rain_strength(), 0.0);
    let sealed = MaterialWeather::outdoor(0.0);
    let porous = MaterialWeather::outdoor(0.85);
    let indoor = MaterialWeather::NONE;
    assert_eq!(after.effective_wetness(&indoor), 0.0);
    assert!(after.effective_wetness(&porous) > after.effective_wetness(&sealed) * 2.5);
}

/// Verifies `MaterialWeather` builders, uniform packing flags, and
/// `glass_rain_uniform` activation for transmissive vs opaque materials.
#[test]
fn material_weather_builders_and_uniform_packing() {
    assert_eq!(MaterialWeather::default(), MaterialWeather::NONE);
    assert!(!MaterialWeather::NONE.is_active());

    let road = MaterialWeather::outdoor(0.6)
        .with_puddle_capacity(0.9)
        .with_dust_retention(0.5)
        .with_full_puddle_sheet(true);
    assert!(road.is_active());

    let storm = SurfaceWeather::from_simulations(10.0, 0.0, 0.9, 0.05, 0.88, 0.4, [6.0, 0.0], 1.2);
    assert_eq!(
        storm.material_uniforms(&MaterialWeather::NONE, true, false),
        ([0.0; 4], [0.0; 4], [0.0; 4])
    );

    let (ws, wsn, wa) = storm.material_uniforms(&road, true, true);
    assert!(ws[0] > 0.9 && (ws[1] - 0.6).abs() < 1e-6 && ws[2] > 0.0 && ws[3] > 0.0);
    assert!(wsn[0] > 0.8 && (wsn[1] - 0.88).abs() < 1e-6 && wsn[3] == 1.0);
    assert!(wa[0] > 0.7 && (wa[1] - 1.2).abs() < 1e-6);
    assert_eq!(wa[3] as u32, 0b111);

    let glass = MaterialWeather::wet_glass(1.0).with_glass_rain(0.8);
    assert_eq!(SurfaceWeather::NONE.glass_rain_uniform(&glass), [0.0; 4]);
    assert_eq!(storm.glass_rain_uniform(&road), [0.0; 4]);
    let gru = storm.glass_rain_uniform(&glass);
    assert!(gru[0] > 0.5 && (gru[1] - 1.2).abs() < 1e-6 && gru[3] == 1.0);
}

/// Verifies `smoothstep`, `puddle_hollow_height`, `puddle_coverage` slope
/// gating, and calm vs active-rain `puddle_ripple_normal` perturbations.
#[test]
fn puddle_helpers_and_ripple_normals() {
    assert_eq!(smoothstep(0.5, 0.5, 0.2), 0.0);
    assert_eq!(smoothstep(0.5, 0.5, 0.5), 1.0);
    assert!((smoothstep(0.0, 1.0, 0.5) - 0.5).abs() < 1e-12);

    let h = puddle_hollow_height([1.25, -3.4]);
    assert!((0.0..=1.0).contains(&h));
    assert_eq!(h, puddle_hollow_height([1.25, -3.4]));

    // Puddles never form on walls, dry surfaces, or degenerate normals.
    assert_eq!(puddle_coverage(Vec3::X, 1.0, 0.0, true), 0.0);
    assert_eq!(puddle_coverage(Vec3::Y, 0.0, 0.0, true), 0.0);
    assert_eq!(puddle_coverage(Vec3::ZERO, 1.0, 0.0, true), 0.0);
    assert_eq!(puddle_coverage(Vec3::Y, 0.8, 0.9, true), 0.8);
    assert!(puddle_coverage(Vec3::Y, 0.7, 0.2, false) > 0.95);
    assert_eq!(puddle_coverage(Vec3::Y, 0.2, 0.9, false), 0.0);

    // Calm water after rain has exact vertical normal; active rain tilts it.
    assert_eq!(puddle_ripple_normal([0.4, 0.7], 1.5, 0.0), Vec3::Y);
    let mut saw_tilt = false;
    for ix in 0..8 {
        let n = puddle_ripple_normal([f64::from(ix) * 0.13, 0.27], 1.45, 0.9);
        assert!((n.length() - 1.0).abs() < 1e-6);
        assert!(n.y > 0.9);
        if n.x.abs() > 1e-4 || n.z.abs() > 1e-4 {
            saw_tilt = true;
        }
    }
    assert!(saw_tilt, "active rain must perturb puddle ripple normals");
}

/// Verifies `evaluate_surface_weather`, `apply_surface_weather_to_material`,
/// dust/crevice roughening, and `apply_node_surface_weather` slab vs wall checks.
#[test]
fn evaluate_apply_material_and_node_weather() {
    // Inactive weather leaves material completely untouched.
    let base = Material::pbr([0.5, 0.4, 0.3], 0.8, 0.0)
        .with_weather(MaterialWeather::outdoor(0.7).with_puddle_capacity(1.0));
    assert_eq!(
        apply_surface_weather_to_material(
            base,
            &SurfaceWeather::NONE,
            Vec3::Y,
            Vec3::ZERO,
            0.2,
            1.0
        ),
        base
    );

    // Full puddle sheet on horizontal ground adopts water IOR and mirror roughness.
    let night_puddle = SurfaceWeather {
        soak: 0.96,
        puddle_level: 1.0,
        dust: 0.3,
        ..SurfaceWeather::NONE
    };
    let puddle_mat = Material::pbr([0.3, 0.3, 0.3], 0.7, 0.0).with_weather(
        MaterialWeather::outdoor(0.6)
            .with_puddle_capacity(1.0)
            .with_full_puddle_sheet(true),
    );
    let weathered = apply_surface_weather_to_material(
        puddle_mat,
        &night_puddle,
        Vec3::Y,
        Vec3::new(0.0, 0.0, -1.0),
        0.8,
        0.4,
    );
    assert!((f64::from(weathered.ior) - WATER_IOR).abs() < 1e-3);
    assert!((f64::from(weathered.roughness) - PUDDLE_ROUGHNESS).abs() < 1e-3);

    // Dust in crevices roughens glossy surfaces and lowers metallic.
    let dusty = SurfaceWeather::NONE.with_dust(0.9);
    let metal_eval = evaluate_surface_weather(
        [0.8, 0.7, 0.5],
        0.15,
        1.0,
        1.5,
        0.0,
        0.08,
        Vec3::Y,
        Vec3::Y,
        Vec3::ZERO,
        0.5,
        0.1,
        &dusty,
        &MaterialWeather::outdoor(0.0).with_dust_retention(1.0),
    );
    assert!(metal_eval.roughness > 0.5);
    assert!(metal_eval.metallic < 0.6);

    // apply_node_surface_weather differentiates flat ground slabs from tall walls.
    let snow_weather =
        SurfaceWeather::from_simulations(0.0, 0.0, 0.0, 0.15, 0.88, 0.0, [0.0, 0.0], 0.0);
    let slab = Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0));
    let brick = Material::pbr([0.5, 0.25, 0.18], 0.85, 0.0)
        .with_weather(MaterialWeather::for_catalog("brick", 1.0));
    let floor_mat = apply_node_surface_weather(
        brick,
        &slab,
        &Mat4::scale(Vec3::new(6.0, 0.1, 6.0)),
        &snow_weather,
    );
    let wall_mat = apply_node_surface_weather(
        brick,
        &slab,
        &Mat4::scale(Vec3::new(0.3, 3.0, 6.0)),
        &snow_weather,
    );
    assert!(floor_mat.snow[0] > 0.8);
    assert_eq!(wall_mat.snow[0], 0.0);
}

/// Verifies `glass_rain_normal` stays flat at zero intensity and produces
/// refracting droplets and cleared vertical trails when active.
#[test]
fn glass_rain_normal_produces_drops_and_trails_only_when_active() {
    assert_eq!(
        glass_rain_normal([0.2, 0.3], 1.5, 0.0, 0.0),
        (Vec3::Z, 0.0, 0.0)
    );

    let mut max_drop = 0.0_f64;
    let mut max_trail = 0.0_f64;
    let mut saw_tilted = false;
    for iy in 0..24 {
        for ix in 0..24 {
            let x = f64::from(ix) * 0.04;
            let y = f64::from(iy) * 0.04;
            let (n, drop_m, trail_m) = glass_rain_normal([x, y], 2.65, 0.92, 0.18);
            assert!((n.length() - 1.0).abs() < 1e-6);
            assert!((0.0..=1.0).contains(&drop_m));
            assert!((0.0..=1.0).contains(&trail_m));
            max_drop = max_drop.max(drop_m);
            max_trail = max_trail.max(trail_m);
            if n.x.abs() > 0.05 || n.y.abs() > 0.05 {
                saw_tilted = true;
            }
        }
    }
    assert!(
        max_drop > 0.5,
        "expected refracting rain beads on active glass"
    );
    assert!(
        max_trail > 0.3,
        "expected cleared vertical rain trails on active glass"
    );
    assert!(saw_tilted, "expected perturbed normals on beads/trails");
}

/// Verifies `encode_frame` emits zero weather uniforms on dry scenes and
/// emits PBR, glass, SSR, and lens-rain uniforms when weather is active.
#[test]
fn encoder_emits_zero_weather_commands_when_dry_and_emits_when_active() {
    let mut scene = Scene::new();
    let slab = scene.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0)));
    scene.add_node(
        slab,
        Mat4::IDENTITY,
        Material::pbr([0.5, 0.5, 0.5], 0.8, 0.0)
            .with_weather(MaterialWeather::outdoor(0.6).with_puddle_capacity(1.0)),
    );
    scene.add_node(
        slab,
        Mat4::translation(Vec3::new(0.0, 0.5, 1.0)),
        Material::pbr([0.95, 0.98, 0.97], 0.02, 0.0)
            .with_transmission(1.0)
            .with_weather(MaterialWeather::wet_glass(1.0)),
    );
    let cam = OrbitCamera::default();
    let mut fbuf = FrameBuf::new();

    // Dry scene: zero weather uniforms emitted.
    let mut dry_buf = CommandBuffer::new();
    encode_frame(&scene, &cam, 320, 200, &mut fbuf, &mut dry_buf);
    let dry_cmds = CommandBuffer::decode(dry_buf.words()).expect("dry frame decodes");
    let has_weather_cmd = |cmds: &[Command], target: Uniform| {
        cmds.iter()
            .any(|c| matches!(c, Command::SetUniformVec4(u, _) if *u == target))
    };
    assert!(!has_weather_cmd(&dry_cmds, Uniform::WeatherSurface));
    assert!(!has_weather_cmd(&dry_cmds, Uniform::WeatherSnow));
    assert!(!has_weather_cmd(&dry_cmds, Uniform::WeatherAnim));
    assert!(!has_weather_cmd(&dry_cmds, Uniform::GlassRain));

    // Active rain + lens drops: PBR, glass, SSR, and lens uniforms all emit.
    scene.surface_weather =
        SurfaceWeather::from_simulations(12.0, 0.0, 0.9, 0.0, 0.86, 0.2, [3.0, 0.0], 1.5)
            .with_lens_rain(0.4);
    scene.screen_gi.reflections = true;
    let mut wet_buf = CommandBuffer::new();
    encode_frame(&scene, &cam, 320, 200, &mut fbuf, &mut wet_buf);
    let wet_cmds = CommandBuffer::decode(wet_buf.words()).expect("wet frame decodes");
    assert!(has_weather_cmd(&wet_cmds, Uniform::WeatherSurface));
    assert!(has_weather_cmd(&wet_cmds, Uniform::WeatherSnow));
    assert!(has_weather_cmd(&wet_cmds, Uniform::WeatherAnim));
    assert!(has_weather_cmd(&wet_cmds, Uniform::GlassRain));
}
