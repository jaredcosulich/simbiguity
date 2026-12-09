//! Precomputed, contiguous-pair SIMD XPBD batches for cloth stepping.
//!
//! Precomputing `wa`, `wb`, `alpha = compliance / h²`, and `denom` once per
//! `Cloth::step` removes redundant divisions and random `inv_mass` gathers from
//! all `substeps × iterations` passes while preserving bit-identity with
//! [`DistanceConstraint::project`]. Contiguous pairs (`a1 == a0 + 1` and
//! `b1 == b0 + 1`) use direct 2-lane [`F64x2::load`] / [`F64x2::store`] access.

use alloc::vec::Vec;

use simbiguity_math::F64x2;

use crate::xpbd::DistanceConstraint;

#[inline(always)]
fn clamp_tension_dl_x2(lam: F64x2, dl: F64x2, zero: F64x2) -> F64x2 {
    let sum = lam + dl;
    F64x2::select(sum.le(zero), sum, zero) - lam
}

#[derive(Debug, Clone, Copy)]
struct UniformRun {
    a: u32,
    b: u32,
    pairs: u32,
    lam_offset: u32,
    wa: f64,
    wb: f64,
    alpha: f64,
    denom: f64,
    rest: f64,
}

#[derive(Debug, Clone, Copy)]
struct ContigPair {
    a: u32,
    b: u32,
    wa: [f64; 2],
    wb: [f64; 2],
    alpha: [f64; 2],
    denom: [f64; 2],
    rest: [f64; 2],
}

#[derive(Debug, Clone, Copy)]
struct ScatterPair {
    a0: u32,
    a1: u32,
    b0: u32,
    b1: u32,
    wa: [f64; 2],
    wb: [f64; 2],
    alpha: [f64; 2],
    denom: [f64; 2],
    rest: [f64; 2],
}

#[derive(Debug, Clone, Copy)]
struct TailLink {
    a: u32,
    b: u32,
    wa: f64,
    wb: f64,
    alpha: f64,
    denom: f64,
    rest: f64,
}

#[derive(Debug, Clone, Default)]
struct PackedBatch {
    tension_only: bool,
    run_start: usize,
    run_end: usize,
    contig_start: usize,
    contig_end: usize,
    scatter_start: usize,
    scatter_end: usize,
    tail_start: usize,
    tail_end: usize,
}

/// Reusable per-step packed SIMD batch buffer owned by [`crate::cloth::Cloth`].
#[derive(Debug, Clone, Default)]
pub(crate) struct PackedStepScratch {
    batches: Vec<PackedBatch>,
    runs: Vec<UniformRun>,
    contig: Vec<ContigPair>,
    scatter: Vec<ScatterPair>,
    tail: Vec<TailLink>,
    lam_runs: Vec<f64>,
    lam_contig: Vec<f64>,
    lam_scatter: Vec<f64>,
    lam_tail: Vec<f64>,
    cached_key: (usize, u64, u64),
}

impl PackedStepScratch {
    /// Packs `constraints` and `ranges` for substep size `h` and `inv_mass`,
    /// skipping work when the key `(constraints.len(), h.to_bits(), inv_mass_version)`
    /// matches the previous step.
    pub(crate) fn prepare(
        &mut self,
        constraints: &[DistanceConstraint],
        ranges: &[(usize, usize)],
        inv_mass: &[f64],
        h: f64,
        inv_mass_version: u64,
    ) {
        let key = (constraints.len(), h.to_bits(), inv_mass_version);
        if self.cached_key == key && !self.batches.is_empty() {
            return;
        }
        self.cached_key = key;
        self.batches.clear();
        self.runs.clear();
        self.contig.clear();
        self.scatter.clear();
        self.tail.clear();

        let h2 = h * h;
        let mut run_lam_len = 0usize;
        for &(start, end) in ranges {
            if start >= end {
                continue;
            }
            self.pack_batch(&constraints[start..end], inv_mass, h2, &mut run_lam_len);
        }

        self.lam_runs.resize(run_lam_len, 0.0);
        self.lam_contig.resize(self.contig.len() * 2, 0.0);
        self.lam_scatter.resize(self.scatter.len() * 2, 0.0);
        self.lam_tail.resize(self.tail.len(), 0.0);
    }

    fn pack_batch(
        &mut self,
        slice: &[DistanceConstraint],
        inv_mass: &[f64],
        h2: f64,
        run_lam_len: &mut usize,
    ) {
        let tension_only = slice[0].kind.tension_only();
        let run_start = self.runs.len();
        let contig_start = self.contig.len();
        let scatter_start = self.scatter.len();
        let tail_start = self.tail.len();

        let mut i = 0;
        while i + 2 <= slice.len() {
            let (c0, c1) = (slice[i], slice[i + 1]);
            let (wa0, wa1) = (inv_mass[c0.a], inv_mass[c1.a]);
            let (wb0, wb1) = (inv_mass[c0.b], inv_mass[c1.b]);
            let (al0, al1) = (c0.compliance / h2, c1.compliance / h2);
            let (d0, d1) = (wa0 + wb0 + al0, wa1 + wb1 + al1);
            if d0 > 0.0 && d1 > 0.0 {
                let uniform = wa0.to_bits() == wa1.to_bits()
                    && wb0.to_bits() == wb1.to_bits()
                    && al0.to_bits() == al1.to_bits()
                    && d0.to_bits() == d1.to_bits()
                    && c0.rest.to_bits() == c1.rest.to_bits();
                if c1.a == c0.a + 1 && c1.b == c0.b + 1 {
                    if uniform && c0.a + 2 <= c0.b {
                        let extended = if let Some(prev) = self.runs[run_start..].last_mut() {
                            let step = prev.pairs * 2;
                            if c0.a as u32 == prev.a + step
                                && c0.b as u32 == prev.b + step
                                && prev.a + step + 2 <= prev.b
                                && prev.wa.to_bits() == wa0.to_bits()
                                && prev.wb.to_bits() == wb0.to_bits()
                                && prev.alpha.to_bits() == al0.to_bits()
                                && prev.denom.to_bits() == d0.to_bits()
                                && prev.rest.to_bits() == c0.rest.to_bits()
                            {
                                prev.pairs += 1;
                                *run_lam_len += 2;
                                true
                            } else {
                                false
                            }
                        } else {
                            false
                        };
                        if !extended {
                            let lam_offset = *run_lam_len as u32;
                            *run_lam_len += 2;
                            self.runs.push(UniformRun {
                                a: c0.a as u32,
                                b: c0.b as u32,
                                pairs: 1,
                                lam_offset,
                                wa: wa0,
                                wb: wb0,
                                alpha: al0,
                                denom: d0,
                                rest: c0.rest,
                            });
                        }
                    } else {
                        self.contig.push(ContigPair {
                            a: c0.a as u32,
                            b: c0.b as u32,
                            wa: [wa0, wa1],
                            wb: [wb0, wb1],
                            alpha: [al0, al1],
                            denom: [d0, d1],
                            rest: [c0.rest, c1.rest],
                        });
                    }
                } else {
                    self.scatter.push(ScatterPair {
                        a0: c0.a as u32,
                        a1: c1.a as u32,
                        b0: c0.b as u32,
                        b1: c1.b as u32,
                        wa: [wa0, wa1],
                        wb: [wb0, wb1],
                        alpha: [al0, al1],
                        denom: [d0, d1],
                        rest: [c0.rest, c1.rest],
                    });
                }
            } else {
                self.push_tail_if_active(c0, wa0, wb0, al0, d0);
                self.push_tail_if_active(c1, wa1, wb1, al1, d1);
            }
            i += 2;
        }
        if i < slice.len() {
            let c = slice[i];
            let (wa, wb) = (inv_mass[c.a], inv_mass[c.b]);
            let alpha = c.compliance / h2;
            self.push_tail_if_active(c, wa, wb, alpha, wa + wb + alpha);
        }

        self.batches.push(PackedBatch {
            tension_only,
            run_start,
            run_end: self.runs.len(),
            contig_start,
            contig_end: self.contig.len(),
            scatter_start,
            scatter_end: self.scatter.len(),
            tail_start,
            tail_end: self.tail.len(),
        });
    }

    fn push_tail_if_active(
        &mut self,
        c: DistanceConstraint,
        wa: f64,
        wb: f64,
        alpha: f64,
        denom: f64,
    ) {
        if denom > 0.0 {
            self.tail.push(TailLink {
                a: c.a as u32,
                b: c.b as u32,
                wa,
                wb,
                alpha,
                denom,
                rest: c.rest,
            });
        }
    }

    /// Zeros all accumulated XPBD multipliers at the start of a substep.
    #[inline]
    pub(crate) fn reset_lambdas(&mut self) {
        self.lam_runs.fill(0.0);
        self.lam_contig.fill(0.0);
        self.lam_scatter.fill(0.0);
        self.lam_tail.fill(0.0);
    }

    /// Runs one full pass over all packed batches against SoA `(px, py, pz)`.
    pub(crate) fn project_all(&mut self, px: &mut [f64], py: &mut [f64], pz: &mut [f64]) {
        for b in &self.batches {
            let rs = &self.runs[b.run_start..b.run_end];
            let cs = &self.contig[b.contig_start..b.contig_end];
            let lc = &mut self.lam_contig[b.contig_start * 2..b.contig_end * 2];
            let ss = &self.scatter[b.scatter_start..b.scatter_end];
            let ls = &mut self.lam_scatter[b.scatter_start * 2..b.scatter_end * 2];
            let ts = &self.tail[b.tail_start..b.tail_end];
            let lt = &mut self.lam_tail[b.tail_start..b.tail_end];
            project_runs(b.tension_only, rs, &mut self.lam_runs, px, py, pz);
            project_contig(b.tension_only, cs, lc, px, py, pz);
            project_scatter(b.tension_only, ss, ls, px, py, pz);
            project_tail(b.tension_only, ts, lt, px, py, pz);
        }
    }
}

fn project_runs(
    tension_only: bool,
    runs: &[UniformRun],
    lambdas: &mut [f64],
    px: &mut [f64],
    py: &mut [f64],
    pz: &mut [f64],
) {
    let zero = F64x2::splat(0.0);
    let one = F64x2::splat(1.0);
    let eps = F64x2::splat(1e-12);
    for r in runs {
        let a = r.a as usize;
        let b = r.b as usize;
        let len = (r.pairs as usize) * 2;
        let lam_off = r.lam_offset as usize;
        let wa_v = F64x2::splat(r.wa);
        let wb_v = F64x2::splat(r.wb);
        let alpha_v = F64x2::splat(r.alpha);
        let denom_v = F64x2::splat(r.denom);
        let rest_v = F64x2::splat(r.rest);

        let (lo_x, hi_x) = px.split_at_mut(b);
        let (lo_y, hi_y) = py.split_at_mut(b);
        let (lo_z, hi_z) = pz.split_at_mut(b);
        let ax_s = &mut lo_x[a..a + len];
        let ay_s = &mut lo_y[a..a + len];
        let az_s = &mut lo_z[a..a + len];
        let bx_s = &mut hi_x[..len];
        let by_s = &mut hi_y[..len];
        let bz_s = &mut hi_z[..len];
        let lam_s = &mut lambdas[lam_off..lam_off + len];

        let mut k = 0;
        while k < len {
            let ax = F64x2::new(ax_s[k], ax_s[k + 1]);
            let ay = F64x2::new(ay_s[k], ay_s[k + 1]);
            let az = F64x2::new(az_s[k], az_s[k + 1]);
            let bx = F64x2::new(bx_s[k], bx_s[k + 1]);
            let by = F64x2::new(by_s[k], by_s[k + 1]);
            let bz = F64x2::new(bz_s[k], bz_s[k + 1]);
            let dx = ax - bx;
            let dy = ay - by;
            let dz = az - bz;
            let dist = (((zero + dx * dx) + dy * dy) + dz * dz).sqrt();
            let active = dist.gt(eps);
            if active.all() {
                let inv_len = one / dist;
                let lam = F64x2::new(lam_s[k], lam_s[k + 1]);
                let mut dl = (-(dist - rest_v) - alpha_v * lam) / denom_v;
                if tension_only {
                    dl = clamp_tension_dl_x2(lam, dl, zero);
                }
                let [nl0, nl1] = (lam + dl).to_array();
                lam_s[k] = nl0;
                lam_s[k + 1] = nl1;
                let sa = wa_v * dl;
                let sb = wb_v * dl;
                let nx = dx * inv_len;
                let ny = dy * inv_len;
                let nz = dz * inv_len;
                let [nax0, nax1] = (ax + nx * sa).to_array();
                let [nay0, nay1] = (ay + ny * sa).to_array();
                let [naz0, naz1] = (az + nz * sa).to_array();
                let [nbx0, nbx1] = (bx - nx * sb).to_array();
                let [nby0, nby1] = (by - ny * sb).to_array();
                let [nbz0, nbz1] = (bz - nz * sb).to_array();
                ax_s[k] = nax0;
                ax_s[k + 1] = nax1;
                ay_s[k] = nay0;
                ay_s[k + 1] = nay1;
                az_s[k] = naz0;
                az_s[k + 1] = naz1;
                bx_s[k] = nbx0;
                bx_s[k + 1] = nbx1;
                by_s[k] = nby0;
                by_s[k + 1] = nby1;
                bz_s[k] = nbz0;
                bz_s[k + 1] = nbz1;
            } else if active.any() {
                for lane in 0..2 {
                    let kk = k + lane;
                    project_one_vals(
                        tension_only,
                        &mut ax_s[kk],
                        &mut ay_s[kk],
                        &mut az_s[kk],
                        &mut bx_s[kk],
                        &mut by_s[kk],
                        &mut bz_s[kk],
                        r.wa,
                        r.wb,
                        r.alpha,
                        r.denom,
                        r.rest,
                        &mut lam_s[kk],
                    );
                }
            }
            k += 2;
        }
    }
}

#[allow(clippy::too_many_arguments)]
#[inline(always)]
fn solve_pair_deltas(
    tension_only: bool,
    dx: F64x2,
    dy: F64x2,
    dz: F64x2,
    wa: [f64; 2],
    wb: [f64; 2],
    alpha: [f64; 2],
    denom: [f64; 2],
    rest: [f64; 2],
    lam_slot: &mut [f64],
) -> (bool, bool, [F64x2; 6]) {
    let zero = F64x2::splat(0.0);
    let one = F64x2::splat(1.0);
    let eps = F64x2::splat(1e-12);
    let len = (((zero + dx * dx) + dy * dy) + dz * dz).sqrt();
    let active = len.gt(eps);
    if !active.all() {
        return (false, active.any(), [zero; 6]);
    }
    let inv_len = one / len;
    let lam = F64x2::load(lam_slot);
    let mut dl = (-(len - F64x2::from_array(rest)) - F64x2::from_array(alpha) * lam)
        / F64x2::from_array(denom);
    if tension_only {
        dl = clamp_tension_dl_x2(lam, dl, zero);
    }
    (lam + dl).store(lam_slot);
    let sa = F64x2::from_array(wa) * dl;
    let sb = F64x2::from_array(wb) * dl;
    let nx = dx * inv_len;
    let ny = dy * inv_len;
    let nz = dz * inv_len;
    (
        true,
        true,
        [nx * sa, ny * sa, nz * sa, nx * sb, ny * sb, nz * sb],
    )
}

fn project_contig(
    tension_only: bool,
    pairs: &[ContigPair],
    lambdas: &mut [f64],
    px: &mut [f64],
    py: &mut [f64],
    pz: &mut [f64],
) {
    for (p, lam_slot) in pairs.iter().zip(lambdas.chunks_exact_mut(2)) {
        let a = p.a as usize;
        let b = p.b as usize;
        let ax = F64x2::load(&px[a..]);
        let ay = F64x2::load(&py[a..]);
        let az = F64x2::load(&pz[a..]);
        let bx = F64x2::load(&px[b..]);
        let by = F64x2::load(&py[b..]);
        let bz = F64x2::load(&pz[b..]);
        let (all, any, d) = solve_pair_deltas(
            tension_only,
            ax - bx,
            ay - by,
            az - bz,
            p.wa,
            p.wb,
            p.alpha,
            p.denom,
            p.rest,
            lam_slot,
        );
        if all {
            (ax + d[0]).store(&mut px[a..a + 2]);
            (ay + d[1]).store(&mut py[a..a + 2]);
            (az + d[2]).store(&mut pz[a..a + 2]);
            (bx - d[3]).store(&mut px[b..b + 2]);
            (by - d[4]).store(&mut py[b..b + 2]);
            (bz - d[5]).store(&mut pz[b..b + 2]);
        } else if any {
            project_one_packed(
                tension_only,
                a,
                b,
                p.wa[0],
                p.wb[0],
                p.alpha[0],
                p.denom[0],
                p.rest[0],
                &mut lam_slot[0],
                px,
                py,
                pz,
            );
            project_one_packed(
                tension_only,
                a + 1,
                b + 1,
                p.wa[1],
                p.wb[1],
                p.alpha[1],
                p.denom[1],
                p.rest[1],
                &mut lam_slot[1],
                px,
                py,
                pz,
            );
        }
    }
}

fn project_scatter(
    tension_only: bool,
    pairs: &[ScatterPair],
    lambdas: &mut [f64],
    px: &mut [f64],
    py: &mut [f64],
    pz: &mut [f64],
) {
    for (p, lam_slot) in pairs.iter().zip(lambdas.chunks_exact_mut(2)) {
        let (a0, a1) = (p.a0 as usize, p.a1 as usize);
        let (b0, b1) = (p.b0 as usize, p.b1 as usize);
        let ax = F64x2::new(px[a0], px[a1]);
        let ay = F64x2::new(py[a0], py[a1]);
        let az = F64x2::new(pz[a0], pz[a1]);
        let bx = F64x2::new(px[b0], px[b1]);
        let by = F64x2::new(py[b0], py[b1]);
        let bz = F64x2::new(pz[b0], pz[b1]);
        let (all, any, d) = solve_pair_deltas(
            tension_only,
            ax - bx,
            ay - by,
            az - bz,
            p.wa,
            p.wb,
            p.alpha,
            p.denom,
            p.rest,
            lam_slot,
        );
        if all {
            let [nax0, nax1] = (ax + d[0]).to_array();
            let [nay0, nay1] = (ay + d[1]).to_array();
            let [naz0, naz1] = (az + d[2]).to_array();
            let [nbx0, nbx1] = (bx - d[3]).to_array();
            let [nby0, nby1] = (by - d[4]).to_array();
            let [nbz0, nbz1] = (bz - d[5]).to_array();
            px[a0] = nax0;
            px[a1] = nax1;
            py[a0] = nay0;
            py[a1] = nay1;
            pz[a0] = naz0;
            pz[a1] = naz1;
            px[b0] = nbx0;
            px[b1] = nbx1;
            py[b0] = nby0;
            py[b1] = nby1;
            pz[b0] = nbz0;
            pz[b1] = nbz1;
        } else if any {
            project_one_packed(
                tension_only,
                a0,
                b0,
                p.wa[0],
                p.wb[0],
                p.alpha[0],
                p.denom[0],
                p.rest[0],
                &mut lam_slot[0],
                px,
                py,
                pz,
            );
            project_one_packed(
                tension_only,
                a1,
                b1,
                p.wa[1],
                p.wb[1],
                p.alpha[1],
                p.denom[1],
                p.rest[1],
                &mut lam_slot[1],
                px,
                py,
                pz,
            );
        }
    }
}

fn project_tail(
    tension_only: bool,
    links: &[TailLink],
    lambdas: &mut [f64],
    px: &mut [f64],
    py: &mut [f64],
    pz: &mut [f64],
) {
    for (link, lam) in links.iter().zip(lambdas.iter_mut()) {
        project_one_packed(
            tension_only,
            link.a as usize,
            link.b as usize,
            link.wa,
            link.wb,
            link.alpha,
            link.denom,
            link.rest,
            lam,
            px,
            py,
            pz,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn project_one_vals(
    tension_only: bool,
    ax: &mut f64,
    ay: &mut f64,
    az: &mut f64,
    bx: &mut f64,
    by: &mut f64,
    bz: &mut f64,
    wa: f64,
    wb: f64,
    alpha: f64,
    denom: f64,
    rest: f64,
    lambda: &mut f64,
) {
    let dx = *ax - *bx;
    let dy = *ay - *by;
    let dz = *az - *bz;
    let len = simbiguity_math::float::sqrt(((0.0 + dx * dx) + dy * dy) + dz * dz);
    if len <= 1e-12 {
        return;
    }
    let inv = 1.0 / len;
    let (nx, ny, nz) = (dx * inv, dy * inv, dz * inv);
    let mut dl = (-(len - rest) - alpha * *lambda) / denom;
    if tension_only {
        dl = (*lambda + dl).min(0.0) - *lambda;
    }
    *lambda += dl;
    let sa = wa * dl;
    let sb = wb * dl;
    *ax += nx * sa;
    *ay += ny * sa;
    *az += nz * sa;
    *bx -= nx * sb;
    *by -= ny * sb;
    *bz -= nz * sb;
}

#[allow(clippy::too_many_arguments)]
fn project_one_packed(
    tension_only: bool,
    a: usize,
    b: usize,
    wa: f64,
    wb: f64,
    alpha: f64,
    denom: f64,
    rest: f64,
    lambda: &mut f64,
    px: &mut [f64],
    py: &mut [f64],
    pz: &mut [f64],
) {
    let (mut ax, mut ay, mut az) = (px[a], py[a], pz[a]);
    let (mut bx, mut by, mut bz) = (px[b], py[b], pz[b]);
    project_one_vals(
        tension_only,
        &mut ax,
        &mut ay,
        &mut az,
        &mut bx,
        &mut by,
        &mut bz,
        wa,
        wb,
        alpha,
        denom,
        rest,
        lambda,
    );
    px[a] = ax;
    py[a] = ay;
    pz[a] = az;
    px[b] = bx;
    py[b] = by;
    pz[b] = bz;
}

#[cfg(test)]
mod tests {
    use alloc::vec;
    use simbiguity_math::Vec3;

    use crate::cloth::{Cloth, ClothMaterial};
    use crate::xpbd_grid::build_grid_batches;

    /// Every batch produced by `build_grid_batches` is strictly vertex-disjoint
    /// and kind-uniform, so projecting pairs in parallel is exact.
    #[test]
    fn grid_batches_are_disjoint_and_kind_uniform() {
        let c = Cloth::grid(
            Vec3::new(0.0, 2.0, 0.0),
            Vec3::new(1.0, 0.0, 0.0),
            Vec3::new(0.0, 0.0, 1.0),
            8,
            8,
            1.0,
            ClothMaterial::default(),
        )
        .unwrap();
        let batches = build_grid_batches(&c.positions, 8, 8, ClothMaterial::default()).unwrap();
        assert_eq!(batches.constraints.len(), c.constraints.len());
        for &(start, end) in &batches.ranges {
            let slice = &batches.constraints[start..end];
            let kind = slice[0].kind.tension_only();
            let mut seen = vec![false; c.positions.len()];
            for link in slice {
                assert_eq!(link.kind.tension_only(), kind);
                assert!(!seen[link.a], "duplicate vertex {} in batch", link.a);
                assert!(!seen[link.b], "duplicate vertex {} in batch", link.b);
                seen[link.a] = true;
                seen[link.b] = true;
            }
        }
    }

    /// Packed contiguous-pair SIMD cloth stepping matches `step_scalar`
    /// bit-for-bit across pinned and unpinned frames.
    #[test]
    fn packed_simd_step_matches_scalar_bit_for_bit() {
        let mut a = Cloth::grid(
            Vec3::new(0.0, 2.0, 0.0),
            Vec3::new(1.5, 0.0, 0.0),
            Vec3::new(0.0, 0.0, 1.5),
            12,
            12,
            1.0,
            ClothMaterial::default(),
        )
        .unwrap();
        a.pin(0).unwrap();
        a.pin(12).unwrap();
        let mut b = a.clone();
        let g = Vec3::new(0.0, -9.81, 0.0);
        for _ in 0..10 {
            a.step(1.0 / 60.0, g).unwrap();
            b.step_scalar(1.0 / 60.0, g).unwrap();
        }
        a.unpin(12).unwrap();
        b.unpin(12).unwrap();
        for _ in 0..5 {
            a.step(1.0 / 60.0, g).unwrap();
            b.step_scalar(1.0 / 60.0, g).unwrap();
        }
        for (pa, pb) in a.positions.iter().zip(&b.positions) {
            assert_eq!(pa.x.to_bits(), pb.x.to_bits());
            assert_eq!(pa.y.to_bits(), pb.y.to_bits());
            assert_eq!(pa.z.to_bits(), pb.z.to_bits());
        }
    }
}
