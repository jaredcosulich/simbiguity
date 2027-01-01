//! Bit-identical three-stage parallel step driver for [`crate::OceanCascades`].

use alloc::boxed::Box;
use alloc::vec;
use alloc::vec::Vec;

use simbiguity_core::parallel::{
    parallel_for_chunks_mut, parallel_for_chunks_pair_mut, Chunks, Executor,
};
use simbiguity_math::FftPlan;

use crate::ocean::{Ocean, ParallelStepPlan, SurfaceFinalizeBand};
use crate::ocean_band_f64::{split_dense_spectrum_bands, transform_row_pair, SpectrumRowBand};
use crate::ocean_phasor_f64::{
    fill_packed_spectra_f64, rotate_and_fill_packed_spectra_f64, SpectrumTablesF64,
};

/// Stack scratch capacity for per-thread 1D row IFFTs (avoids heap allocations
/// for standard `N <= 512` grids).
const ROW_SCRATCH_STACK: usize = 512;

/// Padding (`8` `f64`s = 64 bytes = 1 cache line) between `sr` and `si` inside
/// each per-FFT column scratch buffer to prevent 16 KB L1d cache-set aliasing.
pub(crate) const SCRATCH_PAIR_PAD: usize = 8;

enum Stage1Job<'a> {
    DenseBand(Box<SpectrumRowBand<'a>>),
    SparseCascade {
        ocean: &'a mut Ocean,
        max_z: usize,
        fused_renorm: Option<bool>,
    },
}

/// Steps all three `f64` cascades concurrently across `exec` in three
/// bit-identical stages:
/// 1. Fused spectrum fill + L1-hot 1D row IFFTs (splitting dense cascades into
///    4 row bands so all worker threads share the work).
/// 2. Banded column-strip 2D inverse FFTs across up to 6 independent grids.
/// 3. Surface normal and Jacobian whitecap foam finalisation across up to 8
///    row bands per stepped cascade (24 balanced jobs).
pub(crate) fn step_parallel_cascades(
    exec: &dyn Executor,
    cascades: &mut [Ocean; 3],
    plan: &FftPlan,
    parallel_scratch: &mut [Vec<f64>; 6],
    t: f64,
) {
    let n = cascades[0].params().resolution;
    let work_units = 3 * n * n * 4;

    let plans = [
        cascades[0].begin_parallel_step(t),
        cascades[1].begin_parallel_step(t),
        cascades[2].begin_parallel_step(t),
    ];
    if plans.iter().all(|p| matches!(p, ParallelStepPlan::Skipped)) {
        return;
    }

    parallel_prepare_and_row_ffts(exec, cascades, &plans, plan, n, work_units);
    parallel_run_column_ffts(exec, cascades, &plans, plan, parallel_scratch, work_units);
    parallel_finalize_surfaces(exec, cascades, &plans, work_units);
}

fn parallel_prepare_and_row_ffts(
    exec: &dyn Executor,
    cascades: &mut [Ocean; 3],
    plans: &[ParallelStepPlan; 3],
    plan: &FftPlan,
    n: usize,
    work_units: usize,
) {
    let half = n / 2;
    let [c0, c1, c2] = cascades;
    let mut jobs: Vec<Stage1Job<'_>> = Vec::with_capacity(12);
    // Schedule the densest fine-detail cascade (`c2`) first so worker threads
    // saturate immediately and finish balanced with sparse `c1` / `c0`.
    for (step_plan, c) in [(plans[2], c2), (plans[1], c1), (plans[0], c0)] {
        if let ParallelStepPlan::Active {
            max_z,
            fused_renorm,
        } = step_plan
        {
            if n >= 8 && max_z >= half {
                let [b0, b1, b2, b3] = split_dense_spectrum_bands(c, fused_renorm);
                jobs.push(Stage1Job::DenseBand(Box::new(b0)));
                jobs.push(Stage1Job::DenseBand(Box::new(b1)));
                jobs.push(Stage1Job::DenseBand(Box::new(b2)));
                jobs.push(Stage1Job::DenseBand(Box::new(b3)));
            } else {
                jobs.push(Stage1Job::SparseCascade {
                    ocean: c,
                    max_z,
                    fused_renorm,
                });
            }
        }
    }
    let job_count = jobs.len();
    if job_count == 0 {
        return;
    }
    let chunks = Chunks::new(job_count, job_count);
    parallel_for_chunks_mut(exec, &mut jobs, &chunks, 1, work_units, |_, _, slice| {
        if n <= ROW_SCRATCH_STACK {
            let mut sr = [0.0_f64; ROW_SCRATCH_STACK];
            let mut si = [0.0_f64; ROW_SCRATCH_STACK];
            run_stage1_slice(slice, plan, &mut sr[..n], &mut si[..n]);
        } else {
            let mut sr = vec![0.0_f64; n];
            let mut si = vec![0.0_f64; n];
            run_stage1_slice(slice, plan, &mut sr, &mut si);
        }
    });
}

fn run_stage1_slice(slice: &mut [Stage1Job<'_>], plan: &FftPlan, sr: &mut [f64], si: &mut [f64]) {
    for job in slice.iter_mut() {
        match job {
            Stage1Job::DenseBand(band) => band.run(plan, sr, si),
            Stage1Job::SparseCascade {
                ocean,
                max_z,
                fused_renorm,
            } => run_sparse_cascade_rows(ocean, *max_z, *fused_renorm, plan, sr, si),
        }
    }
}

fn run_sparse_cascade_rows(
    ocean: &mut Ocean,
    max_z: usize,
    fused_renorm: Option<bool>,
    plan: &FftPlan,
    sr: &mut [f64],
    si: &mut [f64],
) {
    let n = ocean.params.resolution;
    let no_chop = ocean.params.choppiness == 0.0;
    let tbl = SpectrumTablesF64 {
        h0_re: &ocean.h0_re,
        h0_im: &ocean.h0_im,
        h0c_re: &ocean.h0c_re,
        h0c_im: &ocean.h0c_im,
        omega: &ocean.omega,
        chop_kx: &ocean.chop_kx,
        chop_kz: &ocean.chop_kz,
    };
    if let Some(renorm) = fused_renorm {
        rotate_and_fill_packed_spectra_f64(
            n,
            max_z,
            no_chop,
            renorm,
            &tbl,
            &mut ocean.phasors,
            &mut ocean.buf_a_re,
            &mut ocean.buf_a_im,
            &mut ocean.buf_b_re,
            &mut ocean.buf_b_im,
        );
    } else {
        fill_packed_spectra_f64(
            n,
            max_z,
            no_chop,
            &tbl,
            &ocean.phasors.c,
            &ocean.phasors.s,
            &mut ocean.buf_a_re,
            &mut ocean.buf_a_im,
            &mut ocean.buf_b_re,
            &mut ocean.buf_b_im,
        );
    }

    let half = n / 2;
    let row_end = if max_z >= half { n } else { max_z + 1 };
    for row in 0..row_end {
        transform_row_pair(
            plan,
            no_chop,
            &mut ocean.buf_a_re[row * n..(row + 1) * n],
            &mut ocean.buf_a_im[row * n..(row + 1) * n],
            &mut ocean.buf_b_re[row * n..(row + 1) * n],
            &mut ocean.buf_b_im[row * n..(row + 1) * n],
            sr,
            si,
        );
    }
    if max_z < half {
        for row in (n - max_z)..n {
            transform_row_pair(
                plan,
                no_chop,
                &mut ocean.buf_a_re[row * n..(row + 1) * n],
                &mut ocean.buf_a_im[row * n..(row + 1) * n],
                &mut ocean.buf_b_re[row * n..(row + 1) * n],
                &mut ocean.buf_b_im[row * n..(row + 1) * n],
                sr,
                si,
            );
        }
    }
}

fn parallel_run_column_ffts(
    exec: &dyn Executor,
    cascades: &mut [Ocean; 3],
    plans: &[ParallelStepPlan; 3],
    plan: &FftPlan,
    parallel_scratch: &mut [Vec<f64>; 6],
    work_units: usize,
) {
    let [c0, c1, c2] = cascades;
    let mut fft_jobs: Vec<(&mut [f64], &mut [f64], usize)> = Vec::with_capacity(6);
    for (step_plan, c) in [(plans[2], c2), (plans[1], c1), (plans[0], c0)] {
        if let ParallelStepPlan::Active { max_z, .. } = step_plan {
            let no_chop = c.params().choppiness == 0.0;
            let (a_re, a_im, b_re, b_im) = c.fft_buffers_mut();
            if no_chop {
                fft_jobs.push((a_re, b_im, max_z));
            } else {
                fft_jobs.push((a_re, a_im, max_z));
                fft_jobs.push((b_re, b_im, max_z));
            }
        }
    }
    let job_count = fft_jobs.len();
    if job_count == 0 {
        return;
    }
    let half = plan.scratch_len_2d();
    let fft_chunks = Chunks::new(job_count, job_count);
    parallel_for_chunks_pair_mut(
        exec,
        &mut fft_jobs,
        &mut parallel_scratch[..job_count],
        &fft_chunks,
        1,
        work_units,
        |_, _, jobs, scratches| {
            for ((re, im, max_z), scr) in jobs.iter_mut().zip(scratches.iter_mut()) {
                let (sr, rest) = scr.split_at_mut(half);
                let si = &mut rest[SCRATCH_PAIR_PAD..SCRATCH_PAIR_PAD + half];
                let _ = plan.ifft2d_columns_soa_unnormalized_banded(re, im, sr, si, *max_z);
            }
        },
    );
}

fn parallel_finalize_surfaces(
    exec: &dyn Executor,
    cascades: &mut [Ocean; 3],
    plans: &[ParallelStepPlan; 3],
    work_units: usize,
) {
    for (step_plan, c) in plans.iter().zip(cascades.iter_mut()) {
        if !matches!(step_plan, ParallelStepPlan::Skipped) {
            c.zero_choppiness_if_needed();
        }
    }
    let [c0, c1, c2] = cascades;
    let mut finalize_jobs: Vec<SurfaceFinalizeBand<'_>> = Vec::with_capacity(24);
    for (step_plan, c) in [(plans[0], c0), (plans[1], c1), (plans[2], c2)] {
        if matches!(step_plan, ParallelStepPlan::Skipped) {
            continue;
        }
        c.push_finalize_bands_mut(&mut finalize_jobs);
    }
    let fin_count = finalize_jobs.len();
    if fin_count == 0 {
        return;
    }
    let fin_chunks = Chunks::new(fin_count, fin_count);
    parallel_for_chunks_mut(
        exec,
        &mut finalize_jobs,
        &fin_chunks,
        1,
        work_units,
        |_, _, jobs| {
            for band in jobs.iter_mut() {
                band.finalize();
            }
        },
    );
}
