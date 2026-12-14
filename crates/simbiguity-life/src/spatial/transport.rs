//! Conservative finite-volume diffusion, habitat-gradient upwind advection,
//! and seeded demographic noise.

use alloc::vec::Vec;

use simbiguity_core::Rng;
use simbiguity_math::float::sqrt;

use super::dynamics::{SpeciesConfig, SpeciesRole};
use super::habitat::{face_conductance, HabitatCell, HabitatGrid};

/// Local demographic extinction floor when stochastic demographic noise is active.
const STOCHASTIC_EXTINCTION_FLOOR: f64 = 1e-4;

/// Precomputed interior face conductances for prey and predators across the grid.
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

/// Applies one conservative finite-volume diffusion + upwind advection substep `h`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn apply_transport_substep(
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
        #[cfg(not(target_arch = "wasm32"))]
        {
            let uniform_one = if is_prey {
                faces.prey_uniform_one
            } else {
                faces.pred_uniform_one
            };

            if adv_coeff == 0.0 && nx > 1 && nz > 1 && uniform_one {
                // Fast uniform-conductance 5-point Neumann Laplacian: avoids reading
                // 1 MB of all-1.0 face arrays and swaps `scratch` in O(1) (zero memcpy).
                let x_last = nx - 1;
                for iz in 0..nz {
                    let row = iz * nx;
                    let u_row = &field[row..(row + nx)];
                    let s_row = &mut scratch[row..(row + nx)];
                    if iz > 0 && iz + 1 < nz {
                        let u_up = &field[(row - nx)..row];
                        let u_dn = &field[(row + nx)..(row + 2 * nx)];
                        s_row[0] =
                            u_row[0] + diff_coeff * (u_row[1] + u_up[0] + u_dn[0] - 3.0 * u_row[0]);
                        for ix in 1..x_last {
                            let uc = u_row[ix];
                            s_row[ix] = uc
                                + diff_coeff
                                    * (u_row[ix - 1] + u_row[ix + 1] + u_up[ix] + u_dn[ix]
                                        - 4.0 * uc);
                        }
                        s_row[x_last] = u_row[x_last]
                            + diff_coeff
                                * (u_row[x_last - 1] + u_up[x_last] + u_dn[x_last]
                                    - 3.0 * u_row[x_last]);
                    } else {
                        let u_adj = if iz == 0 {
                            &field[(row + nx)..(row + 2 * nx)]
                        } else {
                            &field[(row - nx)..row]
                        };
                        s_row[0] = u_row[0] + diff_coeff * (u_row[1] + u_adj[0] - 2.0 * u_row[0]);
                        for ix in 1..x_last {
                            let uc = u_row[ix];
                            s_row[ix] = uc
                                + diff_coeff
                                    * (u_row[ix - 1] + u_row[ix + 1] + u_adj[ix] - 3.0 * uc);
                        }
                        s_row[x_last] = u_row[x_last]
                            + diff_coeff
                                * (u_row[x_last - 1] + u_adj[x_last] - 2.0 * u_row[x_last]);
                    }
                }
                core::mem::swap(&mut densities[sp_idx], scratch);
                continue;
            }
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

        #[cfg(not(target_arch = "wasm32"))]
        if adv_coeff == 0.0 && nx > 1 && nz > 1 {
            // Single-pass conservative 5-point diffusion stencil: eliminates the
            // initial `scratch.copy_from_slice(field)` and the X-axis store-forwarding
            // hazard while keeping telescoping face fluxes bit-identical.
            let x_cols = nx - 1;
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

                let mut prev_fx = 0.0_f64;
                if has_u && has_d {
                    for ix in 0..x_cols {
                        let uc = u_row[ix];
                        let fx = diff_coeff * fx_row[ix] * (uc - u_row[ix + 1]);
                        let fz_u = diff_coeff * fz_up[ix] * (u_up[ix] - uc);
                        let fz_d = diff_coeff * fz_dn[ix] * (uc - u_dn[ix]);
                        s_row[ix] = uc + prev_fx - fx + fz_u - fz_d;
                        prev_fx = fx;
                    }
                    let last = x_cols;
                    let uc = u_row[last];
                    let fz_u = diff_coeff * fz_up[last] * (u_up[last] - uc);
                    let fz_d = diff_coeff * fz_dn[last] * (uc - u_dn[last]);
                    s_row[last] = uc + prev_fx + fz_u - fz_d;
                } else {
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
            }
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
    if adv_coeff == 0.0 {
        for iz in 0..rows {
            let row = iz * nx;
            let f_slice = &faces[iz * cols..iz * cols + cols];
            let fa = &field[row..row + cols];
            let fb = &field[row + step_b..row + step_b + cols];
            if step_b == 1 {
                let s_row = &mut scratch[row..row + cols + 1];
                for ix in 0..cols {
                    let flux = diff_coeff * f_slice[ix] * (fa[ix] - fb[ix]);
                    s_row[ix] -= flux;
                    s_row[ix + 1] += flux;
                }
            } else {
                let (head, tail) = scratch[row..row + step_b + cols].split_at_mut(step_b);
                let sa = &mut head[..cols];
                let sb = &mut tail[..cols];
                for ix in 0..cols {
                    let flux = diff_coeff * f_slice[ix] * (fa[ix] - fb[ix]);
                    sa[ix] -= flux;
                    sb[ix] += flux;
                }
            }
        }
        return;
    }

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
            let dk = habitat[b].carrying_capacity - habitat[a].carrying_capacity;
            let adv_v = adv_coeff * cond * dk;
            flux += if adv_v >= 0.0 { adv_v * ua } else { adv_v * ub };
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
