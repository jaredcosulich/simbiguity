//! Internal bridge state and flat typed buffers for `simbiguity-quakes-wasm`.

use simbiguity_math::{Vec2, Vec3};
use simbiguity_quakes::{
    seismic_moment_from_magnitude, BuildingRow, BurridgeKnopoff, OfcFault, QuakeEvent, SingleBlock,
    WaveModel,
};

use crate::scene3d::QuakesView3d;

/// Number of rolling waveform samples stored per seismic station.
pub const SEISMOGRAM_SAMPLES: usize = 240;
/// Maximum rolling history samples kept for the spring-block trace.
pub const BLOCK_HISTORY_CAP: usize = 260;
/// Number of Gutenberg–Richter histogram bins exported for the OFC plot.
pub const GR_BIN_COUNT: usize = 24;
/// Number of `f64` values in the readouts buffer.
pub const READOUTS_LEN: usize = 24;

/// Active scene hosted by the WASM bridge.
#[allow(clippy::large_enum_variant)]
pub enum ActiveScene {
    /// Scene 0: single spring-block (`single: Some`) or Burridge–Knopoff chain (`chain: Some`).
    Block {
        /// Single exact stick-slip block (active when `block_count == 1`).
        single: Option<SingleBlock>,
        /// Multi-block Burridge–Knopoff velocity-weakening chain (active when `block_count > 1`).
        chain: Option<BurridgeKnopoff>,
        /// Rolling history `[t, force, peak_vel, driver_pos]` (stride 4).
        history: Vec<f64>,
        /// Total steps elapsed.
        steps: u64,
    },
    /// Scene 1: 2D Olami–Feder–Christensen fault building a Gutenberg–Richter distribution.
    Ofc {
        /// The OFC cellular fault simulator.
        fault: OfcFault,
        /// Simulated years per tectonic unit (for display).
        years_per_unit: f64,
        /// Total step calls elapsed.
        steps: u64,
        /// Number of OFC events generated per step call when auto-stepping.
        events_per_step: u32,
        /// Latest rupture flash intensity per cell (decays smoothly across frames).
        flash: Vec<f32>,
    },
    /// Scene 2: 3 seismic stations triangulating an earthquake epicentre from S−P times.
    Triangulate {
        /// Crustal P/S velocity model.
        wave_model: WaveModel,
        /// Active earthquake event being observed.
        event: QuakeEvent,
        /// Three surface stations `(x_km, y_km)`.
        stations: [Vec2; 3],
        /// Current observation time in seconds since event origin.
        time_s: f64,
        /// Time span of the scrolling seismogram window in seconds.
        window_s: f64,
        /// Total steps elapsed.
        steps: u64,
    },
    /// Scene 3: Ground shaking arriving later and weaker at 4 distances (`10, 40, 100, 200 km`),
    /// paired with the valley building row.
    Waves {
        /// Crustal P/S velocity model.
        wave_model: WaveModel,
        /// Active earthquake event at the origin `(0, 0, 0 km)`.
        event: QuakeEvent,
        /// Four observation stations along the x-axis `(x_km, 0)`.
        stations: [Vec2; 4],
        /// Building oscillators stepped in lockstep with ground shaking.
        buildings: BuildingRow,
        /// Current observation time in seconds since event origin.
        time_s: f64,
        /// Time span of the seismogram window in seconds.
        window_s: f64,
        /// Total steps elapsed.
        steps: u64,
    },
    /// Scene 4: Photorealistic 3D valley town (2-, 6-, and 20-storey building rows at
    /// 8, 15, and 25 km from a 10 km deep M6.0 hypocentre) showing height-dependent resonance.
    Town {
        /// Crustal P/S velocity model.
        wave_model: WaveModel,
        /// Active earthquake event at `(-10, 0, -10 km)` depth.
        event: QuakeEvent,
        /// Four reference stations at 8, 15, 25, and 40 km epicentral distance.
        stations: [Vec2; 4],
        /// 30 buildings across 2-, 6-, and 20-storey rows.
        buildings: BuildingRow,
        /// Current observation time in seconds since event origin.
        time_s: f64,
        /// Time span of the replay window in seconds.
        window_s: f64,
        /// Total steps elapsed.
        steps: u64,
    },
}

/// Complete linear-memory bridge state owned inside `thread_local!`.
pub struct BridgeState {
    /// Currently active scene (`None` before `quakes_new`).
    pub scene: Option<ActiveScene>,
    /// 3D photorealistic view synced with the active scene.
    pub view3d: Option<QuakesView3d>,
    /// Last static UTF-8 error message.
    pub last_error: &'static str,
    /// Fixed 24-element numeric readouts summary.
    pub readouts: [f64; READOUTS_LEN],
    /// Packed block descriptors `[pos, vel, force, threshold, slipping]` (stride 5).
    pub blocks: Vec<f64>,
    /// Packed block history `[t, force, vel, driver_pos]` (stride 4).
    pub history: Vec<f64>,
    /// OFC stress grid (f32 in `[0, 1.2]`).
    pub stress_f32: Vec<f32>,
    /// OFC recent rupture flash overlay (f32 in `[0, 1]`).
    pub rupture_f32: Vec<f32>,
    /// OFC grid width.
    pub grid_width: u32,
    /// OFC grid height.
    pub grid_height: u32,
    /// Gutenberg–Richter histogram `[mw, incremental, cumulative]` (stride 3).
    pub gr_hist: Vec<f64>,
    /// Station descriptors `[x_km, y_km, dist_km, p_arr, s_arr, sp, pgv, vel_amp, p_env, s_env]` (stride 10).
    pub stations_buf: Vec<f64>,
    /// Multi-channel seismogram samples (station-major, `SEISMOGRAM_SAMPLES` per station).
    pub seismogram_buf: Vec<f32>,
    /// Packed building readouts `[storeys, T_n, roof_drift_m, drift_ratio, peak_drift_ratio]` (stride 5).
    pub buildings_buf: Vec<f64>,
    /// Slow-motion time scale multiplier (`0.05..=1.0`, default `1.0`).
    pub time_scale: f64,
    /// Visual exaggeration gain for terrain heave and building sway (default `12.0`).
    pub visual_gain: f64,
    /// Last surface `(x_km, y_km)` hit returned by `quakes_pick`.
    pub pick_result: [f64; 2],
}

impl BridgeState {
    /// Creates an empty uninitialised bridge state.
    pub fn new() -> Self {
        Self {
            scene: None,
            view3d: None,
            last_error: "",
            readouts: [0.0; READOUTS_LEN],
            blocks: Vec::new(),
            history: Vec::new(),
            stress_f32: Vec::new(),
            rupture_f32: Vec::new(),
            grid_width: 0,
            grid_height: 0,
            gr_hist: Vec::new(),
            stations_buf: Vec::new(),
            seismogram_buf: Vec::new(),
            buildings_buf: Vec::new(),
            time_scale: 1.0,
            visual_gain: 12.0,
            pick_result: [0.0, 0.0],
        }
    }

    /// Returns a mutable reference to the lazily-created 3D view.
    pub(crate) fn ensure_view3d(&mut self) -> &mut QuakesView3d {
        let gain = self.visual_gain;
        let view = self.view3d.get_or_insert_with(QuakesView3d::new);
        view.visual_gain = gain;
        view
    }

    /// Computes a deterministic 64-bit FNV-1a fingerprint over the exported buffers.
    pub fn fingerprint(&self) -> u64 {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        let mut mix = |bytes: &[u8]| {
            for &b in bytes {
                h ^= u64::from(b);
                h = h.wrapping_mul(0x0000_0100_0000_01b3);
            }
        };
        for &v in &self.readouts {
            mix(&v.to_bits().to_le_bytes());
        }
        for &v in &self.blocks {
            mix(&v.to_bits().to_le_bytes());
        }
        for &v in &self.stress_f32 {
            mix(&v.to_bits().to_le_bytes());
        }
        for &v in &self.stations_buf {
            mix(&v.to_bits().to_le_bytes());
        }
        for &v in &self.buildings_buf {
            mix(&v.to_bits().to_le_bytes());
        }
        h
    }
}

/// Builds a synthetic [`QuakeEvent`] for the triangulation, waves, and town scenes.
pub(crate) fn make_wave_event(
    id: u64,
    x_km: f64,
    y_km: f64,
    depth_km: f64,
    magnitude: f64,
) -> QuakeEvent {
    let mw = magnitude.clamp(2.0, 9.0);
    let m0 = seismic_moment_from_magnitude(mw).unwrap_or(1.0e18);
    QuakeEvent {
        id,
        time_s: 0.0,
        epicentre_km: Vec3::new(x_km, y_km, -depth_km.abs()),
        seismic_moment_nm: m0,
        magnitude: mw,
        rupture_cells: 1,
        total_slip_m: 1.0,
    }
}
