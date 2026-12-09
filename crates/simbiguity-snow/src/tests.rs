//! Acceptance-value and unit tests for `simbiguity-snow`.

use alloc::string::ToString;
use alloc::vec;
use simbiguity_core::{Seconds, Simulation, Snapshot};
use simbiguity_geometry::TriMesh;
use simbiguity_math::{float, Vec3};

use crate::accumulate::{accumulate_element, redistribute_wind_drift};
use crate::{
    apply_energy_balance, compact_snow, fresh_snow_density, is_snow_temperature,
    melt_energy_joules, slope_retention, snow_albedo, snow_conductivity, stefan_thickness,
    surface_energy_flux, swe_mm, upward_exposure, Ice, SnowCover, SnowElement, SnowError,
    SnowInput, WeatherInputs, DEFAULT_ICE_CONDUCTIVITY, DEFAULT_ICE_DENSITY, FRESH_SNOW_ALBEDO,
    LATENT_HEAT_FUSION_J_PER_KG, OLD_SNOW_ALBEDO,
};

/// One day at −10 °C with standard freshwater lake-ice constants grows 11.1 cm
/// (±1%) of bare ice under Stefan's law, matching the closed-form formula.
#[test]
fn stefan_ice_after_one_day_minus_10c() {
    let day = 86_400.0;
    let exact = stefan_thickness(
        10.0,
        day,
        DEFAULT_ICE_CONDUCTIVITY,
        DEFAULT_ICE_DENSITY,
        LATENT_HEAT_FUSION_J_PER_KG,
    );
    let mut ice = Ice::new();
    // Integrate in 1-hour steps to verify step-size independence.
    for _ in 0..24 {
        ice.step(3600.0, -10.0, 0.0);
    }
    let cm = ice.thickness_cm();
    assert!(
        (cm - 11.1).abs() / 11.1 < 0.01,
        "expected 11.1 cm (+/-1%), got {cm:.4} cm"
    );
    assert!(
        (ice.thickness_m - exact).abs() < 1e-12,
        "stepped thickness {} should match exact Stefan {}",
        ice.thickness_m,
        exact
    );
    assert!((ice.freezing_degree_days - 10.0).abs() < 1e-12);
}

/// Four days of constant freezing grow exactly twice as much ice as one day
/// (`h ∝ √t`, ratio = 2.0 ±1%).
#[test]
fn ice_thickness_grows_as_sqrt_time() {
    let mut one_day = Ice::new();
    one_day.step(86_400.0, -10.0, 0.0);

    let mut four_days = Ice::new();
    for _ in 0..96 {
        four_days.step(3600.0, -10.0, 0.0);
    }
    let ratio = four_days.thickness_m / one_day.thickness_m;
    assert!(
        (ratio - 2.0).abs() < 0.01,
        "expected ratio 2.0, got {ratio}"
    );
}

/// Snow insulation slows Stefan ice growth, and above-zero air thaws ice back
/// down toward open water.
#[test]
fn snow_insulation_slows_freezing_and_warm_air_thaws_ice() {
    let mut bare = Ice::new();
    let mut snowy = Ice::new();
    for _ in 0..48 {
        bare.step(3600.0, -10.0, 0.0);
        snowy.step(3600.0, -10.0, 0.20);
    }
    assert!(snowy.thickness_m > 0.0);
    assert!(
        snowy.thickness_m < bare.thickness_m * 0.7,
        "20 cm snow should strongly insulate ice: snowy={} bare={}",
        snowy.thickness_m,
        bare.thickness_m
    );
    let before_thaw = bare.thickness_m;
    bare.step(24.0 * 3600.0, 8.0, 0.0);
    assert!(bare.thickness_m < before_thaw);

    let mut custom_k = Ice::new();
    custom_k.step_with_snow_k(24.0 * 3600.0, -10.0, 0.10, 0.12, 0.0);
    assert!(custom_k.thickness_m > 0.0 && custom_k.thickness_m < before_thaw);

    // Custom validated parameters reject non-positive inputs.
    assert_eq!(
        Ice::with_params(0.0, 917.0, 334_000.0, 0.2),
        Err(SnowError::InvalidParameter("k_ice"))
    );
    assert!(Ice::with_params(2.2, 917.0, 334_000.0, 0.2).is_ok());
}

/// Anderson compaction reduces depth while increasing density and strictly
/// conserving snow water equivalent (relative SWE change ≤ 1e-9).
#[test]
fn snow_water_equivalent_conserved_by_compaction() {
    let mut depth = 0.25;
    let mut rho = 90.0;
    let initial_swe = swe_mm(depth, rho);
    for _ in 0..120 {
        let (d, r) = compact_snow(depth, rho, -3.0, 0.0, 3600.0);
        depth = d;
        rho = r;
    }
    assert!(depth < 0.25, "depth should settle under compaction");
    assert!(rho > 90.0, "density should rise under compaction");
    let final_swe = swe_mm(depth, rho);
    let rel_err = (final_swe - initial_swe).abs() / initial_swe;
    assert!(rel_err <= 1e-9, "SWE drifted by relative error {rel_err:e}");
}

/// Melting 1 kg of snow at 0 °C takes exactly 334 kJ (±0.1%), both via
/// `melt_energy_joules` and via `apply_energy_balance`.
#[test]
fn melt_energy_per_kilogram() {
    let exact = melt_energy_joules(1.0, 0.0);
    assert!((exact - 334_000.0).abs() / 334_000.0 < 1e-3);

    // Cold snow at -10 °C needs additional sensible warming energy.
    assert!(melt_energy_joules(1.0, -10.0) > exact);

    // Apply exactly 334,000 J/m² over 1000 s to 1 kg/m² of 0 °C snow.
    let mut elem = SnowElement::new(Vec3::Y, 1.0)
        .unwrap()
        .with_snow(0.01, 100.0)
        .unwrap();
    let (melted, runoff) = apply_energy_balance(&mut elem, 334.0, 2.0, 1000.0);
    assert!((melted - 1.0).abs() < 1e-3, "melted={melted}");
    assert!((runoff - 1.0).abs() < 1e-3, "runoff={runoff}");
    assert_eq!(elem.depth_m, 0.0);
}

/// Vertical walls (`n · up = 0`) and overhangs (`n · up < 0`) accumulate
/// strictly zero snow under heavy snowfall.
#[test]
fn no_snow_on_vertical_walls() {
    let wall = SnowElement::new(Vec3::new(1.0, 0.0, 0.0), 1.0).unwrap();
    let overhang = SnowElement::new(Vec3::new(0.0, -1.0, 0.0), 1.0).unwrap();
    let roof = SnowElement::new(Vec3::new(0.0, 1.0, 0.0), 1.0).unwrap();
    assert_eq!(upward_exposure(wall.normal), 0.0);
    assert_eq!(upward_exposure(overhang.normal), 0.0);
    assert_eq!(upward_exposure(roof.normal), 1.0);

    let mut cover = SnowCover::new(vec![wall, overhang, roof]).unwrap();
    let storm = WeatherInputs {
        air_temp_c: -5.0,
        precip_mm_per_h: 6.0,
        cloud_cover: 1.0,
        relative_humidity: 0.9,
        ..WeatherInputs::default()
    };
    for _ in 0..12 {
        cover.step_with_weather(3600.0, storm);
    }
    assert_eq!(cover.elements()[0].depth_m, 0.0);
    assert_eq!(cover.elements()[1].depth_m, 0.0);
    assert!(cover.elements()[2].depth_m > 0.30);
}

/// Ten centimetres (`0.10 m`) of fresh snow at `100 kg/m³` is exactly `10.0 mm`
/// of water equivalent (±1e-6).
#[test]
fn fresh_snow_ten_cm_is_ten_mm_water() {
    let mm = swe_mm(0.10, 100.0);
    assert!((mm - 10.0).abs() <= 1e-6, "got {mm}");
    let elem = SnowElement::new(Vec3::Y, 1.0)
        .unwrap()
        .with_snow(0.10, 100.0)
        .unwrap();
    assert!((elem.swe_kg_m2() - 10.0).abs() <= 1e-6);
}

/// Roofs steeper than 50° shed falling and existing snow, while a 28° roof
/// retains its snowpack.
#[test]
fn steep_roof_sheds_snow() {
    let (sg, cg) = float::sin_cos(28.0_f64.to_radians());
    let (ss, cs) = float::sin_cos(60.0_f64.to_radians());
    let gentle = SnowElement::new(Vec3::new(0.0, cg, sg), 1.0).unwrap();
    let steep = SnowElement::new(Vec3::new(0.0, cs, ss), 1.0)
        .unwrap()
        .with_snow(0.05, 100.0)
        .unwrap();
    assert_eq!(slope_retention(gentle.normal), 1.0);
    assert_eq!(slope_retention(steep.normal), 0.0);

    let mut cover = SnowCover::new(vec![gentle, steep]).unwrap();
    let snow_weather = WeatherInputs {
        air_temp_c: -4.0,
        precip_mm_per_h: 3.0,
        cloud_cover: 0.95,
        ..WeatherInputs::default()
    };
    for _ in 0..10 {
        cover.step_with_weather(3600.0, snow_weather);
    }
    assert!(cover.elements()[0].depth_m > 0.10);
    assert_eq!(cover.elements()[1].depth_m, 0.0);
    assert!(cover.state().cumulative_shed_mm > 5.0);
}

/// Above +1 °C precipitation falls as liquid rain instead of snow: zero snow
/// accumulates and rainfall is recorded.
#[test]
fn warm_day_falls_as_rain_not_snow() {
    assert!(is_snow_temperature(0.5));
    assert!(!is_snow_temperature(1.0));
    assert!(!is_snow_temperature(6.0));

    let ground = SnowElement::new(Vec3::Y, 1.0).unwrap();
    let mut cover = SnowCover::new(vec![ground]).unwrap();
    let rain = WeatherInputs {
        air_temp_c: 5.0,
        precip_mm_per_h: 4.0,
        cloud_cover: 0.95,
        ..WeatherInputs::default()
    };
    for _ in 0..6 {
        cover.step_with_weather(3600.0, rain);
    }
    assert_eq!(cover.elements()[0].depth_m, 0.0);
    assert!((cover.state().cumulative_rain_mm - 24.0).abs() < 1e-6);
}

/// Under midday winter sun from the south (`+Z`), a south-facing roof absorbs
/// more shortwave energy and melts faster than an identical north-facing roof.
#[test]
fn south_facing_slope_melts_faster_than_north() {
    let (s, c) = float::sin_cos(28.0_f64.to_radians());
    let south = SnowElement::new(Vec3::new(0.0, c, s), 1.0)
        .unwrap()
        .with_snow(0.08, 120.0)
        .unwrap();
    let north = SnowElement::new(Vec3::new(0.0, c, -s), 1.0)
        .unwrap()
        .with_snow(0.08, 120.0)
        .unwrap();

    let sunny = WeatherInputs {
        air_temp_c: 2.0,
        precip_mm_per_h: 0.0,
        wind: Vec3::new(1.5, 0.0, 0.0),
        cloud_cover: 0.05,
        relative_humidity: 0.5,
        direct_solar_w_m2: 650.0,
        diffuse_solar_w_m2: 70.0,
        sun_direction: Vec3::new(0.0, 0.42, 0.91),
    };
    let f_south = surface_energy_flux(&south, &sunny);
    let f_north = surface_energy_flux(&north, &sunny);
    assert!(f_south.shortwave_w_m2 > f_north.shortwave_w_m2);

    let mut cover = SnowCover::new(vec![south, north]).unwrap();
    for _ in 0..8 {
        cover.step_with_weather(1800.0, sunny);
    }
    assert!(
        cover.elements()[0].depth_m < cover.elements()[1].depth_m,
        "south ({}) should melt faster than north ({})",
        cover.elements()[0].depth_m,
        cover.elements()[1].depth_m
    );
}

/// Clear humid freezing nights deposit hoarfrost on exposed upward surfaces,
/// and wind above 4 m/s drifts dry snow from windward to leeward slopes while
/// strictly conserving total SWE.
#[test]
fn clear_night_frost_and_wind_drift_conserve_swe() {
    // Hoarfrost on clear humid freezing night
    let mut patch = SnowElement::new(Vec3::Y, 1.0).unwrap();
    let (added, _, _) = accumulate_element(&mut patch, -6.0, 0.0, 0.05, 0.94, 6.0 * 3600.0);
    assert!(added > 0.0 && patch.frost_kg_m2 > 0.0 && patch.depth_m > 0.0);

    // Wind drift from windward (-X normal facing +X wind) to leeward (+X normal)
    let (s, c) = float::sin_cos(25.0_f64.to_radians());
    let windward = SnowElement::new(Vec3::new(-s, c, 0.0), 1.0)
        .unwrap()
        .with_area(10.0)
        .unwrap()
        .with_snow(0.15, 110.0)
        .unwrap();
    let leeward = SnowElement::new(Vec3::new(s, c, 0.0), 1.0)
        .unwrap()
        .with_area(10.0)
        .unwrap()
        .with_snow(0.15, 110.0)
        .unwrap();
    let mut els = vec![windward, leeward];
    let before = els[0].swe_kg_m2() * els[0].area_m2 + els[1].swe_kg_m2() * els[1].area_m2;
    redistribute_wind_drift(&mut els, Vec3::new(10.0, 0.0, 0.0), 3600.0);
    let after = els[0].swe_kg_m2() * els[0].area_m2 + els[1].swe_kg_m2() * els[1].area_m2;
    assert!(els[0].swe_kg_m2() < els[1].swe_kg_m2());
    assert!((after - before).abs() < 1e-9);
}

/// Fresh snow density, albedo decay, conductivity, `from_trimesh`, errors, and
/// `Simulation` / `Snapshot` behave as documented.
#[test]
fn pack_helpers_trimesh_and_simulation_snapshot() {
    assert!(fresh_snow_density(-15.0) < fresh_snow_density(-1.0));
    assert!((snow_albedo(0.0, false) - FRESH_SNOW_ALBEDO).abs() < 1e-12);
    assert!(snow_albedo(40.0 * 86_400.0, true) < OLD_SNOW_ALBEDO + 0.01);
    assert!(snow_conductivity(100.0) < snow_conductivity(350.0));

    // Error paths
    assert_eq!(SnowCover::new(vec![]), Err(SnowError::EmptyElements));
    assert_eq!(
        SnowElement::new(Vec3::ZERO, 1.0),
        Err(SnowError::InvalidParameter("normal"))
    );
    assert_eq!(
        SnowError::EmptyElements.to_string(),
        "snow cover needs at least one surface element"
    );

    // TriMesh construction + builders + mutators + Simulation & Snapshot traits
    let mut custom_elem = SnowElement::new(Vec3::Y, 1.0)
        .unwrap()
        .with_substrate_albedo(0.12)
        .unwrap()
        .with_snow(0.05, 100.0)
        .unwrap();
    assert_eq!(custom_elem.substrate_albedo, 0.12);
    custom_elem.clear_snow();
    assert_eq!(custom_elem.depth_m, 0.0);

    let mesh = TriMesh::cuboid(Vec3::new(2.0, 1.0, 2.0));
    let mut cover = SnowCover::from_trimesh(&mesh, 0.9)
        .unwrap()
        .with_ice(Ice::new());
    cover.elements_mut()[0].substrate_albedo = 0.25;
    cover.ice_mut().step(3600.0, -5.0, 0.0);
    assert!(cover.ice().thickness_m > 0.0);
    cover.apply(SnowInput::Reset);
    assert_eq!(cover.ice().thickness_m, 0.0);
    assert_eq!(cover.elements().len(), mesh.triangle_count());
    assert_eq!(cover.coverage_mask().len(), mesh.triangle_count());

    let snap = cover.snapshot();
    cover.apply(SnowInput::Weather(WeatherInputs {
        air_temp_c: -4.0,
        precip_mm_per_h: 3.0,
        ..WeatherInputs::default()
    }));
    cover.step(Seconds(7200.0));
    assert!(cover.total_swe_kg() > 0.0);

    cover.restore(&snap);
    assert_eq!(cover.total_swe_kg(), 0.0);

    cover.apply(SnowInput::Reset);
    assert_eq!(cover.state().elapsed_s, 0.0);
}

/// Identical inputs run twice produce a bit-identical FNV-1a fingerprint (zero
/// divergence; cross-checked against `simbiguity_snow_wasm.wasm` in Node).
#[test]
fn snow_deterministic() {
    let run = || {
        let (sg, cg) = float::sin_cos(28.0_f64.to_radians());
        let els = vec![
            SnowElement::new(Vec3::Y, 0.95)
                .unwrap()
                .with_area(100.0)
                .unwrap(),
            SnowElement::new(Vec3::new(0.0, cg, sg), 1.0)
                .unwrap()
                .with_area(16.0)
                .unwrap(),
            SnowElement::new(Vec3::new(0.0, cg, -sg), 1.0)
                .unwrap()
                .with_area(16.0)
                .unwrap(),
            SnowElement::new(Vec3::X, 0.6)
                .unwrap()
                .with_area(12.0)
                .unwrap(),
        ];
        let mut cover = SnowCover::new(els).unwrap().with_pond_element(0).unwrap();
        let w1 = WeatherInputs {
            air_temp_c: -5.0,
            precip_mm_per_h: 2.5,
            wind: Vec3::new(5.5, 0.0, 1.2),
            cloud_cover: 0.9,
            relative_humidity: 0.85,
            direct_solar_w_m2: 0.0,
            diffuse_solar_w_m2: 20.0,
            sun_direction: Vec3::new(0.0, 0.1, 0.99),
        };
        let w2 = WeatherInputs {
            air_temp_c: 2.5,
            precip_mm_per_h: 0.0,
            wind: Vec3::new(2.0, 0.0, 0.0),
            cloud_cover: 0.1,
            relative_humidity: 0.55,
            direct_solar_w_m2: 600.0,
            diffuse_solar_w_m2: 80.0,
            sun_direction: Vec3::new(0.1, 0.45, 0.88),
        };
        for _ in 0..8 {
            cover.step_with_weather(1800.0, w1);
        }
        for _ in 0..6 {
            cover.step_with_weather(1800.0, w2);
        }
        cover.fingerprint()
    };

    let fp_a = run();
    let fp_b = run();
    assert_eq!(fp_a, fp_b);
    assert_ne!(fp_a, 0);
}
