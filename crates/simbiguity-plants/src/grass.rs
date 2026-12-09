//! Scrolling turbulent wind field and 2D tile-grid grass oscillator field.
//!
//! - [`WindField`] combines a horizontal mean wind vector and gust boost (plain
//!   numbers from e.g. `simbiguity-weather::WeatherSim`) with a seeded spatial
//!   turbulence pattern advected at the mean wind velocity so gusts roll across
//!   a meadow at the wind speed ("waves in the wheat").
//! - [`GrassField`] maintains a 2D tile grid of damped modal oscillators stepped
//!   in Rust and packs the per-tile bend state into RGBA8 texels (`R = bend_x`,
//!   `G = bend_z`, `B = gust_intensity`, `A = 255`) for `site/js/shaders/grass.vert`,
//!   plus deterministic jittered blade placement via [`GrassField::generate_blades`].

use alloc::vec;
use alloc::vec::Vec;
use core::f64::consts::TAU;

use simbiguity_core::Rng;
use simbiguity_math::float::{floor, sin_cos, sqrt, tanh};
use simbiguity_math::{Vec2, Vec3};

use crate::error::PlantError;
use crate::sway::ModalOscillator;

/// Spatially varying horizontal wind with seeded gusts travelling at the mean
/// wind velocity.
#[derive(Debug, Clone, PartialEq)]
pub struct WindField {
    /// Mean horizontal wind velocity `(vx, vz)`, m/s.
    mean_wind: Vec2,
    /// Instantaneous gust boost scalar (`>= 0`, m/s).
    gust_speed: f64,
    /// Spatial turbulence depth as a fraction of wind speed (`0..=1`).
    turbulence: f64,
    /// Primary spatial wavelength of travelling gusts, metres.
    wavelength_m: f64,
    /// Accumulated spatial advection offset `∫ mean_wind dt`, metres.
    advection: Vec2,
    /// Elapsed time, seconds.
    elapsed_s: f64,
    /// Seeded wave harmonics: `(along_scale, cross_scale, phase_rad, weight)`.
    harmonics: [(f64, f64, f64, f64); 4],
}

impl WindField {
    /// Creates a deterministic wind field from `seed` starting in still air.
    pub fn new(seed: u64) -> Self {
        let mut rng = Rng::new(seed ^ 0x9E37_79B9_7F4A_7C15);
        let p0 = rng.next_f64() * TAU;
        let p1 = rng.next_f64() * TAU;
        let p2 = rng.next_f64() * TAU;
        let p3 = rng.next_f64() * TAU;
        Self {
            mean_wind: Vec2::ZERO,
            gust_speed: 0.0,
            turbulence: 0.48,
            wavelength_m: 9.0,
            advection: Vec2::ZERO,
            elapsed_s: 0.0,
            // Primary wave travels strictly along the wind axis; secondary waves
            // add gentle diagonal breadth while sharing the exact advection speed.
            harmonics: [
                (1.00, 0.00, p0, 0.56),
                (1.65, 0.35, p1, 0.22),
                (0.72, -0.45, p2, 0.14),
                (2.40, 0.25, p3, 0.08),
            ],
        }
    }

    /// Sets the horizontal mean wind vector `(vx, vz)` (m/s) and scalar gust boost (m/s).
    pub fn set_wind(&mut self, mean_wind: Vec2, gust_speed: f64) {
        self.mean_wind = if mean_wind.x.is_finite() && mean_wind.y.is_finite() {
            mean_wind
        } else {
            Vec2::ZERO
        };
        self.gust_speed = if gust_speed.is_finite() {
            gust_speed.max(0.0)
        } else {
            0.0
        };
    }

    /// Configures turbulence modulation depth (`0..=1`) and primary gust wavelength (m).
    pub fn set_turbulence(&mut self, turbulence: f64, wavelength_m: f64) {
        if turbulence.is_finite() {
            self.turbulence = turbulence.clamp(0.0, 1.0);
        }
        if wavelength_m.is_finite() && wavelength_m >= 1.0 {
            self.wavelength_m = wavelength_m;
        }
    }

    /// Mean horizontal wind vector `(vx, vz)`, m/s.
    pub fn mean_wind(&self) -> Vec2 {
        self.mean_wind
    }

    /// Scalar gust boost, m/s.
    pub fn gust_speed(&self) -> f64 {
        self.gust_speed
    }

    /// Speed at which gust waves travel across the field, m/s.
    pub fn wave_speed(&self) -> f64 {
        sqrt(self.mean_wind.x * self.mean_wind.x + self.mean_wind.y * self.mean_wind.y)
    }

    /// Advances the travelling gust field by `dt` seconds.
    pub fn step(&mut self, dt: f64) {
        if !(dt.is_finite() && dt > 0.0) {
            return;
        }
        self.elapsed_s += dt;
        self.advection = Vec2::new(
            self.advection.x + self.mean_wind.x * dt,
            self.advection.y + self.mean_wind.y * dt,
        );
    }

    /// Resets advection and elapsed time to zero.
    pub fn reset(&mut self) {
        self.advection = Vec2::ZERO;
        self.elapsed_s = 0.0;
    }

    /// Evaluates the instantaneous 3D wind velocity (m/s) at world position `pos`.
    ///
    /// Strictly returns [`Vec3::ZERO`] in still air (`mean_wind == 0` and
    /// `gust_speed == 0`).
    pub fn wind_at(&self, pos: Vec3) -> Vec3 {
        let base_speed = self.wave_speed();
        if base_speed <= 1e-9 && self.gust_speed <= 1e-9 {
            return Vec3::ZERO;
        }
        let dir = if base_speed > 1e-9 {
            Vec2::new(self.mean_wind.x / base_speed, self.mean_wind.y / base_speed)
        } else {
            Vec2::new(1.0, 0.0)
        };
        let perp = Vec2::new(-dir.y, dir.x);

        // Advected horizontal coordinate q = pos.xz - advection moves rigidly at
        // `mean_wind`, so every crest travels across the meadow at `wave_speed()`.
        let qx = pos.x - self.advection.x;
        let qz = pos.z - self.advection.y;
        let along = qx * dir.x + qz * dir.y;
        let across = qx * perp.x + qz * perp.y;
        let k0 = TAU / self.wavelength_m;

        let mut wave = 0.0;
        let mut cross_wave = 0.0;
        for &(ka, kc, phase, weight) in &self.harmonics {
            let (s, c) = sin_cos(k0 * (ka * along + kc * across) + phase);
            wave += weight * s;
            cross_wave += weight * c * kc;
        }

        // Height boundary-layer factor: wind is slightly stronger higher in the canopy.
        let height_factor = 1.0 + 0.06 * pos.y.clamp(0.0, 15.0) / 10.0;
        // Positive gust modulation (0.5 * (1 + wave) puts crests above mean and
        // troughs near calm) plus subtle cross-wind swirl.
        let gust_amp = base_speed * self.turbulence + self.gust_speed;
        let local_along = (base_speed + gust_amp * wave).max(0.0) * height_factor;
        let local_cross = gust_amp * 0.18 * cross_wave * height_factor;

        Vec3::new(
            dir.x * local_along + perp.x * local_cross,
            0.0,
            dir.y * local_along + perp.y * local_cross,
        )
    }

    /// Evaluates a single travelling pulse gust wave (used for clean wave-speed
    /// measurement and visual gust fronts): `wave_factor ∈ [0, 1]` at `(x, z)`.
    pub fn gust_envelope_at(&self, pos: Vec3) -> f64 {
        let base_speed = self.wave_speed();
        if base_speed <= 1e-9 && self.gust_speed <= 1e-9 {
            return 0.0;
        }
        let w = self.wind_at(pos);
        let speed = sqrt(w.x * w.x + w.z * w.z);
        let ref_speed = (base_speed + self.gust_speed).max(1.0);
        ((speed - base_speed * 0.55) / (ref_speed * 0.95)).clamp(0.0, 1.0)
    }
}

/// Configuration for a 2D [`GrassField`] tile oscillator grid.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GrassConfig {
    /// Number of tiles along X (`>= 2`).
    pub cols: usize,
    /// Number of tiles along Z (`>= 2`).
    pub rows: usize,
    /// World-space minimum `(x, z)` corner of the meadow, metres.
    pub origin_xz: Vec2,
    /// World-space `(span_x, span_z)` size of the meadow, metres.
    pub span_xz: Vec2,
    /// Natural oscillation frequency of grass blades, Hz (typical `2.0..3.0`).
    pub blade_frequency_hz: f64,
    /// Modal damping ratio `ζ` of grass blades (typical `0.25..0.45`).
    pub damping_ratio: f64,
    /// Aerodynamic bend sensitivity (m⁻²·s²), calibrated so 5–8 m/s wind bends
    /// blades ~35–65% and 24 m/s storm flattens them near 95%.
    pub drag_sensitivity: f64,
}

impl Default for GrassConfig {
    fn default() -> Self {
        Self {
            cols: 32,
            rows: 32,
            origin_xz: Vec2::new(-16.0, -16.0),
            span_xz: Vec2::new(32.0, 32.0),
            blade_frequency_hz: 2.3,
            damping_ratio: 0.34,
            drag_sensitivity: 0.014,
        }
    }
}

/// One placed grass blade / tuft instance generated by seeded jitter.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GrassBlade {
    /// World-space root position `(x, 0, z)`, metres.
    pub position: Vec3,
    /// Azimuth yaw around `+Y`, radians.
    pub yaw: f64,
    /// Blade tuft height scale, metres.
    pub height: f64,
    /// Linear sRGB colour tint.
    pub tint: [f32; 3],
}

#[derive(Debug, Clone, Copy)]
struct GrassTile {
    osc_x: ModalOscillator,
    osc_z: ModalOscillator,
    gust: f64,
}

/// 2D tile grid of damped grass oscillators driven by wind.
#[derive(Debug, Clone)]
pub struct GrassField {
    config: GrassConfig,
    tiles: Vec<GrassTile>,
}

impl GrassField {
    /// Allocates a grass tile oscillator grid starting upright at rest.
    pub fn new(config: GrassConfig) -> Result<Self, PlantError> {
        if config.cols < 2 || config.rows < 2 {
            return Err(PlantError::InvalidParameter(
                "grass grid cols and rows must be >= 2",
            ));
        }
        if !(config.span_xz.x.is_finite()
            && config.span_xz.x > 0.0
            && config.span_xz.y.is_finite()
            && config.span_xz.y > 0.0)
        {
            return Err(PlantError::InvalidParameter(
                "grass span_xz must be finite and > 0",
            ));
        }
        if !(config.blade_frequency_hz.is_finite() && config.blade_frequency_hz > 0.0) {
            return Err(PlantError::InvalidParameter(
                "blade_frequency_hz must be finite and > 0",
            ));
        }
        if !(config.damping_ratio.is_finite() && config.damping_ratio >= 0.0) {
            return Err(PlantError::InvalidParameter(
                "damping_ratio must be finite and >= 0",
            ));
        }
        let tile = GrassTile {
            osc_x: ModalOscillator::new(config.blade_frequency_hz, config.damping_ratio),
            osc_z: ModalOscillator::new(config.blade_frequency_hz, config.damping_ratio),
            gust: 0.0,
        };
        Ok(Self {
            tiles: vec![tile; config.cols * config.rows],
            config,
        })
    }

    /// Returns the grid configuration.
    pub fn config(&self) -> GrassConfig {
        self.config
    }

    /// World-space center `(x, 0, z)` of tile `(col, row)`.
    pub fn tile_center(&self, col: usize, row: usize) -> Vec3 {
        let dx = self.config.span_xz.x / self.config.cols as f64;
        let dz = self.config.span_xz.y / self.config.rows as f64;
        Vec3::new(
            self.config.origin_xz.x + (col as f64 + 0.5) * dx,
            0.0,
            self.config.origin_xz.y + (row as f64 + 0.5) * dz,
        )
    }

    /// Resets every tile oscillator to upright rest.
    pub fn reset(&mut self) {
        for t in &mut self.tiles {
            t.osc_x.reset();
            t.osc_z.reset();
            t.gust = 0.0;
        }
    }

    /// Steps every tile oscillator by `dt` seconds using `wind`.
    pub fn step(&mut self, dt: f64, wind: &WindField) {
        self.step_with(dt, |p| wind.wind_at(p));
    }

    /// Steps every tile oscillator by `dt` seconds using an arbitrary `wind_at(pos)` field.
    pub fn step_with(&mut self, dt: f64, wind_at: impl Fn(Vec3) -> Vec3) {
        if !(dt.is_finite() && dt > 0.0) {
            return;
        }
        let cols = self.config.cols;
        let rows = self.config.rows;
        let dx = self.config.span_xz.x / cols as f64;
        let dz = self.config.span_xz.y / rows as f64;
        let sens = self.config.drag_sensitivity;

        for r in 0..rows {
            let z = self.config.origin_xz.y + (r as f64 + 0.5) * dz;
            for c in 0..cols {
                let x = self.config.origin_xz.x + (c as f64 + 0.5) * dx;
                let w = wind_at(Vec3::new(x, 0.25, z));
                let speed = sqrt(w.x * w.x + w.z * w.z);
                let tile = &mut self.tiles[r * cols + c];

                // Aerodynamic drag force ∝ |v| v, softly saturated with tanh so
                // equilibrium bend stays in [-1, 1] even in hurricane gusts.
                let (eq_x, eq_z) = if speed > 1e-9 {
                    let mag = tanh(sens * speed * speed);
                    (mag * (w.x / speed), mag * (w.z / speed))
                } else {
                    (0.0, 0.0)
                };

                let w2 = tile.osc_x.omega * tile.osc_x.omega;
                tile.osc_x.step(dt, eq_x * w2);
                tile.osc_z.step(dt, eq_z * w2);

                let bend_mag = sqrt(tile.osc_x.x * tile.osc_x.x + tile.osc_z.x * tile.osc_z.x);
                tile.gust = bend_mag.clamp(0.0, 1.0);
            }
        }
    }

    /// Dimensionless bend vector `(bx, bz)` in `[-1, 1]²` at tile `(col, row)`.
    pub fn bend_at_tile(&self, col: usize, row: usize) -> Vec2 {
        let c = col.min(self.config.cols - 1);
        let r = row.min(self.config.rows - 1);
        let t = &self.tiles[r * self.config.cols + c];
        Vec2::new(t.osc_x.x, t.osc_z.x)
    }

    /// Bilinearly interpolated bend vector `(bx, bz)` at world coordinate `(x, z)`.
    pub fn sample_bend(&self, x: f64, z: f64) -> Vec2 {
        let u = ((x - self.config.origin_xz.x) / self.config.span_xz.x).clamp(0.0, 1.0)
            * (self.config.cols as f64 - 1.0);
        let v = ((z - self.config.origin_xz.y) / self.config.span_xz.y).clamp(0.0, 1.0)
            * (self.config.rows as f64 - 1.0);
        let c0 = floor(u) as usize;
        let r0 = floor(v) as usize;
        let c1 = (c0 + 1).min(self.config.cols - 1);
        let r1 = (r0 + 1).min(self.config.rows - 1);
        let fx = u - c0 as f64;
        let fz = v - r0 as f64;
        let b00 = self.bend_at_tile(c0, r0);
        let b10 = self.bend_at_tile(c1, r0);
        let b01 = self.bend_at_tile(c0, r1);
        let b11 = self.bend_at_tile(c1, r1);
        let bx0 = b00.x + (b10.x - b00.x) * fx;
        let bz0 = b00.y + (b10.y - b00.y) * fx;
        let bx1 = b01.x + (b11.x - b01.x) * fx;
        let bz1 = b01.y + (b11.y - b01.y) * fx;
        Vec2::new(bx0 + (bx1 - bx0) * fz, bz0 + (bz1 - bz0) * fz)
    }

    /// Mean bend magnitude across all tiles (`0` = completely upright, `1` = flat).
    pub fn mean_bend(&self) -> f64 {
        if self.tiles.is_empty() {
            return 0.0;
        }
        let sum: f64 = self
            .tiles
            .iter()
            .map(|t| sqrt(t.osc_x.x * t.osc_x.x + t.osc_z.x * t.osc_z.x))
            .sum();
        sum / self.tiles.len() as f64
    }

    /// Maximum bend magnitude across all tiles.
    pub fn max_bend(&self) -> f64 {
        self.tiles
            .iter()
            .map(|t| sqrt(t.osc_x.x * t.osc_x.x + t.osc_z.x * t.osc_z.x))
            .fold(0.0_f64, f64::max)
    }

    /// Packs the per-tile bend state into RGBA8 words (`R | (G << 8) | (B << 16) | (A << 24)`)
    /// for GPU upload into `u_grassBendMap` (`site/js/shaders/grass.vert`).
    pub fn pack_bend_rgba8(&self, out: &mut Vec<u32>) {
        out.clear();
        out.reserve(self.tiles.len());
        for t in &self.tiles {
            let r = quantize_signed(t.osc_x.x);
            let g = quantize_signed(t.osc_z.x);
            let b = (t.gust.clamp(0.0, 1.0) * 255.0 + 0.5) as u32;
            let a = 255u32;
            out.push(r | (g << 8) | (b << 16) | (a << 24));
        }
    }

    /// Generates deterministically jittered grass blade/tuft placements across
    /// the field, omitting blades inside `(center_xz, radius)` trunk exclusions.
    pub fn generate_blades(
        &self,
        per_tile: u32,
        seed: u64,
        base_tint: [f32; 3],
        exclusions: &[(Vec2, f64)],
    ) -> Vec<GrassBlade> {
        let mut rng = Rng::new(seed ^ 0xA24B_AED4_963E_E407);
        let cols = self.config.cols;
        let rows = self.config.rows;
        let dx = self.config.span_xz.x / cols as f64;
        let dz = self.config.span_xz.y / rows as f64;
        let mut out = Vec::with_capacity(cols * rows * per_tile as usize);

        for r in 0..rows {
            let z0 = self.config.origin_xz.y + r as f64 * dz;
            for c in 0..cols {
                let x0 = self.config.origin_xz.x + c as f64 * dx;
                for _ in 0..per_tile {
                    let x = x0 + rng.next_f64() * dx;
                    let z = z0 + rng.next_f64() * dz;
                    let excluded = exclusions.iter().any(|&(center, rad)| {
                        let ddx = x - center.x;
                        let ddz = z - center.y;
                        ddx * ddx + ddz * ddz < rad * rad
                    });
                    if excluded {
                        continue;
                    }
                    let yaw = rng.next_f64() * TAU;
                    let height = 0.30 + rng.next_f64() * 0.28;
                    let shade = (0.80 + 0.36 * rng.next_f64()) as f32;
                    let warm = (0.94 + 0.14 * rng.next_f64()) as f32;
                    out.push(GrassBlade {
                        position: Vec3::new(x, 0.0, z),
                        yaw,
                        height,
                        tint: [
                            (base_tint[0] * shade * warm).clamp(0.0, 1.0),
                            (base_tint[1] * shade).clamp(0.0, 1.0),
                            (base_tint[2] * shade).clamp(0.0, 1.0),
                        ],
                    });
                }
            }
        }
        out
    }
}

/// Maps signed bend `v ∈ [-1, 1]` to `[0, 255]` with `0.0` mapping to `128`.
fn quantize_signed(v: f64) -> u32 {
    let clamped = v.clamp(-1.0, 1.0);
    // Exact center at 128 when clamped == 0.0 so still air decodes to 0 bend
    // (128 / 255 * 2 - 1 ≈ +0.0039, wait: let's check shader decode!
    // In GLSL: (tex.rg * 255.0 - 128.0) / 127.0 gives EXACT 0.0 for 128!).
    let raw = 128.0 + clamped * 127.0;
    (raw + 0.5).clamp(0.0, 255.0) as u32
}
