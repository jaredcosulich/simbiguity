//! JSON readout serializer for the interactive Aurora showcase sidebar and
//! altitude-vs-emission spectral profile chart.

use std::fmt::Write as _;
use std::string::String;

use simbiguity_aurora::{AuroraCurtainSim, DipoleField, DEFAULT_ATMOSPHERE_ALT_KM};
use simbiguity_core::Simulation;

use crate::dipole_scene::DipoleBottleState;
use crate::presets::PresetKind;

/// Cached `(kp, e0)`-dependent emission peaks, dipole oval metrics, and
/// pre-formatted 28-sample altitude profile JSON for [`format_readouts`].
#[derive(Default)]
pub(crate) struct ReadoutCache {
    params_key: Option<(u64, u64)>,
    peak_g: f64,
    peak_r: f64,
    peak_v: f64,
    l_shell: f64,
    loss_cone_deg: f64,
    b_eq_nt: f64,
    profile_json: String,
}

impl ReadoutCache {
    /// Recomputes emission peak altitudes, dipole oval metrics, and the 28-point
    /// spectral altitude profile JSON whenever `(kp_index, electron_energy_kev)`
    /// changed. Returns `true` when refreshed.
    #[inline]
    pub(crate) fn refresh(&mut self, sim: &AuroraCurtainSim) -> bool {
        let state = sim.state();
        let params_key = (
            state.kp_index.to_bits(),
            state.electron_energy_kev.to_bits(),
        );
        if self.params_key == Some(params_key) {
            return false;
        }
        let model = state.emission_model();
        let (peak_g, peak_r, peak_v) = model.peak_altitudes_km();
        let l_shell = DipoleField::auroral_oval_l_shell(state.kp_index);
        let dipole = DipoleField::earth();
        let loss_cone_deg = dipole
            .loss_cone_angle_rad(l_shell.max(1.5), DEFAULT_ATMOSPHERE_ALT_KM)
            .unwrap_or(0.0)
            * (180.0 / core::f64::consts::PI);
        let b_eq_nt = dipole.equatorial_field_t(l_shell.max(1.5)) * 1e9;

        self.peak_g = peak_g;
        self.peak_r = peak_r;
        self.peak_v = peak_v;
        self.l_shell = l_shell;
        self.loss_cone_deg = loss_cone_deg;
        self.b_eq_nt = b_eq_nt;
        self.profile_json.clear();
        let n_pts = 28usize;
        for i in 0..n_pts {
            let alt_km = 85.0 + (i as f64) * 10.0;
            let s = model.sample(alt_km, 1.0);
            if i > 0 {
                self.profile_json.push(',');
            }
            let _ = write!(
                self.profile_json,
                "[{:.0},{:.4},{:.4},{:.4}]",
                alt_km, s.green_5577, s.red_6300, s.violet_4278
            );
        }
        self.params_key = Some(params_key);
        true
    }
}

/// Formats live simulation metrics and altitude spectral profile samples as JSON.
pub(crate) fn format_readouts(
    kind: PresetKind,
    sim: &AuroraCurtainSim,
    dipole_state: Option<&DipoleBottleState>,
    cache: &mut ReadoutCache,
    out: &mut String,
) {
    out.clear();
    cache.refresh(sim);

    let state = sim.state();
    let oval_lat = state.oval_latitude_deg();
    let power_gw = state.hemispheric_power_gw();
    let (energy_drift, total_bounces, total_precip) = match dipole_state {
        Some(ds) => (
            ds.relative_energy_drift(),
            ds.particles.iter().map(|p| p.mirror_bounces).sum(),
            ds.particles.iter().map(|p| p.precipitations).sum(),
        ),
        None => (
            DipoleBottleState::INITIAL_ENERGY_DRIFT,
            DipoleBottleState::INITIAL_BOUNCES,
            DipoleBottleState::INITIAL_PRECIP,
        ),
    };

    let _ = write!(
        out,
        concat!(
            "{{\"preset\":\"{}\",",
            "\"timeS\":{:.3},",
            "\"kp\":{:.2},",
            "\"energyKev\":{:.2},",
            "\"ovalLatDeg\":{:.1},",
            "\"lShell\":{:.2},",
            "\"lossConeDeg\":{:.2},",
            "\"bEqNt\":{:.1},",
            "\"powerGw\":{:.1},",
            "\"peakGreenKm\":{:.1},",
            "\"peakRedKm\":{:.1},",
            "\"peakVioletKm\":{:.1},",
            "\"redAboveGreenKm\":{:.1},",
            "\"energyDrift\":{:.3e},",
            "\"mirrorBounces\":{},",
            "\"precipitations\":{},",
            "\"profile\":["
        ),
        kind.slug(),
        state.time_s,
        state.kp_index,
        state.electron_energy_kev,
        oval_lat,
        cache.l_shell,
        cache.loss_cone_deg,
        cache.b_eq_nt,
        power_gw,
        cache.peak_g,
        cache.peak_r,
        cache.peak_v,
        cache.peak_r - cache.peak_g,
        energy_drift,
        total_bounces,
        total_precip,
    );
    out.push_str(&cache.profile_json);
    out.push_str("]}");
}

#[cfg(test)]
mod tests {
    use simbiguity_aurora::{AuroraConfig, AuroraCurtainSim, AuroraInput};
    use simbiguity_core::{Seconds, Simulation};

    use super::*;

    fn test_sim() -> AuroraCurtainSim {
        AuroraCurtainSim::new(AuroraConfig {
            ray_count: 24,
            kp_index: 3.0,
            electron_energy_kev: 2.5,
            shear_rate: 1.2,
            span: 112.0,
            seed: 5,
        })
        .expect("valid aurora config")
    }

    /// `ReadoutCache::refresh` hits across pure time steps and invalidates
    /// immediately when `kp` or `electron_energy_kev` changes.
    #[test]
    fn readout_cache_hits_on_step_and_invalidates_on_param_change() {
        let mut sim = test_sim();
        let mut cache = ReadoutCache::default();

        assert!(cache.refresh(&sim));
        assert!(!cache.refresh(&sim));
        assert!(!cache.profile_json.is_empty());

        sim.step(Seconds(0.16));
        assert!(!cache.refresh(&sim));

        sim.apply(AuroraInput::SetKp(6.5));
        assert!(cache.refresh(&sim));
        assert!(!cache.refresh(&sim));

        sim.apply(AuroraInput::SetElectronEnergyKev(1.0));
        assert!(cache.refresh(&sim));
    }

    /// Warm cached `format_readouts` output matches a fresh uncached
    /// `ReadoutCache` byte-for-byte after stepping and parameter changes.
    #[test]
    fn cached_format_readouts_matches_cold_output_byte_for_byte() {
        let mut sim = test_sim();
        let mut dipole = DipoleBottleState::new();
        let mut warm_cache = ReadoutCache::default();
        let mut warm_out = String::with_capacity(1024);

        format_readouts(
            PresetKind::Quiet,
            &sim,
            Some(&dipole),
            &mut warm_cache,
            &mut warm_out,
        );

        sim.step(Seconds(0.16));
        dipole.advance(0.16);
        format_readouts(
            PresetKind::Quiet,
            &sim,
            Some(&dipole),
            &mut warm_cache,
            &mut warm_out,
        );

        let mut cold_cache = ReadoutCache::default();
        let mut cold_out = String::new();
        format_readouts(
            PresetKind::Quiet,
            &sim,
            Some(&dipole),
            &mut cold_cache,
            &mut cold_out,
        );
        assert_eq!(warm_out, cold_out);

        sim.apply(AuroraInput::SetKp(7.0));
        sim.apply(AuroraInput::SetElectronEnergyKev(9.0));
        format_readouts(
            PresetKind::Substorm,
            &sim,
            Some(&dipole),
            &mut warm_cache,
            &mut warm_out,
        );
        let mut cold_cache2 = ReadoutCache::default();
        let mut cold_out2 = String::new();
        format_readouts(
            PresetKind::Substorm,
            &sim,
            Some(&dipole),
            &mut cold_cache2,
            &mut cold_out2,
        );
        assert_eq!(warm_out, cold_out2);
    }
}
