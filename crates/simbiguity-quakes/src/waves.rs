//! Analytic seismic wave propagation: P- and S-wave arrival times, epicentre
//! triangulation from S−P lag times, Joyner–Boore (1981) peak ground velocity
//! attenuation, and time-domain ground shaking for seismograms and camera shake.

use alloc::vec::Vec;
use core::f64::consts::TAU;

use simbiguity_math::float::{self, log10, pow10};
use simbiguity_math::{Vec2, Vec3};

use crate::error::{require_non_negative, require_positive, QuakesError};
use crate::magnitude::QuakeEvent;

/// Crustal seismic velocity and attenuation parameters.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WaveModel {
    /// Compressional P-wave speed in km/s (typical upper crust: `6.0 km/s`).
    pub vp_km_s: f64,
    /// Shear S-wave speed in km/s (typical upper crust: `3.5 km/s`).
    pub vs_km_s: f64,
    /// Effective near-source regularising depth `h` in km for Joyner–Boore (1981) PGV (`4.0 km`).
    pub depth_reg_km: f64,
    /// Dominant carrier frequency of the synthetic P-wave packet in Hz.
    pub p_freq_hz: f64,
    /// Dominant carrier frequency of the synthetic S-wave packet in Hz.
    pub s_freq_hz: f64,
    /// Peak P-wave velocity amplitude as a fraction of S-wave PGV.
    pub p_to_s_ratio: f64,
}

impl WaveModel {
    /// Standard continental upper-crust seismic speeds: `Vp = 6.0 km/s`, `Vs = 3.5 km/s`.
    pub const CRUSTAL_DEFAULT: WaveModel = WaveModel {
        vp_km_s: 6.0,
        vs_km_s: 3.5,
        depth_reg_km: 4.0,
        p_freq_hz: 3.6,
        s_freq_hz: 1.6,
        p_to_s_ratio: 0.35,
    };

    /// Constructs a validated wave model with custom P- and S-wave speeds (km/s).
    pub fn new(vp_km_s: f64, vs_km_s: f64) -> Result<WaveModel, QuakesError> {
        let vp = require_positive("vp_km_s", vp_km_s)?;
        let vs = require_positive("vs_km_s", vs_km_s)?;
        if vp <= vs {
            return Err(QuakesError::InvalidWaveSpeeds);
        }
        Ok(WaveModel {
            vp_km_s: vp,
            vs_km_s: vs,
            ..WaveModel::CRUSTAL_DEFAULT
        })
    }

    /// Validates all fields of the wave model.
    pub fn validate(&self) -> Result<(), QuakesError> {
        let vp = require_positive("vp_km_s", self.vp_km_s)?;
        let vs = require_positive("vs_km_s", self.vs_km_s)?;
        if vp <= vs {
            return Err(QuakesError::InvalidWaveSpeeds);
        }
        require_positive("depth_reg_km", self.depth_reg_km)?;
        require_positive("p_freq_hz", self.p_freq_hz)?;
        require_positive("s_freq_hz", self.s_freq_hz)?;
        require_non_negative("p_to_s_ratio", self.p_to_s_ratio)?;
        Ok(())
    }

    /// Distance per second of S−P lag: `(Vp * Vs) / (Vp - Vs)` in km/s.
    #[inline]
    pub fn sp_distance_factor_km_s(&self) -> f64 {
        (self.vp_km_s * self.vs_km_s) / (self.vp_km_s - self.vs_km_s)
    }
}

impl Default for WaveModel {
    fn default() -> Self {
        WaveModel::CRUSTAL_DEFAULT
    }
}

/// P- and S-wave travel times from a source to a receiver.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WaveArrivals {
    /// Source-to-station distance in km.
    pub distance_km: f64,
    /// P-wave travel time `distance_km / Vp` in seconds.
    pub p_arrival_s: f64,
    /// S-wave travel time `distance_km / Vs` in seconds.
    pub s_arrival_s: f64,
    /// S-minus-P interval `s_arrival_s - p_arrival_s` in seconds.
    pub s_minus_p_s: f64,
}

/// An S−P timing observation at a single 2D surface seismic station.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StationSpObservation {
    /// Station surface coordinates `(x, y)` in km.
    pub station_km: Vec2,
    /// Observed S−P arrival interval `t_S - t_P` in seconds.
    pub s_minus_p_s: f64,
    /// Optional absolute P-wave arrival timestamp in seconds (enables origin-time estimate).
    pub p_arrival_s: Option<f64>,
}

/// Triangulated 2D epicentre estimate from three or more S−P station observations.
#[derive(Debug, Clone, PartialEq)]
pub struct EpicentreEstimate {
    /// Estimated surface epicentre `(x, y)` in km.
    pub epicentre_km: Vec2,
    /// Inferred distance circle radius (km) for each input station.
    pub radii_km: Vec<f64>,
    /// Root-mean-square radial misfit `sqrt(mean((dist_i - r_i)^2))` in km.
    pub rms_residual_km: f64,
    /// Mean inferred origin time (s) when all observations carry `p_arrival_s`.
    pub origin_time_s: Option<f64>,
}

/// Instantaneous analytic seismic ground motion at a 3D observation point.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct GroundMotion {
    /// Instantaneous 3D ground velocity vector in m/s (radial P + transverse S).
    pub velocity_m_s: Vec3,
    /// Scalar speed `|velocity_m_s|` in m/s.
    pub amplitude_m_s: f64,
    /// Instantaneous P-wave envelope amplitude in m/s.
    pub p_envelope_m_s: f64,
    /// Instantaneous S-wave envelope amplitude in m/s.
    pub s_envelope_m_s: f64,
    /// Event peak ground velocity (PGV) at this point in m/s.
    pub pgv_m_s: f64,
}

/// Computes P-wave and S-wave arrival times for a scalar hypocentral distance in km.
pub fn arrival_times_for_distance(
    distance_km: f64,
    model: WaveModel,
) -> Result<WaveArrivals, QuakesError> {
    model.validate()?;
    let d = require_non_negative("distance_km", distance_km)?;
    let p = d / model.vp_km_s;
    let s = d / model.vs_km_s;
    Ok(WaveArrivals {
        distance_km: d,
        p_arrival_s: p,
        s_arrival_s: s,
        s_minus_p_s: s - p,
    })
}

/// Computes P-wave and S-wave arrival times between a 3D hypocentre and station (in km).
pub fn arrival_times(
    epicentre_km: Vec3,
    station_km: Vec3,
    model: WaveModel,
) -> Result<WaveArrivals, QuakesError> {
    if !epicentre_km.x.is_finite() || !epicentre_km.y.is_finite() || !epicentre_km.z.is_finite() {
        return Err(QuakesError::NonFiniteParameter {
            name: "epicentre_km",
        });
    }
    if !station_km.x.is_finite() || !station_km.y.is_finite() || !station_km.z.is_finite() {
        return Err(QuakesError::NonFiniteParameter { name: "station_km" });
    }
    let dx = station_km.x - epicentre_km.x;
    let dy = station_km.y - epicentre_km.y;
    let dz = station_km.z - epicentre_km.z;
    let dist = float::sqrt(dx * dx + dy * dy + dz * dz);
    arrival_times_for_distance(dist, model)
}

/// Triangulates a 2D epicentre `(x, y)` in km from at least three seismic stations'
/// observed S−P intervals.
///
/// Uses linearised circle-difference trilateration for an exact closed-form initial
/// estimate followed by damped Gauss–Newton nonlinear least-squares refinement.
pub fn epicentre_from_sp(
    observations: &[StationSpObservation],
    model: WaveModel,
) -> Result<EpicentreEstimate, QuakesError> {
    model.validate()?;
    if observations.len() < 3 {
        return Err(QuakesError::InsufficientData {
            reason: "at least 3 seismic stations are required to triangulate an epicentre",
        });
    }

    let factor = model.sp_distance_factor_km_s();
    let mut radii = Vec::with_capacity(observations.len());
    for obs in observations {
        if !obs.station_km.x.is_finite() || !obs.station_km.y.is_finite() {
            return Err(QuakesError::NonFiniteParameter { name: "station_km" });
        }
        let sp = require_non_negative("s_minus_p_s", obs.s_minus_p_s)?;
        if let Some(tp) = obs.p_arrival_s {
            if !tp.is_finite() {
                return Err(QuakesError::NonFiniteParameter {
                    name: "p_arrival_s",
                });
            }
        }
        radii.push(sp * factor);
    }

    // Linearised circle differences against station 0:
    //   2 (x_i - x_0) x + 2 (y_i - y_0) y = (x_i^2 - x_0^2) + (y_i^2 - y_0^2) - (r_i^2 - r_0^2)
    let x0 = observations[0].station_km.x;
    let y0 = observations[0].station_km.y;
    let r0 = radii[0];
    let c0 = x0 * x0 + y0 * y0 - r0 * r0;

    let mut ata00 = 0.0;
    let mut ata01 = 0.0;
    let mut ata11 = 0.0;
    let mut atb0 = 0.0;
    let mut atb1 = 0.0;

    for i in 1..observations.len() {
        let xi = observations[i].station_km.x;
        let yi = observations[i].station_km.y;
        let ri = radii[i];
        let a0 = 2.0 * (xi - x0);
        let a1 = 2.0 * (yi - y0);
        let b = (xi * xi + yi * yi - ri * ri) - c0;
        ata00 += a0 * a0;
        ata01 += a0 * a1;
        ata11 += a1 * a1;
        atb0 += a0 * b;
        atb1 += a1 * b;
    }

    let det = ata00 * ata11 - ata01 * ata01;
    let scale = ata00 + ata11;
    if scale <= 1e-18 || float::abs(det) <= 1e-12 * scale * scale {
        return Err(QuakesError::DegenerateGeometry);
    }

    let mut ex = (ata11 * atb0 - ata01 * atb1) / det;
    let mut ey = (-ata01 * atb0 + ata00 * atb1) / det;

    // Nonlinear least-squares Gauss–Newton refinement on sum (d_i - r_i)^2.
    for _ in 0..16 {
        let mut h00 = 1e-12;
        let mut h01 = 0.0;
        let mut h11 = 1e-12;
        let mut g0 = 0.0;
        let mut g1 = 0.0;
        for i in 0..observations.len() {
            let dx = ex - observations[i].station_km.x;
            let dy = ey - observations[i].station_km.y;
            let dist = float::sqrt(dx * dx + dy * dy);
            if dist < 1e-12 {
                continue;
            }
            let j0 = dx / dist;
            let j1 = dy / dist;
            let err = dist - radii[i];
            h00 += j0 * j0;
            h01 += j0 * j1;
            h11 += j1 * j1;
            g0 += j0 * err;
            g1 += j1 * err;
        }
        let hdet = h00 * h11 - h01 * h01;
        if float::abs(hdet) <= 1e-20 {
            break;
        }
        let step_x = -(h11 * g0 - h01 * g1) / hdet;
        let step_y = -(-h01 * g0 + h00 * g1) / hdet;
        ex += step_x;
        ey += step_y;
        if step_x * step_x + step_y * step_y < 1e-22 {
            break;
        }
    }

    let mut sum_sq = 0.0;
    let mut origin_sum = 0.0;
    let mut all_have_p = true;
    for i in 0..observations.len() {
        let dx = ex - observations[i].station_km.x;
        let dy = ey - observations[i].station_km.y;
        let dist = float::sqrt(dx * dx + dy * dy);
        let diff = dist - radii[i];
        sum_sq += diff * diff;
        if let Some(tp) = observations[i].p_arrival_s {
            origin_sum += tp - dist / model.vp_km_s;
        } else {
            all_have_p = false;
        }
    }

    let rms_residual_km = float::sqrt(sum_sq / (observations.len() as f64));
    let origin_time_s = if all_have_p {
        Some(origin_sum / (observations.len() as f64))
    } else {
        None
    };

    Ok(EpicentreEstimate {
        epicentre_km: Vec2::new(ex, ey),
        radii_km: radii,
        rms_residual_km,
        origin_time_s,
    })
}

/// Peak horizontal ground velocity (PGV, in **m/s**) from moment magnitude `mw`
/// and epicentral/hypocentral distance `distance_km` (km), using the rock-site
/// ground-motion prediction relation of Joyner & Boore (1981, *BSSA* 71(6), 2011–2038):
///
/// `log10(PGV_cm/s) = -0.67 + 0.489 * M - log10(r) - 0.00256 * r`,
/// with `r = sqrt(d^2 + h^2)` and `h = 4.0 km`, converted to m/s (`× 0.01`).
pub fn peak_ground_velocity(magnitude: f64, distance_km: f64) -> Result<f64, QuakesError> {
    peak_ground_velocity_with_depth(
        magnitude,
        distance_km,
        WaveModel::CRUSTAL_DEFAULT.depth_reg_km,
    )
}

/// Variant of [`peak_ground_velocity`] with an explicit effective near-source depth
/// term `depth_reg_km` (`h`, default `4.0 km`).
pub fn peak_ground_velocity_with_depth(
    magnitude: f64,
    distance_km: f64,
    depth_reg_km: f64,
) -> Result<f64, QuakesError> {
    if !magnitude.is_finite() {
        return Err(QuakesError::NonFiniteParameter { name: "magnitude" });
    }
    let d = require_non_negative("distance_km", distance_km)?;
    let h = require_positive("depth_reg_km", depth_reg_km)?;
    let r = float::sqrt(d * d + h * h);
    let log10_pgv_cm_s = -0.67 + 0.489 * magnitude - log10(r) - 0.00256 * r;
    Ok(0.01 * pow10(log10_pgv_cm_s))
}

/// Smooth causal wave-packet envelope: zero for `tau <= 0`, peaks near `1.0` at
/// `tau = rise_s`, then decays exponentially with time constant `decay_s`.
#[inline]
fn causal_packet_envelope(tau: f64, rise_s: f64, decay_s: f64) -> f64 {
    if tau <= 0.0 {
        return 0.0;
    }
    let u = tau / rise_s;
    let rise = u / (1.0 + u);
    // Normalise peak of (u/(1+u)) * exp(-tau/decay_s) roughly to 1.0 near rise_s.
    let decay = float::exp(-tau / decay_s);
    float::clamp_f64(rise * decay * 1.65, 0.0, 1.0)
}

/// Evaluates analytic P-wave + S-wave ground shaking at 3D point `pos_km` and
/// simulation time `time_s` produced by a single [`QuakeEvent`].
///
/// The signal is strictly zero before the P-wave arrives (`t < t0 + d / Vp`),
/// produces a radial compressional P-wave burst followed by a stronger transverse
/// S-wave burst scaled by [`peak_ground_velocity`], and decays smoothly with coda.
pub fn ground_shaking_at(
    event: &QuakeEvent,
    pos_km: Vec3,
    time_s: f64,
    model: WaveModel,
) -> GroundMotion {
    if !time_s.is_finite() || time_s < event.time_s {
        return GroundMotion::default();
    }
    let elapsed = time_s - event.time_s;
    let dx = pos_km.x - event.epicentre_km.x;
    let dy = pos_km.y - event.epicentre_km.y;
    let dz = pos_km.z - event.epicentre_km.z;
    let dist = float::sqrt(dx * dx + dy * dy + dz * dz);

    let p_arrival = dist / model.vp_km_s;
    if elapsed <= p_arrival {
        return GroundMotion::default();
    }
    let s_arrival = dist / model.vs_km_s;

    let pgv =
        peak_ground_velocity_with_depth(event.magnitude, dist, model.depth_reg_km).unwrap_or(0.0);

    // Duration grows gently with magnitude and dispersion with distance.
    let mag_dur = float::clamp_f64(0.6 + 0.45 * (event.magnitude - 3.0), 0.5, 6.0);
    let p_decay = 1.4 + 0.35 * mag_dur + 0.008 * dist;
    let s_decay = 2.8 + 0.9 * mag_dur + 0.018 * dist;

    let tau_p = elapsed - p_arrival;
    let tau_s = elapsed - s_arrival;

    // Early cutoff once both coda envelopes are negligible.
    if tau_p > 12.0 * p_decay && tau_s > 12.0 * s_decay {
        return GroundMotion {
            pgv_m_s: pgv,
            ..GroundMotion::default()
        };
    }

    let p_env = pgv * model.p_to_s_ratio * causal_packet_envelope(tau_p, 0.35, p_decay);
    let s_env = pgv * causal_packet_envelope(tau_s, 0.55, s_decay);

    let p_osc = if tau_p > 0.0 {
        float::sin(TAU * model.p_freq_hz * tau_p)
            + 0.35 * float::sin(TAU * model.p_freq_hz * 1.47 * tau_p + 0.9)
    } else {
        0.0
    };
    let s_osc = if tau_s > 0.0 {
        float::sin(TAU * model.s_freq_hz * tau_s)
            + 0.45 * float::cos(TAU * model.s_freq_hz * 0.73 * tau_s + 0.4)
    } else {
        0.0
    };
    let s_osc_vert = if tau_s > 0.0 {
        0.55 * float::sin(TAU * model.s_freq_hz * 1.18 * tau_s + 1.1)
    } else {
        0.0
    };

    // Radial unit vector (for P) and horizontal transverse unit vector (for S).
    let (rx, ry, rz) = if dist > 1e-9 {
        (dx / dist, dy / dist, dz / dist)
    } else {
        (1.0, 0.0, 0.0)
    };
    let hdist = float::sqrt(dx * dx + dy * dy);
    let (tx, ty) = if hdist > 1e-9 {
        (-dy / hdist, dx / hdist)
    } else {
        (0.0, 1.0)
    };

    let p_val = (p_env / 1.35) * p_osc;
    let s_val = (s_env / 1.45) * s_osc;
    let s_val_z = (s_env / 1.45) * s_osc_vert;

    let vx = rx * p_val + tx * s_val;
    let vy = ry * p_val + ty * s_val;
    let vz = rz * p_val + s_val_z;
    let amp = float::sqrt(vx * vx + vy * vy + vz * vz);

    GroundMotion {
        velocity_m_s: Vec3::new(vx, vy, vz),
        amplitude_m_s: amp,
        p_envelope_m_s: p_env,
        s_envelope_m_s: s_env,
        pgv_m_s: pgv,
    }
}
