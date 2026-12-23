//! CPU `f64` reference for the three-stage froxel volumetric lighting pipeline
//! (`AirInject` → `AirIntegrate` → `Air` integrated-atlas lookup).
//!
//! Re-exported through [`crate::media`] so callers and the shader-parity
//! harness share one canonical implementation.

use alloc::vec::Vec;
use simbiguity_math::{float, Mat4, Vec3};

use crate::media::{
    ambient_source_term, henyey_greenstein, light_source_term, rayleigh_phase, transmittance,
    Atmosphere, Froxels, Medium, ScatterRgb,
};
use crate::scene::LightSource;

/// One injected froxel cell: unexposed in-scattered radiance rate `σs·S`
/// (`cd/m²/m` per RGB channel) and local medium extinction `σt` (`m⁻¹`).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct FroxelSample {
    /// Unexposed in-scattered radiance rate `[R, G, B]` (local medium + atmosphere).
    pub in_scatter: [f64; 3],
    /// Local participating-medium extinction `σt = (σs + σa) · density`, per metre.
    pub extinction: f64,
}

/// One integrated froxel cell: accumulated in-scatter from the eye to slice
/// boundary `z1(slice)` and accumulated local-medium transmittance `T_media`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FroxelIntegrated {
    /// Accumulated unexposed in-scattered radiance `[R, G, B]`.
    pub in_scatter: [f64; 3],
    /// Accumulated local-medium transmittance `T_media` in `[0, 1]`.
    pub transmittance: f64,
    /// Accumulated combined RGB transmittance (local × atmosphere) in `[0, 1]`.
    pub total_transmittance: [f64; 3],
}

impl Default for FroxelIntegrated {
    fn default() -> FroxelIntegrated {
        FroxelIntegrated {
            in_scatter: [0.0; 3],
            transmittance: 1.0,
            total_transmittance: [1.0; 3],
        }
    }
}

/// Camera inputs for the CPU froxel-volume reference [`froxel_volume`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FroxelCamera {
    /// Camera eye position in world (or origin-relative) coordinates, metres.
    pub eye: Vec3,
    /// Inverse view-projection matrix (`clip → world`) mapping screen NDC to world rays.
    pub inv_view_proj: Mat4,
    /// Floating-origin altitude offset added to `y` for exponential atmosphere.
    pub origin_y: f64,
    /// Ambient illuminance feeding the local medium, lux.
    pub ambient_lux: f64,
}

/// Output of the CPU froxel-volume reference [`froxel_volume`]: integrated
/// slices across every `(column, row)` plus exact source-evaluation count.
#[derive(Debug, Clone, PartialEq)]
pub struct FroxelVolume {
    /// Grid geometry used to build this volume.
    pub froxels: Froxels,
    /// Integrated cells stored slice-major inside each column:
    /// index `((row * columns + col) * slices + slice) as usize`.
    pub integrated: Vec<FroxelIntegrated>,
    /// Exact number of source-term evaluations executed for this frame.
    pub source_evaluations: u64,
}

impl FroxelVolume {
    /// Looks up integrated in-scatter and transmittance at continuous screen
    /// UV `(u, v)` in `[0, 1]` and ray `depth` (metres) by lerping between the
    /// two bounding depth slices (matching `air.frag` and `air.wgsl`).
    pub fn lookup(&self, u: f64, v: f64, depth: f64) -> ScatterRgb {
        let col = (u.clamp(0.0, 1.0) * f64::from(self.froxels.columns))
            .min(f64::from(self.froxels.columns.saturating_sub(1))) as u32;
        let row = (v.clamp(0.0, 1.0) * f64::from(self.froxels.rows))
            .min(f64::from(self.froxels.rows.saturating_sub(1))) as u32;
        let base = ((row * self.froxels.columns + col) * self.froxels.slices) as usize;
        let slices = self.froxels.slices as usize;
        froxel_lookup_column(&self.froxels, &self.integrated[base..base + slices], depth)
    }
}

/// Evaluates one froxel inject cell at world position `x` along unit view ray
/// `dir` (the exact `f64` reference of `air_inject.frag` and `air_inject.wgsl`).
///
/// `shadow_visible(light_index, x)` returns `0.0` in shadow or `1.0` lit.
#[allow(clippy::too_many_arguments)]
pub fn froxel_inject_cell(
    medium: &Medium,
    atmosphere: Option<&Atmosphere>,
    lights: &[LightSource],
    ambient_lux: f64,
    origin_y: f64,
    x: Vec3,
    dir: Vec3,
    shadow_visible: &impl Fn(usize, Vec3) -> f64,
) -> FroxelSample {
    let mut out = FroxelSample::default();
    if medium.is_active() {
        let rho = medium.density_at(x);
        let sigma_sm = medium.scattering * rho;
        let sigma_tm = (medium.scattering + medium.absorption) * rho;
        out.extinction = sigma_tm;
        if sigma_sm > 0.0 {
            let amb = ambient_source_term(ambient_lux);
            let mut src = [amb; 3];
            for (idx, light) in lights.iter().enumerate() {
                let vis = shadow_visible(idx, x);
                let term = light_source_term(light, x, dir, medium.g, vis);
                if term > 0.0 {
                    let col = match *light {
                        LightSource::Sun { color, .. }
                        | LightSource::Point { color, .. }
                        | LightSource::Spot { color, .. }
                        | LightSource::Projector { color, .. }
                        | LightSource::Area { color, .. } => color,
                    };
                    for c in 0..3 {
                        src[c] += f64::from(col[c]) * term;
                    }
                }
            }
            for (dst, &s) in out.in_scatter.iter_mut().zip(src.iter()) {
                *dst = sigma_sm * s;
            }
        }
    }
    if let Some(a) = atmosphere.filter(|a| a.is_active()) {
        let alt = (x.y + origin_y).max(0.0);
        let rho_r = float::exp(-alt / a.rayleigh_scale_height.max(1.0));
        let rho_a = float::exp(-alt / a.aerosol_scale_height.max(1.0));
        let mu = a.sun_direction.dot(dir);
        let p_r = rayleigh_phase(mu);
        let p_a = henyey_greenstein(a.aerosol_g, mu);
        for c in 0..3 {
            let sr = a.rayleigh_beta[c] * rho_r;
            let sa = a.aerosol_beta[c] * rho_a;
            let sun_e = a.sun_lux * f64::from(a.sun_color[c]);
            let sky_l = a.sky_nits * 0.85 * f64::from(a.sky_color[c]);
            out.in_scatter[c] += sun_e * (sr * p_r + sa * p_a) + (sr + sa) * sky_l;
        }
    }
    out
}

/// Integrates one injected froxel column front-to-back across `0..froxels.slices`
/// (the exact `f64` reference of `air_integrate.frag` and `air_integrate.wgsl`).
pub fn froxel_integrate_column(
    froxels: &Froxels,
    atmosphere: Option<&Atmosphere>,
    eye: Vec3,
    dir: Vec3,
    origin_y: f64,
    injected: &[FroxelSample],
) -> Vec<FroxelIntegrated> {
    let n = (froxels.slices as usize).min(injected.len());
    let mut out = Vec::with_capacity(n);
    let atmos = atmosphere.filter(|a| a.is_active());
    let mut in_scatter = [0.0; 3];
    let mut t_rgb = [1.0; 3];
    let mut t_media = 1.0;
    for (k, cell) in injected.iter().take(n).enumerate() {
        let (z0, z1) = froxels.slice_bounds(k as u32);
        let dt = (z1 - z0).max(0.0);
        let mut sigma_t = [cell.extinction; 3];
        if let Some(a) = atmos {
            let alt = (eye.y + dir.y * 0.5 * (z0 + z1) + origin_y).max(0.0);
            let rho_r = float::exp(-alt / a.rayleigh_scale_height.max(1.0));
            let rho_a = float::exp(-alt / a.aerosol_scale_height.max(1.0));
            for (c, st) in sigma_t.iter_mut().enumerate() {
                *st += a.rayleigh_beta[c] * rho_r + a.aerosol_beta[c] * rho_a;
            }
        }
        for c in 0..3 {
            let through = transmittance(sigma_t[c], dt);
            let gathered = if sigma_t[c] > 1e-12 {
                (1.0 - through) / sigma_t[c]
            } else {
                dt
            };
            in_scatter[c] += t_rgb[c] * cell.in_scatter[c] * gathered;
            t_rgb[c] *= through;
        }
        t_media *= transmittance(cell.extinction, dt);
        out.push(FroxelIntegrated {
            in_scatter,
            transmittance: t_media,
            total_transmittance: t_rgb,
        });
    }
    out
}

/// Looks up one integrated froxel column at ray distance `depth` by lerping
/// between its two bounding depth slices (matching `air.frag` and `air.wgsl`).
pub fn froxel_lookup_column(
    froxels: &Froxels,
    integrated: &[FroxelIntegrated],
    depth: f64,
) -> ScatterRgb {
    if integrated.is_empty() || depth <= 0.0 {
        return ScatterRgb::CLEAR;
    }
    let d = depth.min(froxels.far);
    let (_, z1_0) = froxels.slice_bounds(0);
    if d <= z1_0 {
        let f = (d / z1_0.max(1e-12)).clamp(0.0, 1.0);
        let hi = integrated[0];
        return ScatterRgb {
            in_scatter: [
                hi.in_scatter[0] * f,
                hi.in_scatter[1] * f,
                hi.in_scatter[2] * f,
            ],
            transmittance: [
                1.0 + (hi.total_transmittance[0] - 1.0) * f,
                1.0 + (hi.total_transmittance[1] - 1.0) * f,
                1.0 + (hi.total_transmittance[2] - 1.0) * f,
            ],
        };
    }
    let kf = froxels.depth_to_slice(d);
    let last = integrated.len() - 1;
    let idx = (kf - 1.0).max(0.0).min(last as f64);
    let s0 = (float::floor(idx) as usize).min(last);
    let s1 = (s0 + 1).min(last);
    if s0 == s1 {
        let c = integrated[s0];
        return ScatterRgb {
            in_scatter: c.in_scatter,
            transmittance: c.total_transmittance,
        };
    }
    let (_, z_lo) = froxels.slice_bounds(s0 as u32);
    let (_, z_hi) = froxels.slice_bounds(s1 as u32);
    let f = ((d - z_lo) / (z_hi - z_lo).max(1e-12)).clamp(0.0, 1.0);
    let a = integrated[s0];
    let b = integrated[s1];
    ScatterRgb {
        in_scatter: [
            a.in_scatter[0] + (b.in_scatter[0] - a.in_scatter[0]) * f,
            a.in_scatter[1] + (b.in_scatter[1] - a.in_scatter[1]) * f,
            a.in_scatter[2] + (b.in_scatter[2] - a.in_scatter[2]) * f,
        ],
        transmittance: [
            a.total_transmittance[0] + (b.total_transmittance[0] - a.total_transmittance[0]) * f,
            a.total_transmittance[1] + (b.total_transmittance[1] - a.total_transmittance[1]) * f,
            a.total_transmittance[2] + (b.total_transmittance[2] - a.total_transmittance[2]) * f,
        ],
    }
}

/// Runs the three-stage CPU froxel volume reference (inject → integrate →
/// lookup-ready volume) in `f64` for every cell of `froxels`, using `jitter`
/// in `[0, 1)` inside each slice.
#[allow(clippy::too_many_arguments)]
pub fn froxel_volume(
    medium: &Medium,
    atmosphere: Option<&Atmosphere>,
    lights: &[LightSource],
    shadows: &impl Fn(usize, Vec3) -> f64,
    camera: &FroxelCamera,
    froxels: &Froxels,
    jitter: f64,
) -> FroxelVolume {
    let total = froxels.count() as usize;
    let mut integrated = Vec::with_capacity(total);
    let mut evals: u64 = 0;
    let j = jitter.clamp(0.0, 1.0);
    let mut col_injected = Vec::with_capacity(froxels.slices as usize);
    for row in 0..froxels.rows {
        let v = (f64::from(row) + 0.5) / f64::from(froxels.rows.max(1));
        for col in 0..froxels.columns {
            let u = (f64::from(col) + 0.5) / f64::from(froxels.columns.max(1));
            let hit =
                camera
                    .inv_view_proj
                    .transform_point(Vec3::new(u * 2.0 - 1.0, v * 2.0 - 1.0, 1.0));
            let dir = (hit - camera.eye)
                .normalize()
                .unwrap_or(Vec3::new(0.0, 0.0, -1.0));
            col_injected.clear();
            for s in 0..froxels.slices {
                let (z0, z1) = froxels.slice_bounds(s);
                let z = z0 + j * (z1 - z0);
                let x = camera.eye + dir * z;
                col_injected.push(froxel_inject_cell(
                    medium,
                    atmosphere,
                    lights,
                    camera.ambient_lux,
                    camera.origin_y,
                    x,
                    dir,
                    shadows,
                ));
                evals += 1;
            }
            let col_int = froxel_integrate_column(
                froxels,
                atmosphere,
                camera.eye,
                dir,
                camera.origin_y,
                &col_injected,
            );
            integrated.extend_from_slice(&col_int);
        }
    }
    FroxelVolume {
        froxels: *froxels,
        integrated,
        source_evaluations: evals,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::OrbitCamera;
    use crate::media::{
        march, march_atmosphere, DensityVolume, FROXEL_ATLAS_HEIGHT, FROXEL_ATLAS_WIDTH,
        FROXEL_VOL_COLUMNS, FROXEL_VOL_ROWS, FROXEL_VOL_SLICES,
    };

    fn test_camera(eye: Vec3, target: Vec3, far: f64) -> FroxelCamera {
        let forward = (target - eye).normalize().unwrap();
        let cam = OrbitCamera {
            target,
            yaw: (-forward.x).atan2(-forward.z),
            pitch: (-forward.y).asin(),
            distance: (eye - target).length().max(1.0),
            far,
            ..OrbitCamera::default()
        };
        let vp = cam.view_projection(16.0 / 9.0);
        FroxelCamera {
            eye: cam.eye(),
            inv_view_proj: vp.inverse().unwrap(),
            origin_y: 0.0,
            ambient_lux: 0.0,
        }
    }

    fn rel_err(a: f64, b: f64) -> f64 {
        (a - b).abs() / b.abs().max(1e-12)
    }

    /// Plan acceptance value (`froxel_volume_matches_reference_march_in_even_fog <= 0.03`):
    /// froxel volume in-scatter and transmittance stay within 3% of `media::march` in σ = 0.1 /m fog.
    #[test]
    fn froxel_volume_matches_reference_march_in_even_fog() {
        let mut medium = Medium::fog(0.1);
        medium.g = 0.35;
        medium.far = 40.0;
        let sun = LightSource::Sun {
            direction: Vec3::new(0.4, 0.8, 0.4).normalize().unwrap(),
            lux: 60_000.0,
            color: [1.0, 0.96, 0.9],
        };
        let lights = [sun];
        let mut froxels = Froxels::volume(40.0);
        froxels.columns = 5;
        froxels.rows = 3;
        let cam = test_camera(Vec3::new(0.0, 1.6, 5.0), Vec3::new(0.0, 1.6, 0.0), 80.0);
        let vol = froxel_volume(&medium, None, &lights, &|_, _| 1.0, &cam, &froxels, 0.5);

        let center_dir = (cam.inv_view_proj.transform_point(Vec3::new(0.0, 0.0, 1.0)) - cam.eye)
            .normalize()
            .unwrap();
        let ref_froxels = Froxels {
            columns: 1,
            rows: 1,
            slices: 64,
            near: froxels.near,
            far: froxels.far,
        };
        for depth in [3.0, 10.0, 22.0, 35.0] {
            let got = vol.lookup(0.5, 0.5, depth);
            let ref_m = march(
                &medium,
                &ref_froxels,
                cam.eye,
                center_dir,
                depth,
                0.5,
                |x| light_source_term(&lights[0], x, center_dir, medium.g, 1.0),
            );
            let expected_r = ref_m.in_scatter * f64::from(1.0f32);
            let err_s = rel_err(got.in_scatter[0], expected_r);
            let err_t = rel_err(got.transmittance[0], ref_m.transmittance);
            assert!(
                err_s <= 0.03,
                "depth={depth}: in-scatter rel_err {err_s:.4} > 0.03 (got={}, ref={expected_r})",
                got.in_scatter[0]
            );
            assert!(
                err_t <= 0.03,
                "depth={depth}: transmittance rel_err {err_t:.4} > 0.03 (got={}, ref={})",
                got.transmittance[0],
                ref_m.transmittance
            );
        }
    }

    /// Plan acceptance value (`froxel_volume_matches_reference_march_atmosphere <= 0.03`):
    /// froxel volume matches `march_atmosphere` per RGB channel within 3% at 8 km.
    #[test]
    fn froxel_volume_matches_reference_march_atmosphere() {
        let medium = Medium::default();
        let atmos = Atmosphere::from_optical_depths(
            [0.058, 0.135, 0.331],
            [0.045, 0.052, 0.062],
            2.2,
            Vec3::new(0.5, 0.35, -0.78).normalize().unwrap(),
            [1.0, 0.94, 0.86],
            75_000.0,
            [0.52, 0.72, 1.0],
            3_500.0,
        );
        let mut froxels = Froxels::volume(8_000.0);
        froxels.columns = 5;
        froxels.rows = 3;
        let cam = test_camera(
            Vec3::new(0.0, 20.0, 0.0),
            Vec3::new(0.0, 20.0, -500.0),
            12_000.0,
        );
        let vol = froxel_volume(&medium, Some(&atmos), &[], &|_, _| 1.0, &cam, &froxels, 0.5);
        let dir = (cam.inv_view_proj.transform_point(Vec3::new(0.0, 0.0, 1.0)) - cam.eye)
            .normalize()
            .unwrap();
        let got = vol.lookup(0.5, 0.5, 8_000.0);
        let reference = march_atmosphere(
            &medium,
            Some(&atmos),
            &froxels,
            cam.eye,
            dir,
            8_000.0,
            0.5,
            |_| [0.0; 3],
        );
        for c in 0..3 {
            let err_s = rel_err(got.in_scatter[c], reference.in_scatter[c]);
            let err_t = rel_err(got.transmittance[c], reference.transmittance[c]);
            assert!(
                err_s <= 0.03,
                "channel {c}: in_scatter rel_err {err_s:.5} > 0.03"
            );
            assert!(
                err_t <= 0.03,
                "channel {c}: transmittance rel_err {err_t:.5} > 0.03"
            );
        }
    }

    /// Plan acceptance value (`froxel_shadowed_air_scatters_no_light == 0 ± 1e-9`):
    /// a froxel cell in full shadow scatters zero light from the occluded source while preserving extinction.
    #[test]
    fn froxel_shadowed_air_scatters_no_light() {
        let medium = Medium::fog(0.08);
        let sun = LightSource::Sun {
            direction: Vec3::new(0.6, 0.7, 0.3).normalize().unwrap(),
            lux: 80_000.0,
            color: [1.0, 1.0, 1.0],
        };
        let cell = froxel_inject_cell(
            &medium,
            None,
            &[sun],
            0.0,
            0.0,
            Vec3::new(1.0, 1.5, -2.0),
            Vec3::new(0.0, 0.0, -1.0),
            &|_, _| 0.0,
        );
        for c in 0..3 {
            assert!(
                cell.in_scatter[c].abs() <= 1e-9,
                "shadowed froxel scattered {}",
                cell.in_scatter[c]
            );
        }
        assert!((cell.extinction - (medium.scattering + medium.absorption)).abs() < 1e-12);
    }

    /// Plan acceptance value (`froxel_source_evaluations_per_frame <= 1.0e6`):
    /// the fixed 160 × 90 × 64 froxel grid evaluates exactly 921,600 cells per frame.
    #[test]
    fn froxel_source_evaluations_per_frame() {
        let froxels = Froxels::volume(40.0);
        assert_eq!(froxels.columns, FROXEL_VOL_COLUMNS);
        assert_eq!(froxels.rows, FROXEL_VOL_ROWS);
        assert_eq!(froxels.slices, FROXEL_VOL_SLICES);
        assert_eq!(froxels.atlas_tiles(), (8, 8));
        assert_eq!(
            froxels.atlas_size(),
            (FROXEL_ATLAS_WIDTH, FROXEL_ATLAS_HEIGHT)
        );
        assert_eq!(froxels.atlas_uniform(), [160.0, 90.0, 8.0, 8.0]);
        assert_eq!(froxels.count(), 921_600);
        assert!(froxels.count() <= 1_000_000);

        let mut small = froxels;
        small.columns = 8;
        small.rows = 6;
        let cam = test_camera(Vec3::new(0.0, 1.5, 4.0), Vec3::new(0.0, 1.5, 0.0), 40.0);
        let vol = froxel_volume(
            &Medium::default(),
            None,
            &[],
            &|_, _| 1.0,
            &cam,
            &small,
            0.5,
        );
        assert_eq!(vol.source_evaluations, small.count());
    }

    /// Verifies half-texel clamped atlas UVs, inverse depth-to-slice bounds, empty-column lookup, and density-volume bulb attenuation.
    #[test]
    fn froxel_atlas_uv_bounds_and_lookup_edge_cases() {
        let f = Froxels::volume(32.0);
        let uv0 = f.atlas_uv(0.0, 0.0, 0);
        let uv_last = f.atlas_uv(160.0, 90.0, 99);
        assert!(uv0[0] > 0.0 && uv0[0] < 1.0 / 8.0);
        assert!(uv0[1] > 0.0 && uv0[1] < 1.0 / 8.0);
        assert!(uv_last[0] > 7.0 / 8.0 && uv_last[0] < 1.0);
        assert!(uv_last[1] > 7.0 / 8.0 && uv_last[1] < 1.0);

        assert_eq!(f.depth_to_slice(0.0), 0.0);
        assert_eq!(f.depth_to_slice(f.near), 0.0);
        assert!((f.depth_to_slice(f.far) - f64::from(f.slices)).abs() < 1e-9);
        assert_eq!(froxel_lookup_column(&f, &[], 5.0), ScatterRgb::CLEAR);

        let mut medium = Medium::dust(0.05);
        medium.density = 0.0;
        medium.volumes.push(DensityVolume {
            min: Vec3::new(-2.0, 0.0, -4.0),
            max: Vec3::new(2.0, 3.0, 0.0),
            density: 1.0,
        });
        let bulb = LightSource::Point {
            position: Vec3::new(0.0, 2.0, -2.0),
            lumens: 1_600.0,
            range: 12.0,
            color: [1.0, 0.9, 0.7],
        };
        let near_cell = froxel_inject_cell(
            &medium,
            None,
            &[bulb],
            0.0,
            0.0,
            Vec3::new(0.0, 1.0, -2.0),
            Vec3::new(0.0, 0.0, -1.0),
            &|_, _| 1.0,
        );
        let outside_cell = froxel_inject_cell(
            &medium,
            None,
            &[bulb],
            0.0,
            0.0,
            Vec3::new(5.0, 1.0, -2.0),
            Vec3::new(0.0, 0.0, -1.0),
            &|_, _| 1.0,
        );
        assert!(near_cell.in_scatter[0] > 0.0);
        assert_eq!(outside_cell.in_scatter, [0.0; 3]);
        assert_eq!(outside_cell.extinction, 0.0);
    }
}
