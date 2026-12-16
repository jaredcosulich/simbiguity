use simbiguity_core::{Seconds, Simulation};
use simbiguity_math::float::{abs, atan2};
use simbiguity_orbits::{System, DAY, J2000_JD};
use simbiguity_sky::moon::sun_ecliptic;

use super::*;

/// Calling bridge exports on a null (`0`) or previously freed handle never
/// panics and records a non-empty error message.
#[test]
fn exports_never_panic_on_zero_or_freed_handle() {
    assert_eq!(orbits_abi_version(), ABI_VERSION);
    assert_eq!(orbits_step(0, 5.0), -1);
    assert!(orbits_last_error_len() > 0);
    assert!(!orbits_last_error_ptr().is_null());
    assert_eq!(orbits_fingerprint(0), 0);
    assert_eq!(orbits_readouts(0), -1);
    assert!(orbits_readouts_ptr(0).is_null());
    assert_eq!(orbits_frame(0, 64, 64), -1);
    orbits_free(0);

    let h = orbits_new(0, 11);
    assert!(h > 0);
    orbits_free(h);
    orbits_free(h);
    assert_eq!(orbits_step(h, 1.0), -1);
    assert_eq!(orbits_fingerprint(h), 0);
    assert_eq!(orbits_readouts(h), -1);
    assert!(orbits_readouts_ptr(h).is_null());
}

/// Two handles created with the same preset and seed and stepped identically
/// produce the exact same non-zero 64-bit fingerprint and valid JSON readouts.
#[test]
fn same_seed_gives_same_fingerprint_and_frame() {
    let a = orbits_new(0, 42);
    let b = orbits_new(0, 42);
    assert_eq!(orbits_step(a, 30.0), 0);
    assert_eq!(orbits_step(b, 30.0), 0);
    let fp_a = orbits_fingerprint(a);
    let fp_b = orbits_fingerprint(b);
    assert_ne!(fp_a, 0);
    assert_eq!(fp_a, fp_b);

    let rlen = orbits_readouts(a);
    assert!(rlen > 0);
    let rptr = orbits_readouts_ptr(a);
    assert!(!rptr.is_null());
    let json = unsafe { std::str::from_utf8(std::slice::from_raw_parts(rptr, rlen as usize)) }
        .expect("utf8 readouts");
    assert!(json.contains("\"preset\":\"inner\""));
    assert!(json.contains("\"equalAreaSpread\""));

    assert!(orbits_texture_count(a) >= 9);
    assert!(orbits_mesh_count(a) >= 4);
    assert!(orbits_mesh_version(a) >= 1);
    let words = orbits_frame(a, 320, 240);
    assert!(words > 0);
    assert!(!orbits_commands_ptr(a).is_null());

    orbits_free(a);
    orbits_free(b);
}

/// All five presets instantiate, accept scale/integrator/camera controls, and
/// encode valid frames without error.
#[test]
fn all_five_presets_build_and_respond_to_controls() {
    for preset in 0u32..5 {
        let h = orbits_new(preset, 42);
        assert!(h > 0, "preset {preset} failed to construct");
        assert_eq!(orbits_set_scale_mode(h, 1), 0);
        assert_eq!(orbits_set_scale_mode(h, 0), 0);
        assert_eq!(orbits_set_time_rate(h, 30.0), 0);
        assert_eq!(orbits_orbit(h, 0.1, 0.05), 0);
        assert_eq!(orbits_zoom(h, 1.1), 0);
        assert_eq!(orbits_set_camera(h, 0.5, 0.4, 18.0), 0);
        assert_eq!(orbits_set_integrator(h, 1), 0);
        assert!(orbits_frame(h, 160, 120) > 0);
        if preset == 1 {
            assert_eq!(orbits_launch_hohmann(h, 1), 0);
        }
        if preset == 2 {
            assert_eq!(orbits_add_trojans(h, 36), 0);
        }
        orbits_free(h);
    }
    // Invalid parameter paths return -1 instead of panicking.
    assert_eq!(orbits_new(99, 1), 0);
    let h = orbits_new(0, 1);
    assert_eq!(orbits_set_time_rate(h, -5.0), -1);
    assert_eq!(orbits_step(h, 0.0), -1);
    assert_eq!(orbits_launch_hohmann(h, 99), -1);
    orbits_free(h);
}

/// Bridge-side cross-check: Earth–Sun ecliptic longitude integrated by
/// `simbiguity-orbits` from JPL J2000 elements agrees with `simbiguity-sky`'s
/// Meeus `sun_ecliptic` ephemeris to within `< 0.5°` over a full year.
#[test]
fn earth_sun_direction_matches_simbiguity_sky_ephemeris() {
    let mut sys = System::solar_system_j2000();
    for day_offset in [0usize, 90, 180, 270, 365] {
        while ((sys.time_s() / DAY).round() as usize) < day_offset {
            sys.step(Seconds(DAY));
        }
        let sun = sys.bodies()[0].pos;
        let earth = sys.bodies()[3].pos;
        // Apparent geocentric Sun direction = Sun - Earth.
        let r_geocentric = sun - earth;
        let lon_orbits = atan2(r_geocentric.y, r_geocentric.x)
            .to_degrees()
            .rem_euclid(360.0);
        let (lon_sky, _dist_km) = sun_ecliptic(J2000_JD + day_offset as f64);
        let mut diff = (lon_orbits - lon_sky).rem_euclid(360.0);
        if diff > 180.0 {
            diff = 360.0 - diff;
        }
        assert!(
            abs(diff) < 0.5,
            "day +{day_offset}: orbits Sun lon {lon_orbits:.3}° vs sky {lon_sky:.3}° (diff {diff:.3}°)"
        );
    }
}

/// Exercises preset rate/mapping helpers and procedural planet texture baking directly.
#[test]
fn preset_helpers_and_procedural_textures() {
    use crate::presets::{body_visual_radius, ecliptic_m_to_scene, PresetKind, ScaleMode};
    use crate::textures::bake_planet_textures;
    use simbiguity_math::Vec3;
    use simbiguity_orbits::AU;
    use simbiguity_render::{Look, Scene};

    for preset in [
        PresetKind::Inner,
        PresetKind::Hohmann,
        PresetKind::Trojans,
        PresetKind::Resonance,
        PresetKind::Showdown,
    ] {
        assert!(preset.default_days_per_sec() > 0.0);
    }

    let p_orr = ecliptic_m_to_scene(Vec3::new(AU, 0.0, 0.0), ScaleMode::Orrery);
    let p_true = ecliptic_m_to_scene(Vec3::new(AU, 0.0, 0.0), ScaleMode::TrueScale);
    assert!(p_orr.length() > 0.0 && p_true.length() > 0.0);
    assert!(body_visual_radius(None, ScaleMode::Orrery) > 0.0);
    assert!(body_visual_radius(Some(2), ScaleMode::TrueScale) > 0.0);

    let mut scene = Scene::new();
    Look::realistic().apply_to_scene(&mut scene);
    let tex = bake_planet_textures(&mut scene);
    assert_eq!(tex.planets.len(), 9);
    assert_eq!(scene.textures.len(), 10);
    assert_eq!(tex.saturn_ring.0, 9);
}
