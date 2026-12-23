//! Conditional 2D marginal-conditional warp & interpolant matching
//! `powitacq_rgb::Marginal2D<Dimension>`.

/// Bisection interval finder matching `powitacq::find_interval`.
pub(crate) fn find_interval(size: usize, pred: impl Fn(usize) -> bool) -> usize {
    if size <= 2 {
        return 0;
    }
    let mut span = (size - 2) as isize;
    let mut first = 1usize;
    while span > 0 {
        let half = (span as usize) >> 1;
        let middle = first + half;
        if pred(middle) {
            first = middle + 1;
            span -= (half + 1) as isize;
        } else {
            span = half as isize;
        }
    }
    (first as isize - 1).clamp(0, (size - 2) as isize) as usize
}

/// Conditional 2D marginal-conditional warp & interpolant matching
/// `powitacq_rgb::Marginal2D<Dimension>`.
#[derive(Debug, Clone)]
pub(crate) struct Marginal2D {
    width: usize,
    height: usize,
    param_sizes: Vec<usize>,
    param_strides: Vec<usize>,
    param_values: Vec<Vec<f32>>,
    data: Vec<f32>,
    marginal_cdf: Vec<f32>,
    conditional_cdf: Vec<f32>,
}

fn build_cdf_slices(
    width: usize,
    height: usize,
    slices: usize,
    raw: &[f32],
) -> (Vec<f32>, Vec<f32>, Vec<f32>) {
    let n_values = width * height;
    let mut data = vec![0.0_f32; slices * n_values];
    let mut marginal_cdf = vec![0.0_f32; slices * height];
    let mut conditional_cdf = vec![0.0_f32; slices * n_values];

    for slice in 0..slices {
        let src = &raw[slice * n_values..(slice + 1) * n_values];
        let cond = &mut conditional_cdf[slice * n_values..(slice + 1) * n_values];
        let marg = &mut marginal_cdf[slice * height..(slice + 1) * height];
        let dst = &mut data[slice * n_values..(slice + 1) * n_values];

        for y in 0..height {
            let mut sum = 0.0_f64;
            let row = y * width;
            cond[row] = 0.0;
            for x in 0..(width - 1) {
                sum += 0.5 * (src[row + x] as f64 + src[row + x + 1] as f64);
                cond[row + x + 1] = sum as f32;
            }
        }
        marg[0] = 0.0;
        let mut sum = 0.0_f64;
        for y in 0..(height - 1) {
            sum += 0.5 * (cond[(y + 1) * width - 1] as f64 + cond[(y + 2) * width - 1] as f64);
            marg[y + 1] = sum as f32;
        }
        let total = marg[height - 1];
        let norm = if total > 0.0 { 1.0 / total } else { 0.0 };
        for v in cond.iter_mut() {
            *v *= norm;
        }
        for v in marg.iter_mut() {
            *v *= norm;
        }
        for (d, &s) in dst.iter_mut().zip(src.iter()) {
            *d = s * norm;
        }
    }
    (data, marginal_cdf, conditional_cdf)
}

fn build_density_slices(
    width: usize,
    height: usize,
    slices: usize,
    raw: &[f32],
    normalize: bool,
) -> Vec<f32> {
    let n_values = width * height;
    let inv_patch_prod = ((width - 1) * (height - 1)) as f64;
    let mut data = vec![0.0_f32; slices * n_values];
    for slice in 0..slices {
        let src = &raw[slice * n_values..(slice + 1) * n_values];
        let dst = &mut data[slice * n_values..(slice + 1) * n_values];
        let norm = if normalize {
            let mut sum = 0.0_f64;
            for y in 0..(height - 1) {
                let row = y * width;
                for x in 0..(width - 1) {
                    sum += 0.25
                        * (src[row + x] as f64
                            + src[row + x + 1] as f64
                            + src[row + width + x] as f64
                            + src[row + width + x + 1] as f64);
                }
            }
            if sum > 0.0 {
                (1.0 / sum) as f32
            } else {
                0.0
            }
        } else {
            (1.0 / inv_patch_prod) as f32
        };
        for (d, &s) in dst.iter_mut().zip(src.iter()) {
            *d = s * norm;
        }
    }
    data
}

impl Marginal2D {
    pub(crate) fn new(
        width: usize,
        height: usize,
        raw: &[f32],
        param_values: Vec<Vec<f32>>,
        normalize: bool,
        build_cdf: bool,
    ) -> Result<Self, String> {
        if width < 2 || height < 2 {
            return Err(format!("Marginal2D size {width}x{height} must be >= 2x2"));
        }
        let dim = param_values.len();
        let mut param_sizes = vec![0usize; dim];
        let mut param_strides = vec![0usize; dim];
        let mut slices = 1usize;
        for i in (0..dim).rev() {
            let sz = param_values[i].len();
            if sz < 1 {
                return Err("Marginal2D parameter resolution must be >= 1".into());
            }
            param_sizes[i] = sz;
            param_strides[i] = if sz > 1 { slices } else { 0 };
            slices *= sz;
        }

        let n_values = width * height;
        if raw.len() < slices * n_values {
            return Err(format!(
                "Marginal2D data too short: {} < {}",
                raw.len(),
                slices * n_values
            ));
        }

        let (data, marginal_cdf, conditional_cdf) = if build_cdf {
            build_cdf_slices(width, height, slices, raw)
        } else {
            (
                build_density_slices(width, height, slices, raw, normalize),
                Vec::new(),
                Vec::new(),
            )
        };

        Ok(Self {
            width,
            height,
            param_sizes,
            param_strides,
            param_values,
            data,
            marginal_cdf,
            conditional_cdf,
        })
    }

    fn param_weights(&self, params: &[f32]) -> (usize, Vec<[f32; 2]>) {
        let mut weights = Vec::with_capacity(self.param_sizes.len());
        let mut slice_offset = 0usize;
        for (dim, &sz) in self.param_sizes.iter().enumerate() {
            if sz == 1 {
                weights.push([1.0, 0.0]);
                continue;
            }
            let p = params[dim];
            let pv = &self.param_values[dim];
            let idx = find_interval(sz, |i| pv[i] <= p);
            let p0 = pv[idx];
            let p1 = pv[idx + 1];
            let w1 = if (p1 - p0).abs() > 0.0 {
                ((p - p0) / (p1 - p0)).clamp(0.0, 1.0)
            } else {
                0.0
            };
            weights.push([1.0 - w1, w1]);
            slice_offset += self.param_strides[dim] * idx;
        }
        (slice_offset, weights)
    }

    fn lookup(
        &self,
        arr: &[f32],
        dim: usize,
        i0: usize,
        stride_unit: usize,
        w: &[[f32; 2]],
    ) -> f32 {
        if dim == 0 {
            return arr[i0];
        }
        let d = dim - 1;
        let i1 = i0 + self.param_strides[d] * stride_unit;
        let v0 = self.lookup(arr, d, i0, stride_unit, w);
        let v1 = self.lookup(arr, d, i1, stride_unit, w);
        v0.mul_add(w[d][0], v1 * w[d][1])
    }

    pub(crate) fn eval(&self, pos: [f32; 2], params: &[f32]) -> f32 {
        let (slice_offset, weights) = self.param_weights(params);
        let dim = self.param_sizes.len();
        let inv_x = (self.width - 1) as f32;
        let inv_y = (self.height - 1) as f32;
        let px = (pos[0] * inv_x).clamp(0.0, inv_x);
        let py = (pos[1] * inv_y).clamp(0.0, inv_y);
        let ox = (px.floor() as usize).min(self.width - 2);
        let oy = (py.floor() as usize).min(self.height - 2);
        let w1x = px - ox as f32;
        let w1y = py - oy as f32;
        let w0x = 1.0 - w1x;
        let w0y = 1.0 - w1y;

        let slice_size = self.width * self.height;
        let index = ox + oy * self.width + slice_offset * slice_size;
        let v00 = self.lookup(&self.data, dim, index, slice_size, &weights);
        let v10 = self.lookup(&self.data, dim, index + 1, slice_size, &weights);
        let v01 = self.lookup(&self.data, dim, index + self.width, slice_size, &weights);
        let v11 = self.lookup(
            &self.data,
            dim,
            index + self.width + 1,
            slice_size,
            &weights,
        );
        let c0 = w0x.mul_add(v00, w1x * v10);
        let c1 = w0x.mul_add(v01, w1x * v11);
        w0y.mul_add(c0, w1y * c1) * (inv_x * inv_y)
    }

    pub(crate) fn invert(&self, sample_in: [f32; 2], params: &[f32]) -> ([f32; 2], f32) {
        let (slice_offset, weights) = self.param_weights(params);
        let dim = self.param_sizes.len();
        let inv_x = (self.width - 1) as f32;
        let inv_y = (self.height - 1) as f32;
        let sx_scaled = (sample_in[0] * inv_x).clamp(0.0, inv_x);
        let sy_scaled = (sample_in[1] * inv_y).clamp(0.0, inv_y);
        let ox = (sx_scaled.floor() as usize).min(self.width - 2);
        let oy = (sy_scaled.floor() as usize).min(self.height - 2);
        let mut sx = sx_scaled - ox as f32;
        let mut sy = sy_scaled - oy as f32;

        let slice_size = self.width * self.height;
        let offset = ox + oy * self.width + slice_offset * slice_size;

        let v00 = self.lookup(&self.data, dim, offset, slice_size, &weights);
        let v10 = self.lookup(&self.data, dim, offset + 1, slice_size, &weights);
        let v01 = self.lookup(&self.data, dim, offset + self.width, slice_size, &weights);
        let v11 = self.lookup(
            &self.data,
            dim,
            offset + self.width + 1,
            slice_size,
            &weights,
        );

        let w0x = 1.0 - sx;
        let w0y = 1.0 - sy;
        let c0 = w0y.mul_add(v00, sy * v01);
        let c1 = w0y.mul_add(v10, sy * v11);
        let pdf = w0x.mul_add(c0, sx * c1);

        sx *= c0 + 0.5 * sx * (c1 - c0);
        let v0 = self.lookup(&self.conditional_cdf, dim, offset, slice_size, &weights);
        let v1 = self.lookup(
            &self.conditional_cdf,
            dim,
            offset + self.width,
            slice_size,
            &weights,
        );
        sx += (1.0 - sy) * v0 + sy * v1;

        let row_off = oy * self.width + slice_offset * slice_size;
        let r0 = self.lookup(
            &self.conditional_cdf,
            dim,
            row_off + self.width - 1,
            slice_size,
            &weights,
        );
        let r1 = self.lookup(
            &self.conditional_cdf,
            dim,
            row_off + self.width * 2 - 1,
            slice_size,
            &weights,
        );
        let denom = (1.0 - sy) * r0 + sy * r1;
        sx = if denom > 0.0 { sx / denom } else { 0.0 };

        sy *= r0 + 0.5 * sy * (r1 - r0);
        let marg_off = oy + slice_offset * self.height;
        sy += self.lookup(&self.marginal_cdf, dim, marg_off, self.height, &weights);

        (
            [sx.clamp(0.0, 1.0), sy.clamp(0.0, 1.0)],
            pdf * (inv_x * inv_y),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `Marginal2D` evaluates constant and bilinear fields accurately and
    /// inverts a uniform CDF to the identity map.
    #[test]
    fn marginal2d_eval_and_uniform_invert() {
        let grid = vec![1.0_f32; 4];
        let m = Marginal2D::new(2, 2, &grid, Vec::new(), false, false).expect("valid 2x2");
        assert!((m.eval([0.5, 0.5], &[]) - 1.0).abs() < 1e-6);

        let cdf = Marginal2D::new(2, 2, &grid, vec![vec![0.0]], true, true).expect("valid cdf");
        let (uv, pdf) = cdf.invert([0.25, 0.75], &[0.0]);
        assert!((uv[0] - 0.25).abs() < 1e-5 && (uv[1] - 0.75).abs() < 1e-5);
        assert!((pdf - 1.0).abs() < 1e-5);

        assert!(Marginal2D::new(1, 2, &grid, Vec::new(), false, false).is_err());
        assert!(Marginal2D::new(2, 2, &[1.0], Vec::new(), false, false).is_err());
    }
}
