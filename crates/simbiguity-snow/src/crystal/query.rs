//! Read-only accessors, O(1) point queries, symmetry verification,
//! deterministic fingerprinting, and `Simulation` / `Snapshot` trait impls.

use alloc::vec::Vec;

use simbiguity_core::{Seconds, Simulation, Snapshot};
use simbiguity_math::Vec3;

use super::lattice::{xy_to_axial, SQRT_3};
use super::types::{
    CrystalHabit, CrystalInput, CrystalModel, CrystalState, GravnerGriffeathParams,
};
use super::Crystal;

impl Crystal {
    /// Returns the hexagonal ice mask (`0` = unfrozen vapor, `1..=255` = frozen
    /// ice intensity) aligned with [`Self::coords`].
    pub fn mask(&self) -> Vec<u8> {
        let n = self.lattice.coords.len();
        let mut out = Vec::with_capacity(n);
        match self.model {
            CrystalModel::Reiter => {
                for &s in &self.reiter_s {
                    if s >= 1.0 {
                        let intensity = (160.0 + ((s - 1.0) * 180.0).clamp(0.0, 95.0)) as u8;
                        out.push(intensity.max(1));
                    } else {
                        out.push(0);
                    }
                }
            }
            CrystalModel::GravnerGriffeath => {
                for i in 0..n {
                    if self.gg_attached[i] {
                        let c = self.gg_crystal[i];
                        let intensity = (150.0 + ((c - 0.5) * 90.0).clamp(0.0, 105.0)) as u8;
                        out.push(intensity.max(1));
                    } else {
                        out.push(0);
                    }
                }
            }
        }
        out
    }

    /// Classified morphological habit of the crystal ([`CrystalHabit`]).
    #[inline]
    pub fn habit(&self) -> CrystalHabit {
        self.state.habit
    }

    /// Hexagonal grid radius `R`.
    #[inline]
    pub fn radius(&self) -> i32 {
        self.lattice.radius
    }

    /// Number of cells in the hexagonal grid (`1 + 3·R·(R+1)`).
    #[inline]
    pub fn cell_count(&self) -> usize {
        self.lattice.coords.len()
    }

    /// Axial `(q, r)` coordinates of every cell in lattice index order.
    #[inline]
    pub fn coords(&self) -> &[(i32, i32)] {
        &self.lattice.coords
    }

    /// 1-based growth step at which each cell froze (`0` if still unfrozen).
    #[inline]
    pub fn frozen_steps(&self) -> &[u32] {
        &self.frozen_step
    }

    /// Active cellular automaton model.
    #[inline]
    pub fn model(&self) -> CrystalModel {
        self.model
    }

    /// Current Reiter `(alpha, beta, gamma)` parameters.
    #[inline]
    pub fn reiter_params(&self) -> (f64, f64, f64) {
        (self.alpha, self.beta, self.gamma)
    }

    /// Current Gravner–Griffeath parameters.
    #[inline]
    pub fn gravner_griffeath_params(&self) -> GravnerGriffeathParams {
        self.gg
    }

    /// Number of frozen hexagonal cells.
    #[inline]
    pub fn frozen_count(&self) -> usize {
        self.state.frozen_cells
    }

    /// Maximum hex distance from `(0, 0)` reached by any frozen cell.
    #[inline]
    pub fn max_radius(&self) -> i32 {
        self.state.max_radius
    }

    /// Compactness / solidity ratio: frozen cells divided by the cells of a
    /// solid hexagon of radius [`Self::max_radius`].
    #[inline]
    pub fn fill_ratio(&self) -> f64 {
        self.state.fill_ratio
    }

    /// Aspect ratio `c / a` comparing prismatic height to basal radius.
    #[inline]
    pub fn c_to_a_ratio(&self) -> f64 {
        self.state.c_to_a_ratio
    }

    /// Number of growth steps executed so far.
    #[inline]
    pub fn step_count(&self) -> u64 {
        self.state.step_count
    }

    /// Cheap O(1) point query: returns `true` if axial cell `(q, r)` is frozen.
    #[inline]
    pub fn is_frozen(&self, q: i32, r: i32) -> bool {
        let Some(idx) = self.lattice.index_of(q, r) else {
            return false;
        };
        match self.model {
            CrystalModel::Reiter => self.reiter_s[idx] >= 1.0,
            CrystalModel::GravnerGriffeath => self.gg_attached[idx],
        }
    }

    /// Cheap O(1) point query: returns the scalar water/ice state at `(q, r)`
    /// without copying any grid buffers (`0.0` outside the lattice).
    #[inline]
    pub fn sample_axial(&self, q: i32, r: i32) -> f64 {
        let Some(idx) = self.lattice.index_of(q, r) else {
            return 0.0;
        };
        match self.model {
            CrystalModel::Reiter => self.reiter_s[idx],
            CrystalModel::GravnerGriffeath => {
                if self.gg_attached[idx] {
                    self.gg_crystal[idx]
                } else {
                    self.gg_vapor[idx] + self.gg_boundary[idx]
                }
            }
        }
    }

    /// Cheap O(1) continuous 2D point query in normalized crystal space
    /// `[-1, 1] × [-1, 1]`. Returns ice mass (`> 0.0`) inside frozen ice and
    /// `0.0` in empty vapor.
    #[inline]
    pub fn sample_xy(&self, x: f64, y: f64) -> f64 {
        let scale = SQRT_3 * f64::from(self.lattice.radius);
        let (q, r) = xy_to_axial(x * scale, y * scale);
        let Some(idx) = self.lattice.index_of(q, r) else {
            return 0.0;
        };
        match self.model {
            CrystalModel::Reiter => {
                let s = self.reiter_s[idx];
                if s >= 1.0 {
                    s
                } else {
                    0.0
                }
            }
            CrystalModel::GravnerGriffeath => {
                if self.gg_attached[idx] {
                    self.gg_crystal[idx]
                } else {
                    0.0
                }
            }
        }
    }

    /// Cheap O(1) 3D point query in normalized crystal coordinates (`x, y` in
    /// `[-1, 1]` basal plane, `|z| <= c_to_a_ratio * 0.5` along the c-axis).
    #[inline]
    pub fn sample_point_3d(&self, point: Vec3) -> f64 {
        let half_h = (self.state.c_to_a_ratio * 0.5).max(0.05);
        if point.z.abs() > half_h {
            return 0.0;
        }
        self.sample_xy(point.x, point.y)
    }

    /// Maximum absolute difference between every lattice cell `(q, r)` and its
    /// 60° counter-clockwise rotation `(-r, q + r)`.
    ///
    /// Returns `0.0` (bit-exact) whenever the crystal started symmetric and
    /// `sigma == 0.0`.
    pub fn rotation_60_max_diff(&self) -> f64 {
        let mut max_diff = 0.0_f64;
        let n = self.lattice.coords.len();
        match self.model {
            CrystalModel::Reiter => {
                for i in 0..n {
                    let j = self.lattice.rot60[i] as usize;
                    let diff = (self.reiter_s[i] - self.reiter_s[j]).abs();
                    if diff > max_diff {
                        max_diff = diff;
                    }
                }
            }
            CrystalModel::GravnerGriffeath => {
                for i in 0..n {
                    let j = self.lattice.rot60[i] as usize;
                    if self.gg_attached[i] != self.gg_attached[j] {
                        return 1.0;
                    }
                    let d1 = (self.gg_crystal[i] - self.gg_crystal[j]).abs();
                    let d2 = (self.gg_boundary[i] - self.gg_boundary[j]).abs();
                    let d3 = (self.gg_vapor[i] - self.gg_vapor[j]).abs();
                    let d = d1.max(d2).max(d3);
                    if d > max_diff {
                        max_diff = d;
                    }
                }
            }
        }
        max_diff
    }

    /// Deterministic 64-bit FNV-1a fingerprint over the full crystal state.
    pub fn fingerprint(&self) -> u64 {
        fn mix_u64(h: &mut u64, v: u64) {
            for b in v.to_le_bytes() {
                *h ^= u64::from(b);
                *h = h.wrapping_mul(0x0000_0100_0000_01b3);
            }
        }
        fn mix_f64(h: &mut u64, v: f64) {
            let bits = if v == 0.0 {
                0.0_f64.to_bits()
            } else {
                v.to_bits()
            };
            mix_u64(h, bits);
        }

        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        mix_u64(&mut h, self.state.step_count);
        mix_u64(&mut h, self.lattice.radius as u64);
        mix_f64(&mut h, self.c_extent);
        mix_f64(&mut h, self.a_extent);
        match self.model {
            CrystalModel::Reiter => {
                mix_u64(&mut h, 1);
                for &s in &self.reiter_s {
                    mix_f64(&mut h, s);
                }
            }
            CrystalModel::GravnerGriffeath => {
                mix_u64(&mut h, 2);
                for i in 0..self.lattice.coords.len() {
                    mix_u64(&mut h, u64::from(self.gg_attached[i]));
                    mix_f64(&mut h, self.gg_crystal[i]);
                    mix_f64(&mut h, self.gg_boundary[i]);
                    mix_f64(&mut h, self.gg_vapor[i]);
                }
            }
        }
        h
    }
}

impl Simulation for Crystal {
    type State = CrystalState;
    type Input = CrystalInput;

    fn step(&mut self, dt: Seconds) {
        if !dt.0.is_finite() || dt.0 <= 0.0 {
            return;
        }
        self.dt_accum_s += dt.0;
        while self.dt_accum_s + 1e-12 >= self.step_dt_s {
            self.dt_accum_s = (self.dt_accum_s - self.step_dt_s).max(0.0);
            self.grow_step();
        }
    }

    fn apply(&mut self, input: CrystalInput) {
        match input {
            CrystalInput::Conditions {
                temp_c,
                supersaturation,
            } => self.set_conditions(temp_c, supersaturation),
            CrystalInput::ReiterParams { alpha, beta, gamma } => {
                if alpha.is_finite()
                    && (0.05..=2.0).contains(&alpha)
                    && beta.is_finite()
                    && (0.1..=0.99).contains(&beta)
                    && gamma.is_finite()
                    && (0.0..=0.1).contains(&gamma)
                {
                    let prev_beta = self.beta;
                    self.alpha = alpha;
                    self.beta = beta;
                    self.gamma = gamma;
                    if self.model == CrystalModel::Reiter && (prev_beta - beta).abs() > 1e-12 {
                        for v in &mut self.reiter_s {
                            if *v < 1.0 {
                                *v = beta;
                            }
                        }
                    }
                }
            }
            CrystalInput::GravnerGriffeathParams(params) => {
                if params.validate().is_ok() {
                    let prev_rho = self.gg.rho;
                    self.gg = params;
                    if self.model == CrystalModel::GravnerGriffeath
                        && (prev_rho - params.rho).abs() > 1e-12
                    {
                        for (i, att) in self.gg_attached.iter().enumerate() {
                            if !*att {
                                self.gg_vapor[i] = params.rho;
                            }
                        }
                    }
                }
            }
            CrystalInput::Reset => self.reset(),
        }
    }

    fn state(&self) -> &CrystalState {
        &self.state
    }
}

impl Snapshot for Crystal {
    type Snapshot = Crystal;

    fn snapshot(&self) -> Crystal {
        self.clone()
    }

    fn restore(&mut self, snapshot: &Crystal) {
        *self = snapshot.clone();
    }
}
