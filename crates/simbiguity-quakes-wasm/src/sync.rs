//! Per-scene buffer synchronisation from [`ActiveScene`] into [`BridgeState`]
//! and [`crate::scene3d::QuakesView3d`].

use simbiguity_core::Simulation;
use simbiguity_math::{Vec2, Vec3};
use simbiguity_quakes::{
    aki_b_value_estimate, arrival_times, epicentre_from_sp, ground_shaking_at, log_linear_fit,
    magnitude_histogram, peak_ground_velocity_with_depth, BurridgeKnopoff, OfcFault, QuakeEvent,
    SingleBlock, StationSpObservation, WaveArrivals, WaveModel,
};

use crate::state::{ActiveScene, BridgeState, GR_BIN_COUNT, READOUTS_LEN, SEISMOGRAM_SAMPLES};
use crate::sync_3d::{pack_buildings, sync_view3d_ofc, sync_view3d_triangulate};

impl BridgeState {
    /// Rebuilds all flat typed output buffers and updates the 3D view if present.
    pub fn sync_buffers(&mut self) {
        self.readouts = [0.0; READOUTS_LEN];
        self.blocks.clear();
        self.history.clear();
        self.gr_hist.clear();
        self.stations_buf.clear();
        self.seismogram_buf.clear();
        self.buildings_buf.clear();
        self.grid_width = 0;
        self.grid_height = 0;
        self.stress_f32.clear();
        self.rupture_f32.clear();

        let Some(scene) = self.scene.as_ref() else {
            return;
        };

        match scene {
            ActiveScene::Block {
                single,
                chain,
                history,
                steps,
            } => {
                self.history.extend_from_slice(history);
                if let Some(sb) = single {
                    sync_single_block(sb, *steps, &mut self.blocks, &mut self.readouts);
                } else if let Some(bk) = chain {
                    sync_chain_blocks(bk, *steps, &mut self.blocks, &mut self.readouts);
                }
                if let Some(v3) = self.view3d.as_mut() {
                    v3.visual_gain = self.visual_gain;
                    v3.sync_blocks(&self.blocks, self.readouts[4]);
                }
            }
            ActiveScene::Ofc {
                fault,
                years_per_unit,
                steps,
                events_per_step,
                flash,
            } => {
                sync_ofc(
                    fault,
                    *years_per_unit,
                    *steps,
                    *events_per_step,
                    flash,
                    &mut self.grid_width,
                    &mut self.grid_height,
                    &mut self.stress_f32,
                    &mut self.rupture_f32,
                    &mut self.gr_hist,
                    &mut self.readouts,
                );
                if let Some(v3) = self.view3d.as_mut() {
                    sync_view3d_ofc(v3, self.visual_gain, fault, *steps, flash);
                }
            }
            ActiveScene::Triangulate {
                wave_model,
                event,
                stations,
                time_s,
                window_s,
                steps,
            } => {
                sync_triangulate(
                    *wave_model,
                    event,
                    stations,
                    *time_s,
                    *window_s,
                    *steps,
                    &mut self.stations_buf,
                    &mut self.seismogram_buf,
                    &mut self.readouts,
                );
                if let Some(v3) = self.view3d.as_mut() {
                    sync_view3d_triangulate(
                        v3,
                        self.visual_gain,
                        wave_model,
                        event,
                        stations,
                        &self.stations_buf,
                        *time_s,
                    );
                }
            }
            ActiveScene::Waves {
                wave_model,
                event,
                stations,
                buildings,
                time_s,
                window_s,
                steps,
            }
            | ActiveScene::Town {
                wave_model,
                event,
                stations,
                buildings,
                time_s,
                window_s,
                steps,
            } => {
                let is_town = matches!(scene, ActiveScene::Town { .. });
                sync_waves(
                    *wave_model,
                    event,
                    stations,
                    *time_s,
                    *window_s,
                    *steps,
                    if is_town { 4.0 } else { 3.0 },
                    &mut self.stations_buf,
                    &mut self.seismogram_buf,
                    &mut self.readouts,
                );
                if is_town {
                    self.readouts[8] = event.epicentre_km.x;
                    self.readouts[9] = event.epicentre_km.y;
                    self.readouts[10] = event.epicentre_km.z.abs();
                    self.readouts[11] = wave_model.s_freq_hz;
                }
                pack_buildings(buildings, &mut self.buildings_buf, &mut self.readouts);
                if let Some(v3) = self.view3d.as_mut() {
                    v3.visual_gain = self.visual_gain;
                    v3.sync_waves(core::slice::from_ref(event), *time_s, wave_model);
                    v3.sync_buildings(buildings);
                }
            }
        }
    }
}

fn sync_single_block(
    sb: &SingleBlock,
    steps: u64,
    blocks: &mut Vec<f64>,
    readouts: &mut [f64; READOUTS_LEN],
) {
    let st = sb.state();
    let cfg = sb.config();
    blocks.extend_from_slice(&[
        st.block_pos,
        st.block_vel,
        st.spring_force,
        cfg.static_friction,
        if st.block_vel > 0.0 { 1.0 } else { 0.0 },
    ]);
    let theory_t = sb.theoretical_stick_period();
    let measured_t = st.last_stick_duration_s.unwrap_or(0.0);
    let ratio = if theory_t.is_finite() && theory_t > 0.0 && measured_t > 0.0 {
        measured_t / theory_t
    } else {
        0.0
    };
    readouts[0] = 0.0;
    readouts[1] = steps as f64;
    readouts[2] = st.time_s;
    readouts[3] = 1.0;
    readouts[4] = st.driver_pos;
    readouts[5] = st.spring_force;
    readouts[6] = cfg.static_friction;
    readouts[7] = cfg.dynamic_friction;
    readouts[8] = cfg.stiffness;
    readouts[9] = cfg.driver_velocity;
    readouts[10] = st.slip_count as f64;
    readouts[11] = if theory_t.is_finite() { theory_t } else { 0.0 };
    readouts[12] = measured_t;
    readouts[13] = ratio;
    readouts[14] = st.last_slip_distance;
    readouts[15] = if st.block_vel > 0.0 { 1.0 } else { 0.0 };
    readouts[16] = st.last_period_s.unwrap_or(0.0);
    readouts[17] = sb.theoretical_slip_duration();
}

fn sync_chain_blocks(
    bk: &BurridgeKnopoff,
    steps: u64,
    blocks: &mut Vec<f64>,
    readouts: &mut [f64; READOUTS_LEN],
) {
    let st = bk.state();
    let cfg = bk.config();
    let mut max_f = 0.0f64;
    let mut slipping_n = 0usize;
    for i in 0..cfg.count {
        let f = st.elastic_forces[i];
        if f > max_f {
            max_f = f;
        }
        if st.slipping[i] {
            slipping_n += 1;
        }
        blocks.extend_from_slice(&[
            st.positions[i],
            st.velocities[i],
            f,
            st.static_thresholds[i],
            if st.slipping[i] { 1.0 } else { 0.0 },
        ]);
    }
    let last_ev = st.events.last();
    readouts[0] = 0.0;
    readouts[1] = steps as f64;
    readouts[2] = st.time_s;
    readouts[3] = cfg.count as f64;
    readouts[4] = st.driver_pos;
    readouts[5] = max_f;
    readouts[6] = cfg.static_friction;
    readouts[7] = cfg.dynamic_friction;
    readouts[8] = cfg.coil_stiffness;
    readouts[9] = cfg.driver_velocity;
    readouts[10] = st.total_events as f64;
    readouts[11] = last_ev.map(|e| e.magnitude).unwrap_or(0.0);
    readouts[12] = last_ev.map(|e| e.rupture_cells as f64).unwrap_or(0.0);
    readouts[13] = slipping_n as f64;
    readouts[14] = last_ev.map(|e| e.total_slip_m).unwrap_or(0.0);
    readouts[15] = if slipping_n > 0 { 1.0 } else { 0.0 };
}

#[allow(clippy::too_many_arguments)]
fn sync_ofc(
    fault: &OfcFault,
    years_per_unit: f64,
    steps: u64,
    events_per_step: u32,
    flash: &[f32],
    grid_width: &mut u32,
    grid_height: &mut u32,
    stress_f32: &mut Vec<f32>,
    rupture_f32: &mut Vec<f32>,
    gr_hist: &mut Vec<f64>,
    readouts: &mut [f64; READOUTS_LEN],
) {
    let st = fault.state();
    let cfg = fault.config();
    *grid_width = st.width as u32;
    *grid_height = st.height as u32;

    stress_f32.clear();
    stress_f32.reserve(st.stress.len());
    let inv_thr = 1.0 / cfg.threshold;
    for &s in &st.stress {
        stress_f32.push((s * inv_thr) as f32);
    }
    rupture_f32.clear();
    rupture_f32.extend_from_slice(flash);

    let mags: Vec<f64> = st.events.iter().map(|e| e.magnitude).collect();
    let min_mw = 3.9;
    let completeness_mw = 4.12;
    let bins = magnitude_histogram(&mags, min_mw, 0.12, GR_BIN_COUNT).unwrap_or_default();
    let mut fit_x = Vec::new();
    let mut fit_y = Vec::new();
    for b in &bins {
        gr_hist.extend_from_slice(&[b.magnitude, b.incremental as f64, b.cumulative as f64]);
        if b.magnitude >= completeness_mw && b.cumulative >= 5 {
            fit_x.push(b.magnitude);
            fit_y.push(b.cumulative as f64);
        }
    }

    let b_est = aki_b_value_estimate(&mags, completeness_mw, 0.0).ok();
    let fit = log_linear_fit(&fit_x, &fit_y).ok();
    let last_ev = st.events.last();
    let max_mag = mags.iter().copied().fold(0.0_f64, f64::max);

    readouts[0] = 1.0;
    readouts[1] = steps as f64;
    readouts[2] = st.time_s * years_per_unit;
    readouts[3] = st.total_events as f64;
    readouts[4] = st.events.len() as f64;
    readouts[5] = cfg.alpha;
    readouts[6] = b_est.map(|e| e.b_value).unwrap_or(0.0);
    readouts[7] = b_est.map(|e| e.std_error).unwrap_or(0.0);
    readouts[8] = fit.map(|f| -f.slope).unwrap_or(0.0);
    readouts[9] = fit.map(|f| f.intercept).unwrap_or(0.0);
    readouts[10] = fit.map(|f| f.r_squared).unwrap_or(0.0);
    readouts[11] = fit.map(|f| f.span).unwrap_or(0.0);
    readouts[12] = max_mag;
    readouts[13] = last_ev.map(|e| e.magnitude).unwrap_or(0.0);
    readouts[14] = last_ev.map(|e| e.rupture_cells as f64).unwrap_or(0.0);
    readouts[15] = last_ev
        .map(|e| e.epicentre_km.x / cfg.cell_size_km)
        .unwrap_or(0.0);
    readouts[16] = last_ev
        .map(|e| e.epicentre_km.y / cfg.cell_size_km)
        .unwrap_or(0.0);
    readouts[17] = events_per_step as f64;
    readouts[18] = fault.total_stress();
}

#[allow(clippy::too_many_arguments)]
fn append_station_and_seismogram(
    event: &QuakeEvent,
    st_pos: Vec2,
    arr: WaveArrivals,
    time_s: f64,
    window_s: f64,
    wave_model: WaveModel,
    stations_buf: &mut Vec<f64>,
    seismogram_buf: &mut Vec<f32>,
) {
    let st3 = Vec3::new(st_pos.x, st_pos.y, 0.0);
    let pgv =
        peak_ground_velocity_with_depth(event.magnitude, arr.distance_km, wave_model.depth_reg_km)
            .unwrap_or(0.0);
    let gm = ground_shaking_at(event, st3, time_s, wave_model);
    stations_buf.extend_from_slice(&[
        st_pos.x,
        st_pos.y,
        arr.distance_km,
        arr.p_arrival_s,
        arr.s_arrival_s,
        arr.s_minus_p_s,
        pgv,
        gm.amplitude_m_s,
        gm.p_envelope_m_s,
        gm.s_envelope_m_s,
    ]);

    let dx = st_pos.x - event.epicentre_km.x;
    let dy = st_pos.y - event.epicentre_km.y;
    let hd = (dx * dx + dy * dy).sqrt().max(1e-9);
    let (rx, ry) = (dx / hd, dy / hd);
    let (tx, ty) = (-ry, rx);
    let dt_s = window_s / (SEISMOGRAM_SAMPLES as f64);
    for k in 0..SEISMOGRAM_SAMPLES {
        let t_sample = (k as f64) * dt_s;
        if t_sample > time_s {
            seismogram_buf.push(0.0);
        } else {
            let m = ground_shaking_at(event, st3, t_sample, wave_model);
            let radial = m.velocity_m_s.x * rx + m.velocity_m_s.y * ry;
            let transverse = m.velocity_m_s.x * tx + m.velocity_m_s.y * ty;
            seismogram_buf.push((radial + transverse) as f32);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn sync_triangulate(
    wave_model: WaveModel,
    event: &QuakeEvent,
    stations: &[Vec2; 3],
    time_s: f64,
    window_s: f64,
    steps: u64,
    stations_buf: &mut Vec<f64>,
    seismogram_buf: &mut Vec<f32>,
    readouts: &mut [f64; READOUTS_LEN],
) {
    let mut obs = Vec::with_capacity(3);
    for &st_pos in stations {
        let st3 = Vec3::new(st_pos.x, st_pos.y, 0.0);
        let arr = arrival_times(event.epicentre_km, st3, wave_model).unwrap_or(WaveArrivals {
            distance_km: 0.0,
            p_arrival_s: 0.0,
            s_arrival_s: 0.0,
            s_minus_p_s: 0.0,
        });
        append_station_and_seismogram(
            event,
            st_pos,
            arr,
            time_s,
            window_s,
            wave_model,
            stations_buf,
            seismogram_buf,
        );
        let arr2d = arrival_times(
            Vec3::new(event.epicentre_km.x, event.epicentre_km.y, 0.0),
            st3,
            wave_model,
        )
        .unwrap_or(arr);
        obs.push(StationSpObservation {
            station_km: st_pos,
            s_minus_p_s: arr2d.s_minus_p_s,
            p_arrival_s: Some(event.time_s + arr2d.p_arrival_s),
        });
    }

    let est = epicentre_from_sp(&obs, wave_model).ok();
    let (est_x, est_y, rms) = match &est {
        Some(e) => (e.epicentre_km.x, e.epicentre_km.y, e.rms_residual_km),
        None => (f64::NAN, f64::NAN, f64::NAN),
    };

    readouts[0] = 2.0;
    readouts[1] = steps as f64;
    readouts[2] = time_s;
    readouts[3] = event.epicentre_km.x;
    readouts[4] = event.epicentre_km.y;
    readouts[5] = event.magnitude;
    readouts[6] = wave_model.vp_km_s;
    readouts[7] = wave_model.vs_km_s;
    readouts[8] = est_x;
    readouts[9] = est_y;
    readouts[10] = rms;
    readouts[11] = window_s;
    readouts[12] = event.seismic_moment_nm;
}

#[allow(clippy::too_many_arguments)]
fn sync_waves(
    wave_model: WaveModel,
    event: &QuakeEvent,
    stations: &[Vec2; 4],
    time_s: f64,
    window_s: f64,
    steps: u64,
    scene_code: f64,
    stations_buf: &mut Vec<f64>,
    seismogram_buf: &mut Vec<f32>,
    readouts: &mut [f64; READOUTS_LEN],
) {
    for &st_pos in stations {
        let st3 = Vec3::new(st_pos.x, st_pos.y, 0.0);
        let arr = arrival_times(event.epicentre_km, st3, wave_model).unwrap_or(WaveArrivals {
            distance_km: st_pos.x,
            p_arrival_s: 0.0,
            s_arrival_s: 0.0,
            s_minus_p_s: 0.0,
        });
        append_station_and_seismogram(
            event,
            st_pos,
            arr,
            time_s,
            window_s,
            wave_model,
            stations_buf,
            seismogram_buf,
        );
    }

    readouts[0] = scene_code;
    readouts[1] = steps as f64;
    readouts[2] = time_s;
    readouts[3] = event.magnitude;
    readouts[4] = wave_model.vp_km_s;
    readouts[5] = wave_model.vs_km_s;
    readouts[6] = window_s;
    readouts[7] = event.seismic_moment_nm;
}
