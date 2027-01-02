//! Live coastal hydrodynamics telemetry JSON formatting and deterministic
//! FNV-1a state fingerprinting for `simbiguity-surf-wasm`.

use std::fmt::Write;
use std::string::String;

use simbiguity_core::Simulation;
use simbiguity_surf::SurfZone;

use crate::presets::PresetKind;

/// Serializes active [`SurfZone`] metrics into `out` as a JSON object.
pub(crate) fn format_readouts(
    kind: PresetKind,
    sim: &SurfZone,
    hour: f64,
    dye_active: bool,
    out: &mut String,
) {
    out.clear();
    let s = sim.state();
    let p = sim.params();
    let ratio = if s.breaking_depth > 1e-6 {
        s.breaking_height / s.breaking_depth
    } else {
        0.0
    };
    let _ = write!(
        out,
        "{{\"preset\":\"{}\",\"time\":{:.2},\"iribarren\":{:.3},\"breakerLabel\":\"{}\",\"breakerCode\":{},\"breakingDepth\":{:.2},\"breakingHeight\":{:.2},\"breakingRatio\":{:.2},\"maxSetup\":{:.3},\"maxRipSpeed\":{:.2},\"maxLongshoreSpeed\":{:.2},\"meanFoam\":{:.3},\"offshoreHeight\":{:.2},\"wavePeriod\":{:.1},\"angleDeg\":{:.1},\"beachSlope\":{:.3},\"hour\":{:.2},\"dyeActive\":{}}}",
        kind.slug(),
        s.time,
        s.iribarren,
        s.breaker_type.label(),
        s.breaker_type.code(),
        s.breaking_depth,
        s.breaking_height,
        ratio,
        s.max_setup,
        s.max_rip_speed,
        s.max_longshore_speed,
        s.mean_foam,
        p.offshore_height,
        p.wave_period,
        p.offshore_angle_rad.to_degrees(),
        p.beach_slope,
        hour,
        if dye_active { "true" } else { "false" }
    );
}

#[inline(never)]
fn hash_f64_slice(mut h: u64, slice: &[f64]) -> u64 {
    for &v in slice {
        let bits = if v == 0.0 { 0u64 } else { v.to_bits() };
        h ^= bits;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

/// Bit-exact FNV-1a 64-bit fingerprint over elevation, currents, foam, dye,
/// and swash wetness fields for native-vs-WASM determinism checks.
#[inline(never)]
pub(crate) fn compute_fingerprint(sim: &SurfZone) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for slice in [
        sim.surface_elevation(),
        sim.vel_x(),
        sim.vel_z(),
        sim.foam(),
        sim.dye(),
        sim.wetness(),
    ] {
        h = hash_f64_slice(h, slice);
    }
    h
}
