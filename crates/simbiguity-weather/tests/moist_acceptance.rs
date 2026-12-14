//! Acceptance, physical-invariant, composition and real-time budget tests for
//! `simbiguity_weather::moist`.

use std::time::Instant;

use simbiguity_core::{FixedClock, Lockstep, Seconds, Simulation, Snapshot};
use simbiguity_math::Vec3;
use simbiguity_weather::{
    dry_lapse_rate, espy_lcl, fog_visibility_m, latent_heat_vapourisation,
    lifting_condensation_level, moist_lapse_rate, saturation_mixing_ratio, virtual_temperature_k,
    Climate, ClosedJar, ClosedJarConfig, ClosedJarInput, NightSurface, NightSurfaceConfig,
    NightSurfaceInput, Parcel, Sounding, SoundingLevel, WeatherError, WeatherSim,
};

/// Dry adiabatic lapse rate g / c_p equals 9.77 K/km ± 0.01 (plan: required).
#[test]
fn dry_adiabatic_lapse_rate() {
    let gamma_d_k_per_km = dry_lapse_rate() * 1000.0;
    assert!(
        (gamma_d_k_per_km - 9.77).abs() <= 0.01,
        "expected dry lapse rate 9.77 ± 0.01 K/km, got {gamma_d_k_per_km:.4}"
    );
}

/// Saturated pseudo-adiabatic lapse rate at 20 °C and 1000 hPa equals 4.3 K/km ± 0.3 (plan: target).
#[test]
fn moist_lapse_rate_at_20c_1000hpa() {
    let gamma_m_k_per_km = moist_lapse_rate(20.0, 1000.0) * 1000.0;
    assert!(
        (gamma_m_k_per_km - 4.3).abs() <= 0.3,
        "expected moist lapse rate 4.3 ± 0.3 K/km at 20 °C / 1000 hPa, got {gamma_m_k_per_km:.4}"
    );
    // In freezing upper air (little vapour), moist lapse approaches dry lapse.
    let cold_gamma_m = moist_lapse_rate(-65.0, 300.0) * 1000.0;
    assert!(
        (cold_gamma_m - dry_lapse_rate() * 1000.0).abs() < 0.25,
        "cold moist lapse should approach dry lapse, got {cold_gamma_m:.3}"
    );
}

/// Espy and exact iterative LCL at T = 25 °C, Td = 15 °C equal 1250 m ± 60 m (plan: target).
#[test]
fn espy_cloud_base() {
    let espy = espy_lcl(25.0, 15.0);
    let exact = lifting_condensation_level(25.0, 15.0);
    assert!(
        (espy - 1250.0).abs() <= 1e-9,
        "expected Espy LCL = 1250 m, got {espy:.3}"
    );
    assert!(
        (exact - 1250.0).abs() <= 60.0,
        "expected exact LCL 1250 ± 60 m at 25 °C / 15 °C, got {exact:.2}"
    );
    // Saturated air condenses at 0 m.
    assert_eq!(espy_lcl(15.0, 15.0), 0.0);
    assert_eq!(lifting_condensation_level(15.0, 15.0), 0.0);
    assert_eq!(lifting_condensation_level(10.0, 15.0), 0.0);
}

/// Isothermal sealed jar evaporates to RH = 1.0 ± 0.01 (plan: required).
#[test]
fn closed_jar_reaches_saturation() {
    let mut jar = ClosedJar::isothermal(7);
    let initial_mass = jar.state().total_water_g();
    for _ in 0..360 {
        jar.step(Seconds(10.0));
    }
    let st = jar.state();
    assert!(
        (st.relative_humidity - 1.0).abs() <= 0.01,
        "expected closed jar equilibrium RH 1.0 ± 0.01, got {:.4}",
        st.relative_humidity
    );
    assert!(
        (st.total_water_g() - initial_mass).abs() < 1e-9,
        "total water mass must be conserved: start={initial_mass}, end={}",
        st.total_water_g()
    );
}

/// Surface kept warmer than the dew point deposits zero dew and zero frost (plan: required).
#[test]
fn no_dew_above_dew_point() {
    // Heavy cloud blanket + mild breeze keeps surface well above Td all night.
    let cfg = NightSurfaceConfig {
        initial_surface_temp_c: 18.0,
        initial_air_temp_c: 18.0,
        initial_dew_point_c: 8.0,
        net_longwave_w_per_m2: 40.0,
        cloud_cover: 1.0,
        wind_speed_m_s: 3.0,
        ..NightSurfaceConfig::CLEAR_CALM_NIGHT
    };
    let mut night = NightSurface::new(cfg, 11).expect("valid night config");
    for _ in 0..60 {
        night.step(Seconds(600.0));
        assert!(
            night.state().surface_temp_c > night.state().dew_point_c,
            "surface unexpectedly dropped below dew point"
        );
    }
    assert_eq!(night.state().dew_mm, 0.0);
    assert_eq!(night.state().frost_mm, 0.0);
}

/// Isothermal sounding is statically stable and has CAPE <= 1e-9 J/kg (plan: required).
#[test]
fn stable_sounding_has_no_cape() {
    let sounding = Sounding::isothermal(20.0, 10.0, 12_000.0).expect("valid isothermal sounding");
    let parcel = Parcel::surface(20.0, 10.0).expect("valid parcel");
    let res = parcel.lift(&sounding);
    assert!(
        res.cape_j_per_kg <= 1e-9,
        "expected zero CAPE in isothermal sounding, got {}",
        res.cape_j_per_kg
    );
    assert!(res.lfc_m.is_none());
    assert!(res.equilibrium_level_m.is_none());
    assert_eq!(res.cloud_depth_m(), 0.0);
}

/// Fair-weather cumulus stays shallow under a subsidence cap; hot humid day builds a thunderhead.
#[test]
fn cumulus_vs_thunderhead_growth() {
    let fair_s = Sounding::fair_weather_cumulus();
    let fair_p = Parcel::surface(25.0, 15.0).expect("valid fair parcel");
    let fair = fair_p.lift(&fair_s);

    let storm_s = Sounding::hot_humid_thunderhead();
    let storm_p = Parcel::surface(32.0, 24.0).expect("valid storm parcel");
    let storm = storm_p.lift(&storm_s);

    assert!(
        (fair.lcl_m - 1250.0).abs() < 80.0,
        "fair LCL should be near 1250 m, got {:.1}",
        fair.lcl_m
    );
    let fair_el = fair.equilibrium_level_m.expect("fair cumulus has a top");
    assert!(
        fair_el > fair.lcl_m && fair_el < 4500.0,
        "fair cumulus should be capped low, got EL={fair_el:.1} m"
    );

    let storm_el = storm.equilibrium_level_m.expect("thunderhead has a top");
    assert!(
        storm_el > 10_000.0,
        "thunderhead should reach >10 km tropopause, got EL={storm_el:.1} m"
    );
    assert!(
        storm.cape_j_per_kg > 1500.0 && storm.cape_j_per_kg > fair.cape_j_per_kg * 10.0,
        "thunderhead CAPE ({:.0}) should dwarf fair-weather cumulus CAPE ({:.0})",
        storm.cape_j_per_kg,
        fair.cape_j_per_kg
    );
    assert!(storm.max_updraft_m_s > 40.0);
}

/// Clear calm night forms dew before midnight (4 h) and radiation fog (<1000 m vis) by dawn (10 h).
#[test]
fn clear_calm_night_dew_by_midnight_fog_by_dawn() {
    let mut night = NightSurface::clear_calm_night(42);
    // 4 hours after 20:00 sunset = midnight.
    for _ in 0..24 {
        night.step(Seconds(600.0));
    }
    let midnight = *night.state();
    assert!(
        midnight.dew_mm > 0.0,
        "expected dew on grass by midnight, got dew_mm={}",
        midnight.dew_mm
    );
    assert_eq!(midnight.frost_mm, 0.0);

    // 6 more hours -> 06:00 dawn.
    for _ in 0..36 {
        night.step(Seconds(600.0));
    }
    let dawn = *night.state();
    assert!(
        dawn.fog_lwc_g_per_m3 > 0.05 && dawn.visibility_m < 1000.0,
        "expected radiation fog by dawn, got lwc={:.3} g/m³, vis={:.0} m",
        dawn.fog_lwc_g_per_m3,
        dawn.visibility_m
    );
}

/// Clear freezing night deposits hoar frost below 0 °C rather than liquid dew.
#[test]
fn freezing_night_deposits_hoar_frost() {
    let mut night = NightSurface::new(NightSurfaceConfig::FROSTY_NIGHT, 99).expect("valid config");
    for _ in 0..60 {
        night.step(Seconds(600.0));
    }
    let st = night.state();
    assert!(st.surface_temp_c < 0.0, "surface should drop below 0 °C");
    assert!(
        st.frost_mm > 0.01,
        "expected measurable hoar frost below 0 °C, got {} mm",
        st.frost_mm
    );
}

/// Warm water under a cold lid mists the lid and conserves total water mass across evaporation/condensation/dripping.
#[test]
fn warm_jar_cold_lid_condenses_and_conserves_mass() {
    let mut jar = ClosedJar::new(ClosedJarConfig::WARM_BASE_COOL_LID, 123).expect("valid jar");
    let start_mass = jar.state().total_water_g();
    for _ in 0..180 {
        jar.step(Seconds(15.0));
    }
    let st = jar.state();
    assert!(st.lid_misting, "cold lid should be misting");
    assert!(
        st.lid_condensate_g > 0.005,
        "expected measurable condensate on cold lid, got {} g",
        st.lid_condensate_g
    );
    assert!(
        (st.total_water_g() - start_mass).abs() < 1e-9,
        "water mass drift detected: start={start_mass}, end={}",
        st.total_water_g()
    );
}

/// Bit-exact determinism and Snapshot save/restore for both NightSurface and ClosedJar.
#[test]
fn determinism_and_snapshot_restore() {
    let mut n1 = NightSurface::clear_calm_night(77);
    let mut n2 = NightSurface::clear_calm_night(77);
    let mut j1 = ClosedJar::new(ClosedJarConfig::WARM_BASE_COOL_LID, 77).expect("jar");
    let mut j2 = ClosedJar::new(ClosedJarConfig::WARM_BASE_COOL_LID, 77).expect("jar");

    for _ in 0..15 {
        n1.step(Seconds(120.0));
        n2.step(Seconds(120.0));
        j1.step(Seconds(10.0));
        j2.step(Seconds(10.0));
    }
    assert_eq!(n1.state(), n2.state());
    assert_eq!(j1.state(), j2.state());

    let n_snap = n1.snapshot();
    let j_snap = j1.snapshot();

    n1.apply(NightSurfaceInput::SetCloudCover(0.8));
    j1.apply(ClosedJarInput::SetLidTemp(35.0));
    n1.step(Seconds(1800.0));
    j1.step(Seconds(300.0));
    assert_ne!(n1.state(), n_snap.state());
    assert_ne!(j1.state(), j_snap.state());

    n1.restore(&n_snap);
    j1.restore(&j_snap);
    n1.step(Seconds(600.0));
    n2.step(Seconds(600.0));
    j1.step(Seconds(60.0));
    j2.step(Seconds(60.0));
    assert_eq!(n1.state(), n2.state());
    assert_eq!(j1.state(), j2.state());
}

/// NightSurface, ClosedJar and WeatherSim step together on one Lockstep clock,
/// and Sounding/ParcelResult answer cheap Vec3 and closure point queries.
#[test]
fn lockstep_composition_and_point_queries() {
    let mut weather = WeatherSim::new(5, Climate::default(), 14.0).expect("weather sim");
    let mut night = NightSurface::clear_calm_night(5);
    let mut jar = ClosedJar::isothermal(5);
    let mut lockstep = Lockstep::new(FixedClock::new(Seconds(10.0)));

    // Two 60 s frames -> 6 + 6 = 12 fixed 10 s steps without hitting the default 8-step frame cap.
    let c1 = lockstep.advance(Seconds(60.0), &mut [&mut weather, &mut night, &mut jar]);
    let c2 = lockstep.advance(Seconds(60.0), &mut [&mut weather, &mut night, &mut jar]);
    assert_eq!(c1.steps + c2.steps, 12);
    assert!((night.state().elapsed_s - 120.0).abs() < 1e-9);
    assert!((jar.state().elapsed_s - 120.0).abs() < 1e-9);

    // Build a Sounding directly from WeatherSim's state and query via Vec3.
    let s = Sounding::from_weather(weather.state(), 0.0068).expect("sounding from weather");
    let parcel = Parcel::from_weather(weather.state()).expect("parcel from weather");
    let res = parcel.lift(&s);

    let mid_lvl = s.sample_at(Vec3::new(120.0, 2500.0, -40.0));
    assert!((mid_lvl.altitude_m - 2500.0).abs() < 1e-9);
    assert!(mid_lvl.pressure_hpa < s.pressure_at(0.0));
    assert!(res
        .buoyancy_at_point(Vec3::new(0.0, 2500.0, 0.0))
        .is_finite());

    // Custom closure sampler works cleanly too.
    let custom =
        Sounding::from_sampler(6000.0, 12, 1000.0, |z| (22.0 - 0.007 * z, 14.0 - 0.004 * z))
            .expect("custom sampler");
    assert!((custom.temperature_at(1000.0) - 15.0).abs() < 1e-6);
    assert!((custom.dew_point_at(1000.0) - 10.0).abs() < 1e-6);
    assert_eq!(custom.base_altitude_m(), 0.0);
    assert_eq!(custom.top_altitude_m(), 6000.0);
}

/// Exercises Sounding::from_lapse, Sounding::from_profile_with_cap, and ParcelResult point-query methods directly.
#[test]
fn sounding_builders_and_parcel_profile_queries() {
    let uncapped = Sounding::from_lapse(28.0, 20.0, 1013.25, 0.0072, 11_000.0)
        .expect("uncapped lapse sounding");
    let capped =
        Sounding::from_profile_with_cap(28.0, 20.0, 1013.25, 0.0072, Some(2_500.0), 5.0, 11_000.0)
            .expect("capped lapse sounding");

    assert_eq!(uncapped.base_altitude_m(), 0.0);
    assert!(uncapped.top_altitude_m() >= 14_000.0);
    assert!(capped.temperature_at(3_000.0) > uncapped.temperature_at(3_000.0) + 2.0);
    assert!(capped.dew_point_at(3_000.0) <= capped.temperature_at(3_000.0));

    let parcel = Parcel::surface(28.0, 20.0).expect("surface parcel");
    let res_open = parcel.lift(&uncapped);
    let res_cap = parcel.lift(&capped);
    assert!(res_open.cape_j_per_kg > res_cap.cape_j_per_kg);

    let pt = res_open.sample_profile(3_000.0);
    assert!((pt.altitude_m - 3_000.0).abs() < 1e-9);
    assert!(pt.saturated);
    assert!((res_open.buoyancy_at(3_000.0) - pt.buoyancy_m_s2).abs() < 1e-12);
    assert!((res_open.parcel_temperature_at(3_000.0) - pt.parcel_temp_c).abs() < 1e-12);
}

/// Validates pure helper invariants and parameter error rejections.
#[test]
fn helper_invariants_and_parameter_validation() {
    assert!((latent_heat_vapourisation(0.0) - 2.501e6).abs() < 1.0);
    assert!(latent_heat_vapourisation(20.0) < latent_heat_vapourisation(0.0));
    let rs = saturation_mixing_ratio(20.0, 1000.0);
    assert!(rs > 0.014 && rs < 0.016, "rs(20 °C, 1000 hPa) = {rs}");
    assert!(virtual_temperature_k(20.0, rs) > virtual_temperature_k(20.0, 0.0));
    assert_eq!(fog_visibility_m(0.0), 20_000.0);
    assert!(fog_visibility_m(0.25) < 200.0);

    // Invalid parameters return WeatherError::InvalidParameter rather than panicking.
    assert!(matches!(
        Sounding::new(vec![SoundingLevel {
            altitude_m: 0.0,
            pressure_hpa: 1013.25,
            temperature_c: 20.0,
            dew_point_c: 10.0,
        }]),
        Err(WeatherError::InvalidParameter(_))
    ));
    assert!(matches!(
        Parcel::surface(20.0, 25.0),
        Err(WeatherError::InvalidParameter("dew_point_c"))
    ));
    assert!(matches!(
        NightSurface::new(
            NightSurfaceConfig {
                cloud_cover: 1.5,
                ..NightSurfaceConfig::CLEAR_CALM_NIGHT
            },
            1
        ),
        Err(WeatherError::InvalidParameter("cloud_cover"))
    ));
    assert!(matches!(
        ClosedJar::new(
            ClosedJarConfig {
                initial_rh: -0.1,
                ..ClosedJarConfig::ISOTHERMAL_JAR
            },
            1
        ),
        Err(WeatherError::InvalidParameter("initial_rh"))
    ));
}

/// Game-scale real-time budget: lifting 8 regional parcels, answering 256
/// 3D point queries, and stepping 64 nocturnal surface tiles + 16 closed jars
/// fits well within a 16.7 ms (60 fps) frame budget on p99 and raw max.
#[test]
#[ignore = "realtime_budget"]
fn moist_air_game_scale_frame_budget() {
    let sounding = Sounding::hot_humid_thunderhead();
    let parcels: Vec<Parcel> = (0..8)
        .map(|i| {
            Parcel::surface(24.0 + i as f64 * 1.1, 14.0 + i as f64 * 1.0)
                .expect("valid benchmark parcel")
        })
        .collect();
    let mut nights: Vec<NightSurface> = (0..64)
        .map(|i| NightSurface::clear_calm_night(100 + i))
        .collect();
    let mut jars: Vec<ClosedJar> = (0..16)
        .map(|i| ClosedJar::new(ClosedJarConfig::WARM_BASE_COOL_LID, 200 + i).expect("jar"))
        .collect();

    const FRAMES: usize = 60;
    const BUDGET_MS: f64 = 16.7;
    let mut samples_ms = Vec::with_capacity(FRAMES);
    let mut sink = 0.0_f64;

    for frame in 0..FRAMES {
        let start = Instant::now();
        for p in &parcels {
            let res = p.lift(&sounding);
            for k in 0..32 {
                let z = (k as f64) * 350.0 + (frame as f64) * 2.0;
                sink += res.buoyancy_at_point(Vec3::new(0.0, z, 0.0));
            }
        }
        for n in &mut nights {
            n.step(Seconds(1.0));
            sink += n.state().visibility_m;
        }
        for j in &mut jars {
            j.step(Seconds(1.0));
            sink += j.state().relative_humidity;
        }
        samples_ms.push(start.elapsed().as_secs_f64() * 1000.0);
    }

    assert!(sink.is_finite());
    samples_ms.sort_by(f64::total_cmp);
    let p99_ms = samples_ms[((samples_ms.len() * 99) / 100).min(samples_ms.len() - 1)];
    let max_ms = *samples_ms.last().expect("non-empty frame samples");
    assert!(
        p99_ms <= BUDGET_MS && max_ms <= BUDGET_MS,
        "moist air game-scale frame exceeded {BUDGET_MS} ms budget: p99={p99_ms:.3} ms, max={max_ms:.3} ms"
    );
}
