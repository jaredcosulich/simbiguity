//! Point-sampling, cached steady-term evaluation, profile queries, and
//! deterministic fingerprinting for [`WindField`].

use alloc::vec::Vec;

use simbiguity_math::float::sqrt;
use simbiguity_math::{Vec2, Vec3};

use crate::types::CachedWindSample;
use crate::{grid_coords_2d, sample_2d, sample_2d_at_grid, WindField};

impl WindField {
    /// Captures the fixed steady-field terms at world position `pos` for
    /// repeated sampling via [`Self::wind_at_cached`] or
    /// [`Self::sample_cached_horiz_grid`].
    pub fn cache_wind_sample(&self, pos: Vec3) -> CachedWindSample {
        let (ix, iz, t) = grid_coords_2d(self.nx, self.nz, self.cell_size, pos.x, pos.z);
        let terrain_height = sample_2d_at_grid(&self.heights, self.nx, ix, iz, t);
        let base_velocity = self.solved.sample_at_grid(pos.y, ix, iz, t, terrain_height);
        let roughness = sample_2d_at_grid(&self.z0, self.nx, ix, iz, t);
        let friction_velocity = sample_2d_at_grid(&self.solved.u_star, self.nx, ix, iz, t);
        let agl = pos.y - terrain_height;
        let near_ground = if agl > roughness {
            ((agl - roughness) / (roughness * 4.0).max(0.5)).clamp(0.0, 1.0)
        } else {
            0.0
        };
        CachedWindSample {
            base_velocity,
            terrain_height,
            roughness,
            friction_velocity,
            agl,
            near_ground,
        }
    }

    /// Samples instantaneous 3D wind at `(x, y, z)` after clamping `y` to at
    /// least `terrain_height(x, z) + min_agl`, returning `(clamped_y, velocity)`
    /// with a single 2D grid coordinate lookup.
    pub fn wind_at_clamped_agl(&self, x: f64, y: f64, z: f64, min_agl: f64) -> (f64, Vec3) {
        let (ix, iz, t) = grid_coords_2d(self.nx, self.nz, self.cell_size, x, z);
        let h = sample_2d_at_grid(&self.heights, self.nx, ix, iz, t);
        let clamped_y = if y < h + min_agl { h + min_agl } else { y };
        let base = self.solved.sample_at_grid(clamped_y, ix, iz, t, h);
        if self.turbulence_scale <= 0.0 || self.state.mean_speed_m_s <= 1e-12 {
            return (clamped_y, base);
        }
        let agl = clamped_y - h;
        if agl <= 0.0 {
            return (clamped_y, Vec3::ZERO);
        }
        let z0 = sample_2d_at_grid(&self.z0, self.nx, ix, iz, t);
        let u_star = sample_2d_at_grid(&self.solved.u_star, self.nx, ix, iz, t);
        let turb = self.turbulence.velocity_at(
            Vec3::new(x, clamped_y, z),
            agl,
            z0,
            u_star * self.turbulence_scale,
            Vec2::new(self.dir_x, self.dir_z),
            self.state.advection_m,
        );
        (clamped_y, base + turb)
    }

    /// Evaluates instantaneous horizontal wind `(vx, vz)` across a regular
    /// `zs.len() × xs.len()` grid of [`CachedWindSample`] points into `out`,
    /// precomputing 1D turbulence axis indices once per column and once per
    /// row. Performs zero heap allocations and is bit-identical to
    /// `(wind_at(pos).x, wind_at(pos).z)`.
    #[inline(never)]
    pub fn sample_cached_horiz_grid(
        &self,
        cached: &[CachedWindSample],
        xs: &[f64],
        zs: &[f64],
        out: &mut [Vec2],
    ) {
        let cols = xs.len();
        let rows = zs.len();
        let total = cols * rows;
        if total == 0 || cached.len() < total || out.len() < total {
            return;
        }
        if self.turbulence_scale <= 0.0 || self.state.mean_speed_m_s <= 1e-12 {
            for (slot, c) in out[..total].iter_mut().zip(cached[..total].iter()) {
                *slot = Vec2::new(c.base_velocity.x, c.base_velocity.z);
            }
            return;
        }
        let turb_scale = self.turbulence_scale;
        let dir_x = self.dir_x;
        let dir_z = self.dir_z;
        let adv_x = self.state.advection_m.x;
        let adv_z = self.state.advection_m.y;

        let mut x_buf = [(0usize, 0usize, 0.0f64); 64];
        let mut c0 = 0;
        while c0 < cols {
            let chunk = (cols - c0).min(64);
            for (slot, &wx) in x_buf[..chunk].iter_mut().zip(xs[c0..c0 + chunk].iter()) {
                *slot = self.turbulence.x_axis_index(wx, adv_x);
            }
            for (r, &wz) in zs.iter().enumerate() {
                let iz = self.turbulence.z_axis_index(wz, adv_z);
                let row_off = r * cols + c0;
                for (k, &ix) in x_buf[..chunk].iter().enumerate() {
                    let c = &cached[row_off + k];
                    let v = if c.agl <= 0.0 {
                        Vec2::ZERO
                    } else {
                        let u_star = c.friction_velocity * turb_scale;
                        if u_star <= 1e-12 || c.agl <= c.roughness {
                            Vec2::new(c.base_velocity.x, c.base_velocity.z)
                        } else {
                            let (ua, uc) = self.turbulence.sample_horiz_indexed(ix, iz);
                            let scale = u_star * c.near_ground;
                            Vec2::new(
                                c.base_velocity.x + scale * (ua * dir_x - uc * dir_z),
                                c.base_velocity.z + scale * (ua * dir_z + uc * dir_x),
                            )
                        }
                    };
                    out[row_off + k] = v;
                }
            }
            c0 += chunk;
        }
    }

    /// Evaluates the dimensionless gust envelope in `[0, 1]` across a regular
    /// `zs.len() × xs.len()` grid into `out`, precomputing 1D turbulence axis
    /// indices once per column and once per row. Bit-identical to
    /// [`Self::gust_envelope_at`].
    pub fn sample_gust_grid(&self, xs: &[f64], zs: &[f64], out: &mut [f64]) {
        let cols = xs.len();
        let rows = zs.len();
        let total = cols * rows;
        if total == 0 || out.len() < total {
            return;
        }
        if self.turbulence_scale <= 0.0 || self.state.mean_speed_m_s <= 1e-12 {
            out[..total].fill(0.5);
            return;
        }
        let scale = self.turbulence_scale.min(1.5);
        let adv_x = self.state.advection_m.x;
        let adv_z = self.state.advection_m.y;

        let mut x_buf = [(0usize, 0usize, 0.0f64); 64];
        let mut c0 = 0;
        while c0 < cols {
            let chunk = (cols - c0).min(64);
            for (slot, &wx) in x_buf[..chunk].iter_mut().zip(xs[c0..c0 + chunk].iter()) {
                *slot = self.turbulence.x_axis_index(wx, adv_x);
            }
            for (r, &wz) in zs.iter().enumerate() {
                let iz = self.turbulence.z_axis_index(wz, adv_z);
                let row_off = r * cols + c0;
                for (k, &ix) in x_buf[..chunk].iter().enumerate() {
                    let raw = self.turbulence.gust_envelope_indexed(ix, iz);
                    out[row_off + k] = (0.5 + (raw - 0.5) * scale).clamp(0.0, 1.0);
                }
            }
            c0 += chunk;
        }
    }

    /// Integrates a 3D streamline from world position `start` using midpoint
    /// (RK2) steps of length `step_m`, clamping elevation to at least `min_agl`
    /// above local terrain and stopping within `margin_m` of horizontal domain
    /// edges or when speed falls below `0.25 m/s`. Writes world-space points
    /// into `out_world` and returns `(point_count, speed_sum)`.
    pub fn trace_streamline_rk2(
        &self,
        start: Vec3,
        min_agl: f64,
        step_m: f64,
        margin_m: f64,
        out_world: &mut [Vec3],
    ) -> (usize, f64) {
        let (wx, wz) = self.world_extent();
        let mut p = start;
        let mut count = 0usize;
        let mut speed_sum = 0.0;

        for slot in out_world.iter_mut() {
            if p.x < margin_m || p.x > wx - margin_m || p.z < margin_m || p.z > wz - margin_m {
                break;
            }
            let (cy, v) = self.wind_at_clamped_agl(p.x, p.y, p.z, min_agl);
            p.y = cy;
            let spd = v.length();
            *slot = p;
            count += 1;
            speed_sum += spd;
            if spd < 0.25 {
                break;
            }
            let dir1 = v * (1.0 / spd);
            let mid = p + dir1 * (step_m * 0.5);
            let v2 = self.wind_at(mid);
            let spd2 = v2.length();
            let dir2 = if spd2 > 0.25 { v2 * (1.0 / spd2) } else { dir1 };
            p += dir2 * step_m;
        }

        (count, speed_sum)
    }

    /// Samples the instantaneous 3D wind velocity vector `(vx, vy, vz)` (m/s) at
    /// world position `pos` (metres, Y-up): steady mass-consistent base flow
    /// plus advected Kaimal turbulence.
    pub fn wind_at(&self, pos: Vec3) -> Vec3 {
        self.wind_at_clamped_agl(pos.x, pos.y, pos.z, f64::NEG_INFINITY)
            .1
    }

    /// Samples the instantaneous 3D wind velocity vector `(vx, vy, vz)` (m/s) at
    /// world position `pos` using precomputed steady-field terms from
    /// [`Self::cache_wind_sample`].
    ///
    /// Performs the same floating-point operations in the same order as
    /// [`Self::wind_at`], producing bit-identical velocities while skipping the
    /// steady 3D grid interpolation and 2D terrain/roughness/u* lookups.
    pub fn wind_at_cached(&self, pos: Vec3, cached: &CachedWindSample) -> Vec3 {
        if self.turbulence_scale <= 0.0 || self.state.mean_speed_m_s <= 1e-12 {
            return cached.base_velocity;
        }
        let agl = pos.y - cached.terrain_height;
        if agl <= 0.0 {
            return Vec3::ZERO;
        }
        let turb = self.turbulence.velocity_at(
            pos,
            agl,
            cached.roughness,
            cached.friction_velocity * self.turbulence_scale,
            Vec2::new(self.dir_x, self.dir_z),
            self.state.advection_m,
        );
        cached.base_velocity + turb
    }

    /// Samples only the steady mass-consistent base wind velocity `(vx, vy, vz)`
    /// (m/s) at world position `pos`, excluding turbulent fluctuations.
    pub fn mean_wind_at(&self, pos: Vec3) -> Vec3 {
        self.solved.sample(pos, &self.heights)
    }

    /// Returns a dimensionless gust envelope in `[0, 1]` at world position `pos`
    /// suitable for visualising travelling gust patches across a landscape.
    pub fn gust_envelope_at(&self, pos: Vec3) -> f64 {
        if self.turbulence_scale <= 0.0 || self.state.mean_speed_m_s <= 1e-12 {
            return 0.5;
        }
        let raw = self
            .turbulence
            .gust_envelope_at(pos.x, pos.z, self.state.advection_m);
        (0.5 + (raw - 0.5) * self.turbulence_scale.min(1.5)).clamp(0.0, 1.0)
    }

    /// Bilinearly interpolated terrain elevation `h(x, z)` (m).
    pub fn terrain_height_at(&self, x: f64, z: f64) -> f64 {
        sample_2d(&self.heights, self.nx, self.nz, self.cell_size, x, z)
    }

    /// Bilinearly interpolated aerodynamic roughness length `z₀(x, z)` (m).
    pub fn roughness_at(&self, x: f64, z: f64) -> f64 {
        sample_2d(&self.z0, self.nx, self.nz, self.cell_size, x, z)
    }

    /// Bilinearly interpolated local friction velocity `u*(x, z)` (m/s).
    pub fn friction_velocity_at(&self, x: f64, z: f64) -> f64 {
        sample_2d(&self.solved.u_star, self.nx, self.nz, self.cell_size, x, z)
    }

    /// Samples horizontal wind speed (m/s) at a list of heights above ground
    /// `heights_agl` (m) above horizontal point `(x, z)` using the steady base
    /// field.
    pub fn profile_at(&self, x: f64, z: f64, heights_agl: &[f64]) -> Vec<f64> {
        let h = self.terrain_height_at(x, z);
        let mut out = Vec::with_capacity(heights_agl.len());
        for &agl in heights_agl {
            let v = self.mean_wind_at(Vec3::new(x, h + agl, z));
            out.push(sqrt(v.x * v.x + v.z * v.z));
        }
        out
    }

    /// Deterministic 64-bit FNV-1a fingerprint of the current wind field state
    /// and sampled velocities for native-vs-WASM bit-exactness verification.
    pub fn fingerprint(&self) -> u64 {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        let mix = |hash: &mut u64, bits: u64| {
            for b in bits.to_le_bytes() {
                *hash ^= u64::from(b);
                *hash = hash.wrapping_mul(0x0100_0000_01b3);
            }
        };
        mix(&mut h, self.state.elapsed_s.to_bits());
        mix(&mut h, self.state.advection_m.x.to_bits());
        mix(&mut h, self.state.advection_m.y.to_bits());
        mix(&mut h, self.state.max_divergence.to_bits());
        let (wx, wz) = self.world_extent();
        for iz in 0..4 {
            for ix in 0..4 {
                let x = (ix as f64 + 0.5) * wx * 0.25;
                let z = (iz as f64 + 0.5) * wz * 0.25;
                let y = self.terrain_height_at(x, z) + 10.0;
                let v = self.wind_at(Vec3::new(x, y, z));
                mix(&mut h, v.x.to_bits());
                mix(&mut h, v.y.to_bits());
                mix(&mut h, v.z.to_bits());
            }
        }
        h
    }
}

#[cfg(test)]
mod tests {
    use alloc::vec;
    use alloc::vec::Vec;

    use simbiguity_core::{Seconds, Simulation};
    use simbiguity_math::float::{cos, exp, sin};
    use simbiguity_math::Vec3;

    use crate::{SurfaceCover, WindField};

    fn make_preset_field(preset: usize) -> WindField {
        let n = 24usize;
        let cell = 20.0;
        let span = n as f64 * cell;
        let half = span * 0.5;
        let mut heights = vec![0.0; n * n];
        let mut z0 = vec![SurfaceCover::ShortGrass.roughness_length_m(); n * n];

        for iz in 0..n {
            let z = (iz as f64 + 0.5) * cell - half;
            for ix in 0..n {
                let x = (ix as f64 + 0.5) * cell - half;
                let idx = iz * n + ix;
                match preset {
                    0 | 1 => {
                        let rim_z = (z / 170.0) * (z / 170.0);
                        let undulation = 3.5 * sin(x * 0.014) * cos(z * 0.015);
                        let knoll = 14.0
                            * exp(-((x - 75.0) * (x - 75.0) + (z + 65.0) * (z + 65.0)) / 9500.0);
                        heights[idx] = (14.0 * rim_z + undulation + knoll).max(0.0);
                    }
                    2 => {
                        let rx = x / 95.0;
                        let crest = 52.0 / (1.0 + rx * rx);
                        heights[idx] = crest * (0.85 + 0.15 * cos(z * 0.014));
                    }
                    _ => {
                        let gentle = 4.0 + 3.0 * sin(x * 0.012 + 0.4) * cos(z * 0.013);
                        let east_rise = if x > 10.0 {
                            7.0 * (1.0 - exp(-(x - 10.0) / 140.0))
                        } else {
                            0.0
                        };
                        heights[idx] = (gentle + east_rise).max(0.0);
                        if x >= 10.0 && z.abs() < 185.0 {
                            z0[idx] = SurfaceCover::Forest.roughness_length_m();
                        }
                    }
                }
            }
        }

        let (speed, from_deg, turb_scale, seed) = match preset {
            0 => (3.0, 265.0, 0.45, 101),
            1 => (10.5, 260.0, 1.30, 202),
            2 => (11.0, 270.0, 0.85, 303),
            _ => (10.0, 270.0, 0.90, 404),
        };
        let mut wf = WindField::with_layers(n, n, 12, 240.0, &heights, cell, &z0, None, seed)
            .expect("preset wind field should construct");
        wf.set_turbulence_scale(turb_scale)
            .expect("turbulence scale");
        wf.set_mean_wind(speed, from_deg, 10.0).expect("solve");
        wf
    }

    /// Plan acceptance (`cached_wind_sample_is_bit_identical_to_wind_at == 0`):
    /// verifies `WindField::wind_at_cached` matches `WindField::wind_at` bit-for-bit
    /// across all four landscape presets, multiple heights AGL (including
    /// below-ground edge cases), and multiple advected simulation steps.
    #[test]
    fn cached_wind_sample_is_bit_identical_to_wind_at() {
        let mut bit_diffs = 0usize;
        let agls = [-1.0, 0.0, 0.2, 2.0, 10.0, 45.0, 260.0];

        for preset in 0..4 {
            let mut wf = make_preset_field(preset);
            let (wx, wz) = wf.world_extent();

            let mut points = Vec::new();
            for iz in 0..8 {
                let z = ((iz as f64 + 0.37) / 8.0) * wz;
                for ix in 0..8 {
                    let x = ((ix as f64 + 0.61) / 8.0) * wx;
                    let h = wf.terrain_height_at(x, z);
                    for &agl in &agls {
                        let pos = Vec3::new(x, h + agl, z);
                        let cached = wf.cache_wind_sample(pos);
                        points.push((pos, cached));
                    }
                }
            }

            // Check at initial state and after several advected turbulence steps.
            for step_idx in 0..5 {
                if step_idx > 0 {
                    wf.step(Seconds(0.25));
                }
                for &(pos, cached) in &points {
                    let direct = wf.wind_at(pos);
                    let from_cache = wf.wind_at_cached(pos, &cached);
                    if direct.x.to_bits() != from_cache.x.to_bits()
                        || direct.y.to_bits() != from_cache.y.to_bits()
                        || direct.z.to_bits() != from_cache.z.to_bits()
                    {
                        bit_diffs += 1;
                    }
                }
            }

            // Also verify laminar (turbulence_scale == 0) and still-air edge cases.
            wf.set_turbulence_scale(0.0).expect("laminar");
            for &(pos, cached) in points.iter().take(32) {
                let direct = wf.wind_at(pos);
                let from_cache = wf.wind_at_cached(pos, &cached);
                if direct.x.to_bits() != from_cache.x.to_bits()
                    || direct.y.to_bits() != from_cache.y.to_bits()
                    || direct.z.to_bits() != from_cache.z.to_bits()
                {
                    bit_diffs += 1;
                }
            }
        }

        assert_eq!(
            bit_diffs, 0,
            "wind_at_cached differed in {bit_diffs} samples from wind_at"
        );
    }

    /// Verifies `cache_wind_sample` captures the exact terrain elevation,
    /// roughness, friction velocity, and steady base wind, and refreshes
    /// cleanly after wind or roughness updates.
    #[test]
    fn cache_wind_sample_matches_queries_and_tracks_resolves() {
        let mut wf = make_preset_field(2);
        let pos = Vec3::new(240.0, wf.terrain_height_at(240.0, 240.0) + 10.0, 240.0);
        let c1 = wf.cache_wind_sample(pos);
        assert_eq!(
            c1.terrain_height.to_bits(),
            wf.terrain_height_at(pos.x, pos.z).to_bits()
        );
        assert_eq!(
            c1.roughness.to_bits(),
            wf.roughness_at(pos.x, pos.z).to_bits()
        );
        assert_eq!(
            c1.friction_velocity.to_bits(),
            wf.friction_velocity_at(pos.x, pos.z).to_bits()
        );
        assert_eq!(c1.base_velocity, wf.mean_wind_at(pos));

        wf.set_mean_wind(16.0, 180.0, 10.0).expect("new wind");
        let c2 = wf.cache_wind_sample(pos);
        assert_ne!(c1.base_velocity, c2.base_velocity);
        assert_eq!(wf.wind_at_cached(pos, &c2), wf.wind_at(pos));

        let (cy, cv) = wf.wind_at_clamped_agl(pos.x, pos.y - 100.0, pos.z, 2.5);
        let expected_y = wf.terrain_height_at(pos.x, pos.z) + 2.5;
        assert_eq!(cy.to_bits(), expected_y.to_bits());
        assert_eq!(cv, wf.wind_at(Vec3::new(pos.x, expected_y, pos.z)));

        // Batch grid horizontal wind, gust grid, and RK2 streamline tracer
        // must match point-wise sampling bit-for-bit.
        let xs = [60.0, 180.0, 300.0];
        let zs = [80.0, 240.0];
        let mut cached_grid = Vec::new();
        for &z in &zs {
            for &x in &xs {
                let h = wf.terrain_height_at(x, z);
                cached_grid.push(wf.cache_wind_sample(Vec3::new(x, h + 10.0, z)));
            }
        }
        let mut grid_v = vec![simbiguity_math::Vec2::ZERO; xs.len() * zs.len()];
        let mut grid_g = vec![0.0; xs.len() * zs.len()];
        wf.sample_cached_horiz_grid(&cached_grid, &xs, &zs, &mut grid_v);
        wf.sample_gust_grid(&xs, &zs, &mut grid_g);
        for (r, &z) in zs.iter().enumerate() {
            for (c, &x) in xs.iter().enumerate() {
                let p = Vec3::new(x, wf.terrain_height_at(x, z) + 10.0, z);
                let direct = wf.wind_at(p);
                let idx = r * xs.len() + c;
                assert_eq!(grid_v[idx].x.to_bits(), direct.x.to_bits());
                assert_eq!(grid_v[idx].y.to_bits(), direct.z.to_bits());
                assert_eq!(grid_g[idx].to_bits(), wf.gust_envelope_at(p).to_bits());
            }
        }

        let mut line = [Vec3::ZERO; 12];
        let start = Vec3::new(60.0, wf.terrain_height_at(60.0, 240.0) + 12.0, 240.0);
        let (cnt, sum_spd) = wf.trace_streamline_rk2(start, 2.5, 14.0, 4.0, &mut line);
        assert!(cnt >= 5 && sum_spd > 0.0);
    }
}
