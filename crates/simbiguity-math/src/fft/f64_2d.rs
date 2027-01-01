//! Two-dimensional inverse FFT methods on [`FftPlan`] (`f64`), including
//! sparse-band acceleration for band-limited ocean spectra.

use super::{validate_len, validate_min_len, Complex, FftError, FftPlan};

impl FftPlan {
    /// Unnormalized 2D inverse FFT on a square `N × N` AoS grid (`data.len() == N*N`)
    /// using caller-provided `scratch` of length `≥ N*N` to avoid allocations.
    pub fn ifft2d_square_unnormalized(
        &self,
        data: &mut [Complex],
        scratch: &mut [Complex],
    ) -> Result<(), FftError> {
        let n = self.core.len;
        let expected = n * n;
        validate_len(data.len(), expected)?;
        validate_min_len(scratch.len(), expected)?;
        for row in 0..n {
            let start = row * n;
            self.transform_aos(true, &mut data[start..start + n]);
        }
        transpose_square(data, &mut scratch[..expected], n);
        for col in 0..n {
            let start = col * n;
            self.transform_aos(true, &mut scratch[start..start + n]);
        }
        transpose_square(&scratch[..expected], data, n);
        Ok(())
    }

    /// Unnormalized 2D SoA inverse FFT on a square `N × N` grid using
    /// caller-provided `scratch_re` and `scratch_im` of length `>= 8 * N`
    /// ([`Self::scratch_len_2d`]) with zero per-call heap allocations and no
    /// full-grid transpose.
    pub fn ifft2d_soa_unnormalized(
        &self,
        re: &mut [f64],
        im: &mut [f64],
        scratch_re: &mut [f64],
        scratch_im: &mut [f64],
    ) -> Result<(), FftError> {
        let n = self.validate_2d_soa_args(re, im, scratch_re, scratch_im)?;
        if n <= 1 {
            return Ok(());
        }

        for row in 0..n {
            let start = row * n;
            self.core.transform_1d(
                true,
                &mut re[start..start + n],
                &mut im[start..start + n],
                scratch_re,
                scratch_im,
            );
        }

        self.transform_columns_2d(re, im, scratch_re, scratch_im);
        Ok(())
    }

    /// Unnormalized 2D SoA inverse FFT on a square `N × N` grid where only
    /// frequency rows `0..=active_max_z` and `(N - active_max_z)..N` carry
    /// non-zero energy.
    ///
    /// Produces bit-identical results to [`Self::ifft2d_soa_unnormalized`] on a
    /// grid whose inactive middle rows are zero, while skipping row transforms
    /// on zero rows and avoiding reads from inactive rows in stage-1 column
    /// butterflies whenever `active_max_z < N / 4`.
    pub fn ifft2d_soa_unnormalized_banded(
        &self,
        re: &mut [f64],
        im: &mut [f64],
        scratch_re: &mut [f64],
        scratch_im: &mut [f64],
        active_max_z: usize,
    ) -> Result<(), FftError> {
        let n = self.validate_2d_soa_args(re, im, scratch_re, scratch_im)?;
        if n <= 1 {
            return Ok(());
        }
        if active_max_z >= n / 2 {
            return self.ifft2d_soa_unnormalized(re, im, scratch_re, scratch_im);
        }

        self.transform_banded_rows(re, im, scratch_re, scratch_im, active_max_z);
        self.run_columns_banded_unchecked(re, im, scratch_re, scratch_im, active_max_z);
        Ok(())
    }

    /// Column-only pass of [`Self::ifft2d_soa_unnormalized_banded`] on a square
    /// `N × N` grid whose active rows `0..=active_max_z` and
    /// `(N - active_max_z)..N` have already undergone 1D inverse row FFTs.
    pub fn ifft2d_columns_soa_unnormalized_banded(
        &self,
        re: &mut [f64],
        im: &mut [f64],
        scratch_re: &mut [f64],
        scratch_im: &mut [f64],
        active_max_z: usize,
    ) -> Result<(), FftError> {
        let n = self.validate_2d_soa_args(re, im, scratch_re, scratch_im)?;
        if n <= 1 {
            return Ok(());
        }
        if active_max_z >= n / 2 {
            self.transform_columns_2d(re, im, scratch_re, scratch_im);
            return Ok(());
        }
        self.run_columns_banded_unchecked(re, im, scratch_re, scratch_im, active_max_z);
        Ok(())
    }

    fn run_columns_banded_unchecked(
        &self,
        re: &mut [f64],
        im: &mut [f64],
        scratch_re: &mut [f64],
        scratch_im: &mut [f64],
        active_max_z: usize,
    ) {
        let n = self.core.len;
        #[cfg(not(target_arch = "wasm32"))]
        if n >= 8 && !self.core.odd_radix2 && active_max_z < n / 4 {
            let mut col = 0usize;
            while col + 8 <= n {
                self.core.column_strip_8_banded(
                    true,
                    re,
                    im,
                    n,
                    col,
                    active_max_z,
                    scratch_re,
                    scratch_im,
                );
                col += 8;
            }
            return;
        }

        let zero_lo = (active_max_z + 1) * n;
        let zero_hi = (n - active_max_z) * n;
        if zero_lo < zero_hi {
            re[zero_lo..zero_hi].fill(0.0);
            im[zero_lo..zero_hi].fill(0.0);
        }

        self.transform_columns_2d(re, im, scratch_re, scratch_im);
    }

    /// Batched unnormalized 2D SoA inverse FFTs sharing this plan and L1
    /// scratch across multiple `N × N` grids.
    pub fn ifft2d_batch_soa_unnormalized(
        &self,
        grids: &mut [(&mut [f64], &mut [f64])],
        scratch_re: &mut [f64],
        scratch_im: &mut [f64],
    ) -> Result<(), FftError> {
        for (re, im) in grids.iter_mut() {
            self.ifft2d_soa_unnormalized(re, im, scratch_re, scratch_im)?;
        }
        Ok(())
    }

    fn validate_2d_soa_args(
        &self,
        re: &[f64],
        im: &[f64],
        scratch_re: &[f64],
        scratch_im: &[f64],
    ) -> Result<usize, FftError> {
        let n = self.core.len;
        let expected = n * n;
        validate_len(re.len(), expected)?;
        validate_len(im.len(), expected)?;
        let need = self.scratch_len_2d();
        validate_min_len(scratch_re.len(), need)?;
        validate_min_len(scratch_im.len(), need)?;
        Ok(n)
    }

    fn transform_banded_rows(
        &self,
        re: &mut [f64],
        im: &mut [f64],
        scratch_re: &mut [f64],
        scratch_im: &mut [f64],
        active_max_z: usize,
    ) {
        let n = self.core.len;
        for row in 0..=active_max_z {
            let start = row * n;
            self.core.transform_1d(
                true,
                &mut re[start..start + n],
                &mut im[start..start + n],
                scratch_re,
                scratch_im,
            );
        }
        let mirror_start = n - active_max_z;
        for row in mirror_start..n {
            let start = row * n;
            self.core.transform_1d(
                true,
                &mut re[start..start + n],
                &mut im[start..start + n],
                scratch_re,
                scratch_im,
            );
        }
    }

    fn transform_columns_2d(
        &self,
        re: &mut [f64],
        im: &mut [f64],
        scratch_re: &mut [f64],
        scratch_im: &mut [f64],
    ) {
        let n = self.core.len;
        let mut col = 0usize;
        while col + 8 <= n {
            self.core
                .column_strip_8(true, re, im, n, col, scratch_re, scratch_im);
            col += 8;
        }
        while col < n {
            self.core
                .column_single(true, re, im, n, col, scratch_re, scratch_im);
            col += 1;
        }
    }
}

/// Cache-blocked square transpose (`dst[c * n + r] = src[r * n + c]`).
fn transpose_square(src: &[Complex], dst: &mut [Complex], n: usize) {
    const BLOCK: usize = 16;
    let mut r0 = 0usize;
    while r0 < n {
        let r_end = (r0 + BLOCK).min(n);
        let mut c0 = 0usize;
        while c0 < n {
            let c_end = (c0 + BLOCK).min(n);
            for r in r0..r_end {
                let src_row = r * n;
                for c in c0..c_end {
                    dst[c * n + r] = src[src_row + c];
                }
            }
            c0 += BLOCK;
        }
        r0 += BLOCK;
    }
}

#[cfg(test)]
mod tests {
    use alloc::vec;

    use crate::float;

    use super::*;

    /// Verifies `FftPlan::ifft2d_soa_unnormalized_banded` is bit-identical to
    /// `ifft2d_soa_unnormalized` across odd and even power-of-two grid sizes,
    /// covering DC-only (`active_max_z = 0`), narrow bands (`< n/4`, exercising
    /// every native banded stage-1 branch), mid bands (`>= n/4`), full bands
    /// (`>= n/2`), and stale non-zero values left in inactive middle rows.
    #[test]
    fn ifft2d_soa_unnormalized_banded_matches_full_transform_bit_identically() {
        for (n, bands) in [
            (1usize, vec![0usize]),
            (4usize, vec![0, 1, 2]),
            (8usize, vec![0, 1, 2, 3, 4]),
            (16usize, vec![0, 1, 3, 4, 7, 8]),
            (32usize, vec![0, 2, 7, 8, 16]),
            (64usize, vec![0, 1, 7, 15, 16, 31, 32]),
        ] {
            let plan = FftPlan::new(n).expect("power-of-two plan");
            let total = n * n;
            let mut sr = vec![0.0_f64; plan.scratch_len_2d()];
            let mut si = vec![0.0_f64; plan.scratch_len_2d()];

            for &active_max_z in &bands {
                let mut ref_re = vec![0.0_f64; total];
                let mut ref_im = vec![0.0_f64; total];
                let mut banded_re = vec![0.0_f64; total];
                let mut banded_im = vec![0.0_f64; total];

                for r in 0..n {
                    let is_active = r <= active_max_z || r >= n.saturating_sub(active_max_z);
                    for c in 0..n {
                        let idx = r * n + c;
                        if is_active {
                            let a = float::sin((idx as f64) * 0.17 + 0.3);
                            let b = float::cos((idx as f64) * 0.11 - 0.5);
                            ref_re[idx] = a;
                            ref_im[idx] = b;
                            banded_re[idx] = a;
                            banded_im[idx] = b;
                        } else {
                            // Leave non-zero stale junk in inactive rows of the
                            // banded input: the banded transform must ignore it.
                            banded_re[idx] = 123.456;
                            banded_im[idx] = -789.012;
                        }
                    }
                }

                plan.ifft2d_soa_unnormalized(&mut ref_re, &mut ref_im, &mut sr, &mut si)
                    .expect("full 2d ifft");
                plan.ifft2d_soa_unnormalized_banded(
                    &mut banded_re,
                    &mut banded_im,
                    &mut sr,
                    &mut si,
                    active_max_z,
                )
                .expect("banded 2d ifft");

                for i in 0..total {
                    assert_eq!(
                        banded_re[i].to_bits(),
                        ref_re[i].to_bits(),
                        "re mismatch at n={n}, active_max_z={active_max_z}, idx={i}: {} vs {}",
                        banded_re[i],
                        ref_re[i]
                    );
                    assert_eq!(
                        banded_im[i].to_bits(),
                        ref_im[i].to_bits(),
                        "im mismatch at n={n}, active_max_z={active_max_z}, idx={i}: {} vs {}",
                        banded_im[i],
                        ref_im[i]
                    );
                }

                // Also verify split row-by-row `ifft_soa_unnormalized_with_scratch`
                // followed by `ifft2d_columns_soa_unnormalized_banded` is bit-identical.
                let mut split_re = vec![0.0_f64; total];
                let mut split_im = vec![0.0_f64; total];
                for r in 0..n {
                    let is_active = r <= active_max_z || r >= n.saturating_sub(active_max_z);
                    if is_active {
                        for c in 0..n {
                            let idx = r * n + c;
                            split_re[idx] = float::sin((idx as f64) * 0.17 + 0.3);
                            split_im[idx] = float::cos((idx as f64) * 0.11 - 0.5);
                        }
                        plan.ifft_soa_unnormalized_with_scratch(
                            &mut split_re[r * n..(r + 1) * n],
                            &mut split_im[r * n..(r + 1) * n],
                            &mut sr,
                            &mut si,
                        )
                        .expect("row ifft with scratch");
                    }
                }
                plan.ifft2d_columns_soa_unnormalized_banded(
                    &mut split_re,
                    &mut split_im,
                    &mut sr,
                    &mut si,
                    active_max_z,
                )
                .expect("column pass");
                for i in 0..total {
                    assert_eq!(split_re[i].to_bits(), ref_re[i].to_bits());
                    assert_eq!(split_im[i].to_bits(), ref_im[i].to_bits());
                }
            }
        }
    }

    /// Verifies `ifft2d_soa_unnormalized_banded` rejects invalid slice and
    /// scratch lengths with `FftError::DimensionMismatch`.
    #[test]
    fn ifft2d_soa_unnormalized_banded_rejects_mismatched_buffers() {
        let plan = FftPlan::new(16).expect("16 plan");
        let mut ok_grid = vec![0.0_f64; 256];
        let mut ok_grid2 = vec![0.0_f64; 256];
        let mut short_grid = vec![0.0_f64; 64];
        let mut ok_scr = vec![0.0_f64; plan.scratch_len_2d()];
        let mut ok_scr2 = vec![0.0_f64; plan.scratch_len_2d()];
        let mut short_scr = vec![0.0_f64; 16];

        assert_eq!(
            plan.ifft2d_soa_unnormalized_banded(
                &mut short_grid,
                &mut ok_grid2,
                &mut ok_scr,
                &mut ok_scr2,
                3,
            ),
            Err(FftError::DimensionMismatch {
                expected: 256,
                got: 64
            })
        );
        assert_eq!(
            plan.ifft2d_soa_unnormalized_banded(
                &mut ok_grid,
                &mut ok_grid2,
                &mut short_scr,
                &mut ok_scr2,
                3,
            ),
            Err(FftError::DimensionMismatch {
                expected: 128,
                got: 16
            })
        );
    }
}
