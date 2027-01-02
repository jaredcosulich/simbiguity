//! [`Glacier`] construction and [`simbiguity_core::Simulation`] /
//! [`simbiguity_core::Snapshot`] trait implementations.

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_core::{Rng, Seconds, Simulation, Snapshot};

use crate::error::GlacierError;
use crate::params::{Boundary, GlacierParams, DEFAULT_SEED};
use crate::state::{GlacierInput, GlacierSnapshot, GlacierState};

/// 2D shallow-ice glacier simulator over an arbitrary bedrock heightfield.
#[derive(Debug, Clone, PartialEq)]
pub struct Glacier {
    pub(crate) state: GlacierState,
    pub(crate) params: GlacierParams,
    pub(crate) boundary: Boundary,
    pub(crate) rng: Rng,
    // Pre-allocated scratch buffers so `step()` performs zero heap allocations.
    pub(crate) surface: Vec<f64>,
    pub(crate) flux_x: Vec<f64>,
    pub(crate) flux_z: Vec<f64>,
    pub(crate) outflow: Vec<f64>,
    pub(crate) scale: Vec<f64>,
}

impl Glacier {
    /// Creates a new ice-free `width × height` glacier simulation over bedrock
    /// elevations `bed` (row-major `iz * width + ix`, metres) with square grid
    /// spacing `cell_size` (metres) and default temperate valley parameters.
    ///
    /// Defaults to [`Boundary::Closed`], temperate ice (`273.15 K`), linear
    /// mass balance around `2800 m` ELA, Weertman basal sliding, and
    /// [`DEFAULT_SEED`].
    pub fn new(
        width: usize,
        height: usize,
        bed: &[f64],
        cell_size: f64,
    ) -> Result<Self, GlacierError> {
        Self::with_params(width, height, bed, cell_size, GlacierParams::default())
    }

    /// Creates a new `width × height` glacier simulation with custom
    /// [`GlacierParams`].
    pub fn with_params(
        width: usize,
        height: usize,
        bed: &[f64],
        cell_size: f64,
        params: GlacierParams,
    ) -> Result<Self, GlacierError> {
        if width < 2 || height < 2 {
            return Err(GlacierError::InvalidDimensions {
                reason: "width and height must both be >= 2",
            });
        }
        let n = width
            .checked_mul(height)
            .ok_or(GlacierError::InvalidDimensions {
                reason: "width * height overflows usize",
            })?;
        if bed.len() != n {
            return Err(GlacierError::SliceLengthMismatch {
                expected: n,
                actual: bed.len(),
            });
        }
        if !(cell_size.is_finite() && cell_size > 0.0) {
            return Err(GlacierError::InvalidParameter {
                name: "cell_size",
                value: cell_size,
            });
        }
        for (index, &b) in bed.iter().enumerate() {
            if !b.is_finite() {
                return Err(GlacierError::InvalidCellValue { index, value: b });
            }
        }
        params.validate()?;

        let x_faces = (width - 1) * height;
        let z_faces = width * (height - 1);

        let state = GlacierState {
            width,
            height,
            cell_size,
            time_s: 0.0,
            bed: bed.to_vec(),
            thickness: vec![0.0; n],
            surface_vx: vec![0.0; n],
            surface_vz: vec![0.0; n],
            basal_sliding: vec![0.0; n],
            abrasion_rate: vec![0.0; n],
            mass_balance: vec![0.0; n],
            initial_volume_m3: 0.0,
            cumulative_mass_balance_m3: 0.0,
            calving_outflow_volume_m3: 0.0,
            substeps_last_step: 0,
        };

        let mut glacier = Self {
            state,
            params,
            boundary: Boundary::Closed,
            rng: Rng::new(DEFAULT_SEED),
            surface: vec![0.0; n],
            flux_x: vec![0.0; x_faces],
            flux_z: vec![0.0; z_faces],
            outflow: vec![0.0; n],
            scale: vec![1.0; n],
        };
        glacier.refresh_diagnostics();
        Ok(glacier)
    }
}

impl Simulation for Glacier {
    type State = GlacierState;
    type Input = GlacierInput;

    fn step(&mut self, dt: Seconds) {
        self.step_impl::<{ simbiguity_math::stencil::HAS_HW_SIMD }>(dt);
    }

    fn apply(&mut self, input: Self::Input) {
        match input {
            GlacierInput::SetEla(ela_m) => {
                let _ = self.set_ela(ela_m);
            }
            GlacierInput::SetBalanceGradient(grad) => {
                let _ = self.set_balance_gradient(grad);
            }
            GlacierInput::SetClimate {
                temp_offset_c,
                precip_scale,
            } => {
                let _ = self.set_climate(temp_offset_c, precip_scale);
            }
            GlacierInput::SetIceTemperature(temp_k) => {
                let _ = self.set_ice_temperature(temp_k);
            }
            GlacierInput::SetBed(bed) => {
                let _ = self.set_bed(&bed);
            }
            GlacierInput::PerturbSnow { amplitude_m } => {
                if amplitude_m.is_finite() && amplitude_m > 0.0 {
                    let ela = self.effective_ela();
                    let cell_area = self.state.cell_size * self.state.cell_size;
                    let mut added = 0.0;
                    for i in 0..self.state.thickness.len() {
                        if self.state.bed[i] >= ela {
                            let dh = self.rng.next_f64() * amplitude_m;
                            self.state.thickness[i] += dh;
                            added += dh;
                        }
                    }
                    self.state.cumulative_mass_balance_m3 += added * cell_area;
                    self.refresh_diagnostics();
                }
            }
        }
    }

    fn state(&self) -> &Self::State {
        &self.state
    }
}

impl Snapshot for Glacier {
    type Snapshot = GlacierSnapshot;

    fn snapshot(&self) -> Self::Snapshot {
        GlacierSnapshot {
            state: self.state.clone(),
            params: self.params,
            boundary: self.boundary,
            rng: self.rng.clone(),
        }
    }

    fn restore(&mut self, snapshot: &Self::Snapshot) {
        self.state = snapshot.state.clone();
        self.params = snapshot.params;
        self.boundary = snapshot.boundary;
        self.rng = snapshot.rng.clone();
        let n = self.state.width * self.state.height;
        if self.surface.len() != n {
            self.surface.resize(n, 0.0);
            self.outflow.resize(n, 0.0);
            self.scale.resize(n, 1.0);
            self.flux_x
                .resize((self.state.width - 1) * self.state.height, 0.0);
            self.flux_z
                .resize(self.state.width * (self.state.height - 1), 0.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use alloc::vec::Vec;

    use super::*;
    use crate::sia::SECONDS_PER_YEAR;

    fn make_valley_glacier(boundary: Boundary) -> Glacier {
        let (w, h) = (16, 12);
        let mut bed = Vec::with_capacity(w * h);
        for iz in 0..h {
            let dz = (iz as f64 - 5.5) / 5.5;
            for ix in 0..w {
                bed.push(3200.0 - 50.0 * ix as f64 + 180.0 * dz * dz);
            }
        }
        let mut g = Glacier::new(w, h, &bed, 300.0).expect("valid glacier");
        g.set_boundary(boundary);
        let seed: Vec<f64> = bed
            .iter()
            .map(|&b| ((b - 2700.0) * 0.14).clamp(0.0, 80.0))
            .collect();
        g.set_thickness(&seed).expect("valid thickness");
        g
    }

    /// Verifies `Glacier::step_scalar` produces bit-identical thickness,
    /// velocity, sliding, and abrasion fields to `Simulation::step`.
    #[test]
    fn step_scalar_matches_step_bit_for_bit() {
        let mut simd = make_valley_glacier(Boundary::OpenEnds);
        let mut scalar = simd.clone();

        for _ in 0..3 {
            simd.step(Seconds(SECONDS_PER_YEAR));
            scalar.step_scalar(Seconds(SECONDS_PER_YEAR));
        }
        assert_eq!(simd.state(), scalar.state());
        assert_eq!(simd.rng, scalar.rng);
        for (a, b) in simd.state().thickness.iter().zip(&scalar.state().thickness) {
            assert_eq!(a.to_bits(), b.to_bits());
        }
        for (a, b) in simd
            .state()
            .surface_vx
            .iter()
            .zip(&scalar.state().surface_vx)
        {
            assert_eq!(a.to_bits(), b.to_bits());
        }
        for (a, b) in simd
            .state()
            .surface_vz
            .iter()
            .zip(&scalar.state().surface_vz)
        {
            assert_eq!(a.to_bits(), b.to_bits());
        }
    }

    /// Verifies `step_years_without_diagnostics` followed by
    /// `refresh_diagnostics_now` matches `step_years` and `step_years_legacy`
    /// bit for bit across all boundary policies and non-uniform mass balance.
    #[test]
    fn deferred_diagnostics_and_legacy_step_match_step_years_bit_for_bit() {
        for boundary in [Boundary::Closed, Boundary::Open, Boundary::OpenEnds] {
            let mut fast = make_valley_glacier(boundary);
            let mut normal = fast.clone();
            let mut legacy = fast.clone();

            for _ in 0..4 {
                fast.step_years_without_diagnostics(2.5);
                normal.step_years(2.5);
                legacy.step_years_legacy(2.5);
            }
            fast.refresh_diagnostics_now();

            assert_eq!(fast.state(), normal.state());
            assert_eq!(legacy.state(), normal.state());
            for (a, b) in fast.thickness().iter().zip(normal.thickness()) {
                assert_eq!(a.to_bits(), b.to_bits());
            }
            for (a, b) in fast.abrasion_rate().iter().zip(normal.abrasion_rate()) {
                assert_eq!(a.to_bits(), b.to_bits());
            }
            for (a, b) in fast.basal_sliding().iter().zip(normal.basal_sliding()) {
                assert_eq!(a.to_bits(), b.to_bits());
            }
        }
    }

    /// Advisory acceptance test: verifies the 256×256 glacier SIMD step stays
    /// at least 1.2× faster than its bit-identical scalar twin on the same run
    /// (matching the `min_ratio glaciers_256_simd_speedup 1.2` floor in
    /// `site/bench-budget.txt`).
    #[cfg(feature = "std")]
    #[test]
    #[ignore = "same_run_ratio"]
    #[allow(unexpected_cfgs)]
    fn glaciers_256_simd_speedup() {
        use simbiguity_core::timing::{check_ratio_budget, measure_interleaved_ratio};

        let nx = 256usize;
        let nz = 256usize;
        let dx = 400.0;
        let mut bed = alloc::vec![0.0; nx * nz];
        for iz in 0..nz {
            let dz = (iz as f64 - 127.5) / 127.5;
            for ix in 0..nx {
                let ux = ix as f64 / (nx - 1) as f64;
                bed[iz * nx + ix] = 3200.0 - 1100.0 * ux + 260.0 * dz * dz;
            }
        }
        let params = GlacierParams {
            sliding: crate::SlidingParams {
                sliding_coeff: 2.0e-17,
                weertman_m: 2.0,
                abrasion_coeff: 1.0e-4,
            },
            ..GlacierParams::default()
        };
        let mut simd_g = Glacier::with_params(nx, nz, &bed, dx, params).expect("256x256 glacier");
        simd_g.set_boundary(Boundary::OpenEnds);
        let seed: alloc::vec::Vec<f64> = bed
            .iter()
            .map(|&b| ((b - 2700.0) * 0.14).clamp(0.0, 90.0))
            .collect();
        simd_g.set_thickness(&seed).expect("seed");
        simd_g.step(Seconds(SECONDS_PER_YEAR));
        let mut scalar_g = simd_g.clone();

        // Warm caches and frequency scaling.
        simd_g.step(Seconds(SECONDS_PER_YEAR));
        scalar_g.step_scalar(Seconds(SECONDS_PER_YEAR));

        // `glaciers_256_simd_speedup >= 1.2` <=> `simd / scalar <= 1.0 / 1.2`.
        const MIN_SPEEDUP: f64 = 1.2;
        const MAX_RATIO: f64 = 1.0 / MIN_SPEEDUP;
        let measurement = measure_interleaved_ratio(
            7,
            || {
                for _ in 0..3 {
                    simd_g.step(Seconds(SECONDS_PER_YEAR));
                }
                core::hint::black_box(simd_g.thickness()[0]);
            },
            || {
                for _ in 0..3 {
                    scalar_g.step_scalar(Seconds(SECONDS_PER_YEAR));
                }
                core::hint::black_box(scalar_g.thickness()[0]);
            },
        );
        if let Err(msg) = check_ratio_budget(
            &measurement,
            MAX_RATIO,
            cfg!(not(coverage)),
            "glaciers_256_simd_speedup",
        ) {
            panic!("{msg}");
        }
    }
}
