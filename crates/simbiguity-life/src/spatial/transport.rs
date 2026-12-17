//! Conservative finite-volume diffusion, habitat-gradient upwind advection,
//! and seeded demographic noise.

use alloc::vec::Vec;

use simbiguity_core::Rng;
use simbiguity_math::float::sqrt;
use simbiguity_math::simd::F64x2;
use simbiguity_math::stencil::{step_diffusion_5pt, step_diffusion_5pt_scalar, Halo};

use super::dynamics::{SpeciesConfig, SpeciesRole};
use super::habitat::{face_conductance, HabitatCell, HabitatGrid};

/// Local demographic extinction floor when stochastic demographic noise is active.
const STOCHASTIC_EXTINCTION_FLOOR: f64 = 1e-4;

/// Precomputed interior face conductances and uniform-habitat metadata across the grid.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct FaceConductances {
    /// Horizontal face conductances for prey (length `(nx - 1) * nz`).
    pub prey_x: Vec<f64>,
    /// Vertical face conductances for prey (length `nx * (nz - 1)`).
    pub prey_z: Vec<f64>,
    /// Horizontal face conductances for predators (zero across refuge edges).
    pub pred_x: Vec<f64>,
    /// Vertical face conductances for predators (zero across refuge edges).
    pub pred_z: Vec<f64>,
    /// Maximum adjacent carrying-capacity jump `max |K_b - K_a|` for CFL estimation.
    pub max_k_diff: f64,
    /// True when every prey face conductance is identically 1.0 (uniform traversable habitat).
    pub prey_uniform_one: bool,
    /// True when every predator face conductance is identically 1.0.
    pub pred_uniform_one: bool,
    /// `Some(k)` when no cell is a refuge or barrier and every cell has identical `carrying_capacity == k > 0.0`.
    pub uniform_open_k: Option<f64>,
}

impl FaceConductances {
    pub(crate) fn empty() -> Self {
        Self {
            prey_x: Vec::new(),
            prey_z: Vec::new(),
            pred_x: Vec::new(),
            pred_z: Vec::new(),
            max_k_diff: 0.0,
            prey_uniform_one: false,
            pred_uniform_one: false,
            uniform_open_k: None,
        }
    }

    pub(crate) fn rebuild(&mut self, grid: HabitatGrid, habitat: &[HabitatCell], refuge: &[bool]) {
        let mut max_k_diff = 0.0_f64;
        rebuild_axis(
            grid.nx,
            grid.nz,
            grid.nx.saturating_sub(1),
            1,
            habitat,
            refuge,
            &mut self.prey_x,
            &mut self.pred_x,
            &mut max_k_diff,
        );
        rebuild_axis(
            grid.nx,
            grid.nz.saturating_sub(1),
            grid.nx,
            grid.nx,
            habitat,
            refuge,
            &mut self.prey_z,
            &mut self.pred_z,
            &mut max_k_diff,
        );
        self.max_k_diff = max_k_diff;
        self.prey_uniform_one =
            self.prey_x.iter().all(|&c| c == 1.0) && self.prey_z.iter().all(|&c| c == 1.0);
        self.pred_uniform_one =
            self.pred_x.iter().all(|&c| c == 1.0) && self.pred_z.iter().all(|&c| c == 1.0);
        self.uniform_open_k = if !habitat.is_empty() && !refuge.iter().any(|&r| r) {
            let k0 = habitat[0].carrying_capacity;
            if k0 > 0.0
                && habitat
                    .iter()
                    .all(|c| !c.is_barrier() && c.carrying_capacity.to_bits() == k0.to_bits())
            {
                Some(k0)
            } else {
                None
            }
        } else {
            None
        };
    }
}

#[allow(clippy::too_many_arguments)]
fn rebuild_axis(
    nx: usize,
    rows: usize,
    cols: usize,
    step_b: usize,
    habitat: &[HabitatCell],
    refuge: &[bool],
    prey_out: &mut Vec<f64>,
    pred_out: &mut Vec<f64>,
    max_k_diff: &mut f64,
) {
    let count = rows * cols;
    prey_out.clear();
    prey_out.reserve(count);
    pred_out.clear();
    pred_out.reserve(count);
    for iz in 0..rows {
        let row = iz * nx;
        for ix in 0..cols {
            let a = row + ix;
            let b = a + step_b;
            let cond = face_conductance(habitat[a], habitat[b]);
            prey_out.push(cond);
            pred_out.push(if refuge[a] || refuge[b] { 0.0 } else { cond });
            if cond > 0.0 {
                let dk = (habitat[b].carrying_capacity - habitat[a].carrying_capacity).abs();
                if dk > *max_k_diff {
                    *max_k_diff = dk;
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn apply_boundary_diffusion_row(
    x_cols: usize,
    diff_coeff: f64,
    has_u: bool,
    has_d: bool,
    u_row: &[f64],
    u_up: &[f64],
    u_dn: &[f64],
    fx_row: &[f64],
    fz_up: &[f64],
    fz_dn: &[f64],
    s_row: &mut [f64],
) {
    let mut prev_fx = 0.0_f64;
    for ix in 0..x_cols {
        let uc = u_row[ix];
        let fx = diff_coeff * fx_row[ix] * (uc - u_row[ix + 1]);
        let mut val = uc + prev_fx - fx;
        if has_u {
            val += diff_coeff * fz_up[ix] * (u_up[ix] - uc);
        }
        if has_d {
            val -= diff_coeff * fz_dn[ix] * (uc - u_dn[ix]);
        }
        s_row[ix] = val;
        prev_fx = fx;
    }
    let last = x_cols;
    let uc = u_row[last];
    let mut val = uc + prev_fx;
    if has_u {
        val += diff_coeff * fz_up[last] * (u_up[last] - uc);
    }
    if has_d {
        val -= diff_coeff * fz_dn[last] * (uc - u_dn[last]);
    }
    s_row[last] = val;
}

#[allow(clippy::too_many_arguments)]
fn apply_heterogeneous_diffusion<const USE_SIMD: bool>(
    nx: usize,
    nz: usize,
    diff_coeff: f64,
    field: &[f64],
    face_x: &[f64],
    face_z: &[f64],
    scratch: &mut [f64],
) {
    let x_cols = nx - 1;
    let diff_v = F64x2::splat(diff_coeff);
    let simd_x = if USE_SIMD { x_cols & !1 } else { 0 };

    for iz in 0..nz {
        let row = iz * nx;
        let u_row = &field[row..(row + nx)];
        let fx_row = &face_x[(iz * x_cols)..(iz * x_cols + x_cols)];
        let s_row = &mut scratch[row..(row + nx)];
        let has_u = iz > 0;
        let has_d = iz + 1 < nz;
        let u_up = if has_u {
            &field[(row - nx)..row]
        } else {
            u_row
        };
        let fz_up = if has_u {
            &face_z[((iz - 1) * nx)..(iz * nx)]
        } else {
            &face_z[..nx]
        };
        let u_dn = if has_d {
            &field[(row + nx)..(row + 2 * nx)]
        } else {
            u_row
        };
        let fz_dn = if has_d {
            &face_z[(iz * nx)..((iz + 1) * nx)]
        } else {
            &face_z[..nx]
        };

        if !(has_u && has_d) {
            apply_boundary_diffusion_row(
                x_cols, diff_coeff, has_u, has_d, u_row, u_up, u_dn, fx_row, fz_up, fz_dn, s_row,
            );
            continue;
        }

        let mut prev_fx = 0.0_f64;
        let mut ix = 0;
        while ix < simd_x {
            let uc = F64x2::from_array([u_row[ix], u_row[ix + 1]]);
            let ur = F64x2::from_array([u_row[ix + 1], u_row[ix + 2]]);
            let fx_v = diff_v * F64x2::from_array([fx_row[ix], fx_row[ix + 1]]) * (uc - ur);
            let [fx0, fx1] = fx_v.to_array();
            let prev_v = F64x2::new(prev_fx, fx0);
            let fz_u = diff_v
                * F64x2::from_array([fz_up[ix], fz_up[ix + 1]])
                * (F64x2::from_array([u_up[ix], u_up[ix + 1]]) - uc);
            let fz_d = diff_v
                * F64x2::from_array([fz_dn[ix], fz_dn[ix + 1]])
                * (uc - F64x2::from_array([u_dn[ix], u_dn[ix + 1]]));
            let [s0, s1] = ((((uc + prev_v) - fx_v) + fz_u) - fz_d).to_array();
            s_row[ix] = s0;
            s_row[ix + 1] = s1;
            prev_fx = fx1;
            ix += 2;
        }
        while ix < x_cols {
            let uc = u_row[ix];
            let fx = diff_coeff * fx_row[ix] * (uc - u_row[ix + 1]);
            let fz_u = diff_coeff * fz_up[ix] * (u_up[ix] - uc);
            let fz_d = diff_coeff * fz_dn[ix] * (uc - u_dn[ix]);
            s_row[ix] = uc + prev_fx - fx + fz_u - fz_d;
            prev_fx = fx;
            ix += 1;
        }
        let last = x_cols;
        let uc = u_row[last];
        let fz_u = diff_coeff * fz_up[last] * (u_up[last] - uc);
        let fz_d = diff_coeff * fz_dn[last] * (uc - u_dn[last]);
        s_row[last] = uc + prev_fx + fz_u - fz_d;
    }
}

/// Applies one conservative finite-volume diffusion + upwind advection substep `h`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn apply_transport_substep<const USE_SIMD: bool>(
    grid: HabitatGrid,
    species: &[SpeciesConfig],
    habitat: &[HabitatCell],
    faces: &FaceConductances,
    densities: &mut [Vec<f64>],
    scratch: &mut Vec<f64>,
    h: f64,
    inv_dx2: f64,
) {
    let nx = grid.nx;
    let nz = grid.nz;

    for (sp_idx, sp) in species.iter().enumerate() {
        if sp.diffusion == 0.0 && sp.advection == 0.0 {
            continue;
        }
        let diff_coeff = sp.diffusion * inv_dx2 * h;
        let adv_coeff = sp.advection * inv_dx2 * h;
        let is_prey = sp.role == SpeciesRole::Prey;

        let field = &densities[sp_idx];
        let uniform_one = if is_prey {
            faces.prey_uniform_one
        } else {
            faces.pred_uniform_one
        };

        if adv_coeff == 0.0 && nx > 1 && nz > 1 && uniform_one {
            if USE_SIMD {
                step_diffusion_5pt(field, scratch, nx, nz, diff_coeff, Halo::CLAMP);
            } else {
                step_diffusion_5pt_scalar(field, scratch, nx, nz, diff_coeff, Halo::CLAMP);
            }
            core::mem::swap(&mut densities[sp_idx], scratch);
            continue;
        }

        let face_x = if is_prey {
            &faces.prey_x
        } else {
            &faces.pred_x
        };
        let face_z = if is_prey {
            &faces.prey_z
        } else {
            &faces.pred_z
        };

        if adv_coeff == 0.0 && nx > 1 && nz > 1 {
            apply_heterogeneous_diffusion::<USE_SIMD>(
                nx, nz, diff_coeff, field, face_x, face_z, scratch,
            );
            core::mem::swap(&mut densities[sp_idx], scratch);
            continue;
        }

        scratch.copy_from_slice(field);
        if nx > 1 {
            apply_axis_fluxes(
                nx,
                nz,
                nx - 1,
                1,
                field,
                habitat,
                face_x,
                diff_coeff,
                adv_coeff,
                scratch,
            );
        }
        if nz > 1 {
            apply_axis_fluxes(
                nx,
                nz - 1,
                nx,
                nx,
                field,
                habitat,
                face_z,
                diff_coeff,
                adv_coeff,
                scratch,
            );
        }
        core::mem::swap(&mut densities[sp_idx], scratch);
    }
}

#[allow(clippy::too_many_arguments)]
fn apply_axis_fluxes(
    nx: usize,
    rows: usize,
    cols: usize,
    step_b: usize,
    field: &[f64],
    habitat: &[HabitatCell],
    faces: &[f64],
    diff_coeff: f64,
    adv_coeff: f64,
    scratch: &mut [f64],
) {
    for iz in 0..rows {
        let row = iz * nx;
        let frow = iz * cols;
        for ix in 0..cols {
            let cond = faces[frow + ix];
            if cond == 0.0 {
                continue;
            }
            let a = row + ix;
            let b = a + step_b;
            let ua = field[a];
            let ub = field[b];
            let mut flux = diff_coeff * cond * (ua - ub);
            if adv_coeff != 0.0 {
                let dk = habitat[b].carrying_capacity - habitat[a].carrying_capacity;
                let adv_v = adv_coeff * cond * dk;
                flux += if adv_v >= 0.0 { adv_v * ua } else { adv_v * ub };
            }
            scratch[a] -= flux;
            scratch[b] += flux;
        }
    }
}

/// Applies seeded demographic noise proportional to `sqrt(u · dt)` with a
/// local extinction floor so sparse cells can go extinct and be recolonised.
pub(crate) fn apply_stochastic_substep(
    species: &[SpeciesConfig],
    habitat: &[HabitatCell],
    refuge: &[bool],
    densities: &mut [Vec<f64>],
    noise: f64,
    h: f64,
    rng: &mut Rng,
) {
    let scale = noise * sqrt(h);
    if scale <= 0.0 {
        return;
    }
    for (sp, field) in densities.iter_mut().enumerate() {
        let is_pred = species[sp].role != SpeciesRole::Prey;
        for (i, cell_u) in field.iter_mut().enumerate() {
            let u = *cell_u;
            if u <= 0.0 || habitat[i].is_barrier() {
                continue;
            }
            if is_pred && refuge[i] {
                *cell_u = 0.0;
                continue;
            }
            let next = u + scale * sqrt(u) * rng.normal();
            *cell_u = if next < STOCHASTIC_EXTINCTION_FLOOR {
                0.0
            } else {
                next
            };
        }
    }
}

/// Conservative 1D Thomas sweep solving `(I - alpha * L_axis) u_next = u` along
/// any strided grid axis using exact finite-volume face conductances.
#[allow(clippy::too_many_arguments)]
pub(super) fn adi_sweep_strided(
    lines: usize,
    len: usize,
    line_stride: usize,
    elem_stride: usize,
    f_line_stride: usize,
    f_elem_stride: usize,
    alpha: f64,
    faces: &[f64],
    field: &mut [f64],
    c_prime: &mut [f64],
) {
    for l in 0..lines {
        let base = l * line_stride;
        let f_base = l * f_line_stride;
        let mut prev_c = 0.0_f64;
        let mut prev_u = 0.0_f64;
        let mut prev_l = 0.0_f64;
        for k in 0..len {
            let c_r = if k + 1 < len {
                alpha * faces[f_base + k * f_elem_stride]
            } else {
                0.0
            };
            let inv = 1.0 / (1.0 + prev_l + c_r + prev_l * prev_c);
            prev_c = -c_r * inv;
            c_prime[k] = prev_c;
            let idx = base + k * elem_stride;
            prev_u = (field[idx] + prev_l * prev_u) * inv;
            field[idx] = prev_u;
            prev_l = c_r;
        }
        let mut next_u = prev_u;
        for k in (0..(len - 1)).rev() {
            let idx = base + k * elem_stride;
            next_u = field[idx] - c_prime[k] * next_u;
            field[idx] = next_u;
        }
    }
}
