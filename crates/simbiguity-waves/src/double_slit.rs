//! Two-slit interference setup and screen fringe-spacing measurement for a
//! [`Tank`].

use alloc::vec::Vec;

use crate::error::{positive, WaveError};
use crate::tank::{Tank, TankParams};

/// The distance between neighbouring bright fringes in a screen profile,
/// measured around the brightest fringe nearest the middle.
///
/// Peaks are found as local maxima above a fifth of the brightest, refined
/// with a parabola through each peak and its neighbours, then the gaps to
/// the fringes either side of the central one are averaged. `spacing` is the
/// distance between profile samples in metres. `None` if fewer than three
/// fringes are visible.
pub fn fringe_spacing(profile: &[f64], spacing: f64) -> Option<f64> {
    let loudest = profile.iter().cloned().fold(0.0_f64, f64::max);
    if loudest <= 0.0 || profile.len() < 3 {
        return None;
    }
    let mut peaks: Vec<f64> = Vec::new();
    for k in 1..profile.len() - 1 {
        let (a, b, c) = (profile[k - 1], profile[k], profile[k + 1]);
        if b > a && b >= c && b > 0.2 * loudest {
            let curve = a - 2.0 * b + c;
            let offset = if curve != 0.0 {
                0.5 * (a - c) / curve
            } else {
                0.0
            };
            peaks.push((k as f64 + offset) * spacing);
        }
    }
    if peaks.len() < 3 {
        return None;
    }
    let middle = (profile.len() - 1) as f64 * spacing / 2.0;
    let mut centre = 0;
    for (n, p) in peaks.iter().enumerate() {
        if (p - middle).abs() < (peaks[centre] - middle).abs() {
            centre = n;
        }
    }
    if centre == 0 || centre + 1 >= peaks.len() {
        return None;
    }
    Some(0.5 * (peaks[centre + 1] - peaks[centre - 1]))
}

/// A ready-made two-slit experiment: plane waves from a line source pass a
/// barrier with two narrow slits, and a screen line stands behind it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DoubleSlit {
    /// Wavelength `λ` in metres.
    pub wavelength: f64,
    /// Centre-to-centre slit separation `d` in metres.
    pub separation: f64,
    /// Width of each slit in metres (narrower than `λ` keeps each slit a
    /// near-point source).
    pub slit_width: f64,
    /// Distance `L` from the barrier to the screen in metres.
    pub screen_distance: f64,
    /// Half the height of the screen region, in metres.
    pub half_height: f64,
    /// Cells per wavelength (10 or more keeps the speed accurate).
    pub cells_per_wavelength: f64,
    /// Courant number to step at (at most √3/2).
    pub courant: f64,
}

/// The barrier's x position in a [`DoubleSlit`] tank is the sponge depth
/// plus this many wavelengths (room for the line source behind it).
const SOURCE_ROOM: f64 = 2.5;

/// The absorbing sponge in a [`DoubleSlit`] tank is this many wavelengths deep.
const SPONGE_WAVELENGTHS: f64 = 5.0;

impl DoubleSlit {
    /// Young's textbook prediction for the fringe spacing: `λL/d`.
    pub fn predicted_spacing(&self) -> f64 {
        self.wavelength * self.screen_distance / self.separation
    }

    /// The sponge depth used.
    fn sponge(&self) -> f64 {
        SPONGE_WAVELENGTHS * self.wavelength
    }

    /// x of the slit barrier, in metres.
    pub fn barrier_x(&self) -> f64 {
        self.sponge() + SOURCE_ROOM * self.wavelength
    }

    /// x of the screen, in metres.
    pub fn screen_x(&self) -> f64 {
        self.barrier_x() + self.screen_distance
    }

    /// The ripple speed the tank is built with, in m/s (shallow water).
    pub const WAVE_SPEED: f64 = 0.25;

    /// Seconds until the pattern on the screen has settled: long enough for
    /// the first ripples to reach the far corner of the screen, plus four
    /// periods for the start-up transient to pass.
    pub fn settle_time(&self) -> f64 {
        let reach = self.screen_x() + self.half_height;
        (reach + 4.0 * self.wavelength) / Self::WAVE_SPEED
    }

    /// Builds the tank, with ripples at 0.25 m/s (shallow water).
    ///
    /// # Errors
    /// Anything [`Tank::new`] refuses, including [`WaveError::CflViolated`]
    /// for a Courant number above √3/2.
    pub fn build(&self) -> Result<Tank, WaveError> {
        positive(self.wavelength, "wavelength")?;
        positive(self.separation, "separation")?;
        positive(self.screen_distance, "screen distance")?;
        positive(self.half_height, "half height")?;
        positive(self.cells_per_wavelength, "cells per wavelength")?;
        positive(self.courant, "courant number")?;
        let speed = Self::WAVE_SPEED;
        let h = self.wavelength / self.cells_per_wavelength;
        let sponge = self.sponge();
        let width = self.screen_x() + self.wavelength + sponge;
        let height = 2.0 * (self.half_height + sponge);
        let mut tank = Tank::new(TankParams {
            width,
            height,
            spacing: h,
            wave_speed: speed,
            dt: self.courant * h / speed,
            absorbing_width: sponge,
        })?;
        let mid = (tank.ny() - 1) as f64 * h / 2.0;
        let half = self.separation / 2.0;
        tank.add_barrier(self.barrier_x(), &[mid - half, mid + half], self.slit_width)?;
        tank.add_line_source(sponge + 0.5 * self.wavelength, speed / self.wavelength, 1.0)?;
        Ok(tank)
    }
}
