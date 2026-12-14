//! Fourth-order Runge–Kutta (RK4) integration and simplex clamping for
//! Daisyworld area dynamics.

use alloc::vec::Vec;

use simbiguity_math::float::clamp_f64;

use super::growth_rate;
use super::params::{
    local_temp_k, planet_temp_fourth, DaisySpecies, DaisyworldParams, ZERO_CELSIUS,
};

/// Maximum internal RK4 substep size for Daisyworld integration.
const MAX_SUBSTEP_DT: f64 = 0.05;

/// Inline stack scratch capacity so classic 2-species (and up to 8-colour)
/// Daisyworld planets step with zero heap allocations.
const STACK_SPECIES_CAP: usize = 8;

/// Clamps species coverages in-place to non-negative finite values whose sum
/// does not exceed `max_sum`.
pub(crate) fn clamp_species_simplex(species: &mut [DaisySpecies], max_sum: f64) {
    let mut sum = 0.0;
    for s in species.iter_mut() {
        if !s.coverage.is_finite() || s.coverage < 0.0 {
            s.coverage = 0.0;
        }
        sum += s.coverage;
    }
    if sum > max_sum && sum > 0.0 {
        let scale = max_sum / sum;
        for s in species.iter_mut() {
            s.coverage *= scale;
        }
    }
}

fn clamp_slice_simplex(cov: &mut [f64], max_sum: f64) {
    let mut sum = 0.0;
    for c in cov.iter_mut() {
        if !c.is_finite() || *c < 0.0 {
            *c = 0.0;
        }
        sum += *c;
    }
    if sum > max_sum && sum > 0.0 {
        let scale = max_sum / sum;
        for c in cov.iter_mut() {
            *c *= scale;
        }
    }
}

fn derivatives(
    p: &DaisyworldParams,
    luminosity: f64,
    species: &[DaisySpecies],
    cov: &[f64],
    out: &mut [f64],
) {
    let mut total = 0.0;
    for &c in cov {
        total += c;
    }
    let fertile_bare = (p.fertile_fraction - total).max(0.0);
    let mut ap = (1.0 - total).max(0.0) * p.ground_albedo;
    for (&c, s) in cov.iter().zip(species) {
        ap += c * s.albedo;
    }
    ap = clamp_f64(ap, 0.0, 1.0);

    let te4 = planet_temp_fourth(p, luminosity, ap);
    for ((o, &c), s) in out.iter_mut().zip(cov).zip(species) {
        let ti_c = local_temp_k(te4, p.insulation, ap, s.albedo) - ZERO_CELSIUS;
        let beta = growth_rate(ti_c, p.optimum_temp_c, p.tolerance_half_width_c);
        *o = c * (fertile_bare * beta - p.death_rate);
    }

    if p.mutation_rate > 0.0 && cov.len() >= 2 {
        let mut prev: Option<f64> = None;
        let mut iter = cov.iter().copied().peekable();
        for o in out.iter_mut() {
            let Some(cur) = iter.next() else {
                break;
            };
            let mut flux = 0.0;
            if let Some(l) = prev {
                flux += l - cur;
            }
            if let Some(&r) = iter.peek() {
                flux += r - cur;
            }
            *o += p.mutation_rate * flux;
            prev = Some(cur);
        }
    }
}

struct Rk4Scratch<'a> {
    cov: &'a mut [f64],
    k1: &'a mut [f64],
    k2: &'a mut [f64],
    k3: &'a mut [f64],
    k4: &'a mut [f64],
    tmp: &'a mut [f64],
}

fn rk4_substep(
    p: &DaisyworldParams,
    lum: f64,
    h: f64,
    species: &[DaisySpecies],
    buf: &mut Rk4Scratch<'_>,
) {
    derivatives(p, lum, species, buf.cov, buf.k1);

    for ((t, &c), &k) in buf.tmp.iter_mut().zip(buf.cov.iter()).zip(buf.k1.iter()) {
        *t = (c + 0.5 * h * k).max(0.0);
    }
    clamp_slice_simplex(buf.tmp, p.fertile_fraction);
    derivatives(p, lum, species, buf.tmp, buf.k2);

    for ((t, &c), &k) in buf.tmp.iter_mut().zip(buf.cov.iter()).zip(buf.k2.iter()) {
        *t = (c + 0.5 * h * k).max(0.0);
    }
    clamp_slice_simplex(buf.tmp, p.fertile_fraction);
    derivatives(p, lum, species, buf.tmp, buf.k3);

    for ((t, &c), &k) in buf.tmp.iter_mut().zip(buf.cov.iter()).zip(buf.k3.iter()) {
        *t = (c + h * k).max(0.0);
    }
    clamp_slice_simplex(buf.tmp, p.fertile_fraction);
    derivatives(p, lum, species, buf.tmp, buf.k4);

    for ((((c, &d1), &d2), &d3), &d4) in buf
        .cov
        .iter_mut()
        .zip(buf.k1.iter())
        .zip(buf.k2.iter())
        .zip(buf.k3.iter())
        .zip(buf.k4.iter())
    {
        let next = *c + (h / 6.0) * (d1 + 2.0 * d2 + 2.0 * d3 + d4);
        *c = if next.is_finite() && next > 0.0 {
            next
        } else {
            0.0
        };
    }
    clamp_slice_simplex(buf.cov, p.fertile_fraction);
}

/// Integrates `species` coverages forward by `dt > 0` using fixed-substep RK4.
pub(crate) fn integrate_rk4(p: &DaisyworldParams, lum: f64, dt: f64, species: &mut [DaisySpecies]) {
    let n = species.len();
    if n == 0 || dt <= 0.0 {
        return;
    }
    let substeps = ((dt / MAX_SUBSTEP_DT) as usize).saturating_add(1);
    let h = dt / (substeps as f64);

    if n <= STACK_SPECIES_CAP {
        let mut cov = [0.0; STACK_SPECIES_CAP];
        let mut k1 = [0.0; STACK_SPECIES_CAP];
        let mut k2 = [0.0; STACK_SPECIES_CAP];
        let mut k3 = [0.0; STACK_SPECIES_CAP];
        let mut k4 = [0.0; STACK_SPECIES_CAP];
        let mut tmp = [0.0; STACK_SPECIES_CAP];
        for (dst, s) in cov.iter_mut().zip(species.iter()) {
            *dst = s.coverage;
        }
        let mut buf = Rk4Scratch {
            cov: cov.get_mut(..n).unwrap_or(&mut []),
            k1: k1.get_mut(..n).unwrap_or(&mut []),
            k2: k2.get_mut(..n).unwrap_or(&mut []),
            k3: k3.get_mut(..n).unwrap_or(&mut []),
            k4: k4.get_mut(..n).unwrap_or(&mut []),
            tmp: tmp.get_mut(..n).unwrap_or(&mut []),
        };
        for _ in 0..substeps {
            rk4_substep(p, lum, h, species, &mut buf);
        }
        for (s, &c) in species.iter_mut().zip(buf.cov.iter()) {
            s.coverage = c;
        }
        return;
    }

    let mut scratch = Vec::with_capacity(n * 6);
    for s in species.iter() {
        scratch.push(s.coverage);
    }
    scratch.resize(n * 6, 0.0);
    let mut chunks = scratch.chunks_exact_mut(n);
    if let (Some(cov), Some(k1), Some(k2), Some(k3), Some(k4), Some(tmp)) = (
        chunks.next(),
        chunks.next(),
        chunks.next(),
        chunks.next(),
        chunks.next(),
        chunks.next(),
    ) {
        let mut buf = Rk4Scratch {
            cov,
            k1,
            k2,
            k3,
            k4,
            tmp,
        };
        for _ in 0..substeps {
            rk4_substep(p, lum, h, species, &mut buf);
        }
        for (s, &c) in species.iter_mut().zip(buf.cov.iter()) {
            s.coverage = c;
        }
    }
}
