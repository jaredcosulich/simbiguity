//! 3D view and building-readout synchronisation helpers for [`crate::state::BridgeState`].

use simbiguity_core::Simulation;
use simbiguity_math::{Vec2, Vec3};
use simbiguity_quakes::{BuildingRow, OfcFault, QuakeEvent, WaveModel};

use crate::scene3d::QuakesView3d;
use crate::state::READOUTS_LEN;

/// Packs building oscillator readouts `[storeys, T_n, roof_drift_m, drift_ratio, peak_drift_ratio]`
/// and writes peak/current drift ratios per height tier (`2`, `6`, `20` storeys) into `readouts[12..18]`.
pub(crate) fn pack_buildings(
    row: &BuildingRow,
    buildings_buf: &mut Vec<f64>,
    readouts: &mut [f64; READOUTS_LEN],
) {
    let mut peak_2 = 0.0_f64;
    let mut peak_6 = 0.0_f64;
    let mut peak_20 = 0.0_f64;
    let mut cur_2 = 0.0_f64;
    let mut cur_6 = 0.0_f64;
    let mut cur_20 = 0.0_f64;
    buildings_buf.reserve(row.buildings().len() * 5);
    for b in row.buildings() {
        let ratio = b.drift_ratio();
        buildings_buf.extend_from_slice(&[
            f64::from(b.storeys),
            b.natural_period_s(),
            b.roof_drift_m(),
            ratio,
            b.peak_drift_ratio,
        ]);
        if b.storeys <= 3 {
            peak_2 = peak_2.max(b.peak_drift_ratio);
            cur_2 = cur_2.max(ratio);
        } else if b.storeys <= 10 {
            peak_6 = peak_6.max(b.peak_drift_ratio);
            cur_6 = cur_6.max(ratio);
        } else {
            peak_20 = peak_20.max(b.peak_drift_ratio);
            cur_20 = cur_20.max(ratio);
        }
    }
    readouts[12] = peak_2;
    readouts[13] = peak_6;
    readouts[14] = peak_20;
    readouts[15] = cur_2;
    readouts[16] = cur_6;
    readouts[17] = cur_20;
}

/// Synchronises the 3D fault cutaway and synthetic wavefronts for the OFC scene.
pub(crate) fn sync_view3d_ofc(
    v3: &mut QuakesView3d,
    visual_gain: f64,
    fault: &OfcFault,
    steps: u64,
    flash: &[f32],
) {
    v3.visual_gain = visual_gain;
    v3.sync_fault(fault.state(), fault.config().threshold, flash);
    if let Some(last_ev) = fault.state().events.last() {
        let synth = QuakeEvent {
            time_s: 0.0,
            epicentre_km: Vec3::new(
                ((last_ev.epicentre_km.x / fault.config().cell_size_km)
                    / fault.config().width as f64
                    - 0.5)
                    * 32.0,
                0.0,
                -8.0,
            ),
            ..*last_ev
        };
        let wave_t = ((steps % 60) as f64) * 0.14;
        v3.sync_waves(
            core::slice::from_ref(&synth),
            wave_t,
            &WaveModel::CRUSTAL_DEFAULT,
        );
    }
}

/// Synchronises the 3D seismograph huts, S−P rings, and scaled wavefronts for Triangulate.
pub(crate) fn sync_view3d_triangulate(
    v3: &mut QuakesView3d,
    visual_gain: f64,
    wave_model: &WaveModel,
    event: &QuakeEvent,
    stations: &[Vec2; 3],
    stations_buf: &[f64],
    time_s: f64,
) {
    v3.visual_gain = visual_gain;
    let mut radii = [0.0; 3];
    let mut arrived = [false; 3];
    for i in 0..3 {
        if stations_buf.len() >= (i + 1) * 10 {
            radii[i] = stations_buf[i * 10 + 2];
            arrived[i] = time_s >= stations_buf[i * 10 + 4];
        }
    }
    v3.sync_triangulate(stations, &radii, &arrived);
    let scaled_ev = QuakeEvent {
        epicentre_km: Vec3::new(
            event.epicentre_km.x * 0.16,
            event.epicentre_km.y * 0.16,
            -3.0,
        ),
        ..*event
    };
    v3.sync_waves(core::slice::from_ref(&scaled_ev), time_s * 0.16, wave_model);
}

#[cfg(test)]
mod tests {
    use super::*;
    use simbiguity_quakes::{seismic_moment_from_magnitude, OfcConfig};

    /// Exercises `sync_view3d_ofc` and `sync_view3d_triangulate` against a 3D view.
    #[test]
    fn sync_view3d_ofc_and_triangulate_update_meshes() {
        let mut v3 = QuakesView3d::with_grid(16);
        let cfg = OfcConfig::default();
        let mut fault = OfcFault::new(cfg, 42).expect("ofc fault");
        for _ in 0..5 {
            fault.step(simbiguity_core::Seconds(0.1));
        }
        let flash = vec![0.0f32; fault.state().stress.len()];
        let v0 = v3.mesh_version;
        sync_view3d_ofc(&mut v3, 1.0, &fault, 10, &flash);
        assert!(v3.texture_version > 0);

        let ev = QuakeEvent {
            id: 1,
            time_s: 0.0,
            epicentre_km: Vec3::new(0.0, 0.0, -5.0),
            seismic_moment_nm: seismic_moment_from_magnitude(5.5).expect("M5.5"),
            magnitude: 5.5,
            rupture_cells: 1,
            total_slip_m: 0.4,
        };
        let stations = [
            Vec2::new(-5.0, 0.0),
            Vec2::new(5.0, 0.0),
            Vec2::new(0.0, 6.0),
        ];
        let stations_buf = vec![1.0; 30];
        sync_view3d_triangulate(
            &mut v3,
            1.0,
            &WaveModel::CRUSTAL_DEFAULT,
            &ev,
            &stations,
            &stations_buf,
            3.0,
        );
        assert!(v3.mesh_version > v0);
    }
}
