//! Volumetric cloud compositing over clear-sky radiance for [`crate::SkyIbl`]
//! and legacy uniform-strip GGX octahedral prefiltering used by `.sbbake`
//! reflection probes.

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_math::{float, Vec3};

use crate::brdf::PI;
use crate::clouds::{
    intersect_slab, multiple_scatter_octaves, CloudLayer, CloudNoiseVolume,
    MULTIPLE_SCATTER_OCTAVES,
};
use crate::ibl_pyramid::{van_der_corput, wrap_oct_border};
use crate::pathtrace::basis;
use crate::probes::oct_decode;

/// Evaluates clear-sky radiance `sky_eval(dir)` composited with an optional
/// active volumetric [`CloudLayer`] + [`CloudNoiseVolume`], matching the colour
/// and multiple-scattering model of `clouds.frag`.
#[inline]
pub fn sky_radiance_with_clouds(
    dir: Vec3,
    sky_eval: &impl Fn(Vec3) -> [f64; 3],
    clouds: Option<(&CloudLayer, &CloudNoiseVolume)>,
) -> [f64; 3] {
    let sky = sky_eval(dir);
    let Some((layer, volume)) = clouds else {
        return sky;
    };
    composite_clouds_over_sky(dir, sky, layer, volume)
}

#[inline(never)]
fn composite_clouds_over_sky(
    dir: Vec3,
    sky: [f64; 3],
    layer: &CloudLayer,
    volume: &CloudNoiseVolume,
) -> [f64; 3] {
    if !layer.is_active() || dir.y <= 0.015 {
        return sky;
    }
    let Some((t_enter, t_exit)) =
        intersect_slab(Vec3::ZERO, dir, layer.base_m, layer.top_m, 28_000.0)
    else {
        return sky;
    };
    const STEPS: usize = 6;
    const LIGHT_STEPS: usize = 2;
    let t_end = t_exit.min(t_enter + 22_000.0);
    if t_end <= t_enter {
        return sky;
    }
    let dt = (t_end - t_enter) / STEPS as f64;
    let thickness = layer.thickness_m().max(100.0);
    let light_step = (thickness * 0.30).max(60.0);
    let sun = layer.sun_direction.normalize().unwrap_or(Vec3::Y);
    let cos_theta = sun.dot(dir);
    let sun_vis = ((sun.y + 0.08) / 0.12).clamp(0.0, 1.0);
    let sun_vis = sun_vis * sun_vis * (3.0 - 2.0 * sun_vis);
    let cover = layer.cover.clamp(0.0, 1.0);
    let base_dark = (0.28 + (0.14 - 0.28) * cover)
        * if layer.kind == crate::clouds::CloudType::Cumulonimbus {
            0.60
        } else {
            1.0
        };
    let sun_col = layer.sun_color.map(f64::from);
    let sky_col = layer.sky_color.map(f64::from);

    let mut in_scatter = [0.0f64; 3];
    let mut trans = 1.0f64;
    for i in 0..STEPS {
        if trans < 0.02 {
            break;
        }
        let t = t_enter + (i as f64 + 0.5) * dt;
        let p = dir * t;
        let sigma_t = layer.extinction_at(p, volume);
        if sigma_t <= 1e-6 {
            continue;
        }
        let mut tau_sun = 0.0;
        for j in 0..LIGHT_STEPS {
            let lp = p + sun * ((j as f64 + 0.5) * light_step);
            if lp.y > layer.top_m || lp.y < layer.base_m {
                break;
            }
            tau_sun += layer.extinction_at(lp, volume) * light_step;
        }
        let ms = multiple_scatter_octaves(tau_sun, cos_theta, MULTIPLE_SCATTER_OCTAVES);
        let powder = 1.0 - 0.32 * float::exp(-2.0 * tau_sun);
        let light_term = ms * (1.0 + (powder - 1.0) * 0.55);
        let h = ((p.y - layer.base_m) / thickness).clamp(0.0, 1.0);
        let amb_h = base_dark + (1.15 - base_dark) * float::powf(h, 0.72);

        let step_t = float::exp(-sigma_t * dt);
        let integ = (1.0 - step_t) / sigma_t.max(1e-6);
        let w = trans * sigma_t * integ;
        for k in 0..3 {
            let direct = sun_col[k] * (layer.sun_lux * sun_vis * light_term * 3.4);
            let sky_amb = amb_h * (1.0 + (sky_col[k] - 1.0) * 0.30) * layer.sky_nits;
            in_scatter[k] += w * (direct + sky_amb);
        }
        trans *= step_t;
    }
    core::array::from_fn(|k| sky[k] * trans + in_scatter[k])
}

/// Prefilters `eval(dir)` into a uniform horizontal strip of `mip_count` GGX
/// roughness octahedral tiles (kept for baked `.sbbake` reflection probes).
pub(crate) fn prefilter_ggx_octahedral(
    eval: &impl Fn(Vec3) -> [f64; 3],
    mip_count: u32,
    inner: u32,
) -> Vec<f32> {
    let tile = inner + 2;
    let width = (mip_count * tile) as usize;
    let height = tile as usize;
    let mut out = vec![0.0f32; width * height * 4];

    for mip in 0..mip_count {
        let roughness = if mip_count <= 1 {
            0.0
        } else {
            f64::from(mip) / f64::from(mip_count - 1)
        };
        let a = (roughness * roughness).max(1e-4);
        let a2 = a * a;
        let samples: u32 = if mip == 0 { 1 } else { 16 };
        let base_x = (mip * tile) as usize;

        for iy in 0..inner {
            for ix in 0..inner {
                let u = ((f64::from(ix) + 0.5) / f64::from(inner)) * 2.0 - 1.0;
                let v = ((f64::from(iy) + 0.5) / f64::from(inner)) * 2.0 - 1.0;
                let r = oct_decode([u, v]);
                let color = if mip == 0 {
                    eval(r)
                } else {
                    let (t, b) = basis(r);
                    let mut sum = [0.0f64; 3];
                    let mut w_sum = 0.0;
                    for s in 0..samples {
                        let u1 = (f64::from(s) + 0.5) / f64::from(samples);
                        let u2 = van_der_corput(s);
                        let cos_h =
                            float::sqrt(((1.0 - u1) / (1.0 + (a2 - 1.0) * u1)).clamp(0.0, 1.0));
                        let sin_h = float::sqrt((1.0 - cos_h * cos_h).max(0.0));
                        let (sp, cp) = float::sin_cos(2.0 * PI * u2);
                        let h = t * (sin_h * cp) + b * (sin_h * sp) + r * cos_h;
                        let l = h * (2.0 * r.dot(h)) - r;
                        let nl = r.dot(l);
                        if nl > 0.0 {
                            let rad = eval(l);
                            sum[0] += rad[0] * nl;
                            sum[1] += rad[1] * nl;
                            sum[2] += rad[2] * nl;
                            w_sum += nl;
                        }
                    }
                    if w_sum > 1e-12 {
                        [sum[0] / w_sum, sum[1] / w_sum, sum[2] / w_sum]
                    } else {
                        eval(r)
                    }
                };
                let dst = ((iy as usize + 1) * width + base_x + ix as usize + 1) * 4;
                out[dst] = color[0] as f32;
                out[dst + 1] = color[1] as f32;
                out[dst + 2] = color[2] as f32;
                out[dst + 3] = 1.0;
            }
        }
        wrap_oct_border(&mut out, width, base_x, 0, inner as usize);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `sky_radiance_with_clouds` returns clear sky unchanged when clouds are
    /// absent, inactive, or below the horizon, and composites bright sunlit
    /// cloud in-scattering above the horizon when an active cloud deck is present.
    #[test]
    fn sky_radiance_with_clouds_composites_active_deck_only_above_horizon() {
        let blue = [500.0, 1200.0, 3200.0];
        let clear = |_| blue;
        assert_eq!(sky_radiance_with_clouds(Vec3::Y, &clear, None), blue);

        let vol = CloudNoiseVolume::generate(0xC10D_1234, 16);
        let mut inactive = CloudLayer::cumulus(900.0, 0.0);
        inactive.sun_direction = Vec3::new(0.4, 0.8, 0.4).normalize().unwrap();
        assert_eq!(
            sky_radiance_with_clouds(Vec3::Y, &clear, Some((&inactive, &vol))),
            blue
        );

        let mut overcast = CloudLayer::cumulus(850.0, 0.85);
        overcast.sun_direction = Vec3::new(0.3, 0.85, 0.4).normalize().unwrap();
        overcast.sun_lux = 55_000.0;
        overcast.sky_nits = 3_000.0;
        // Below horizon is never modified by the upper cloud slab.
        assert_eq!(
            sky_radiance_with_clouds(-Vec3::Y, &clear, Some((&overcast, &vol))),
            blue
        );
        // Searching across upper-hemisphere directions hits sunlit clouds that
        // shift colour away from pure clear blue (higher red/blue ratio).
        let mut hit_cloud = false;
        for iz in -3..=3 {
            for ix in -3..=3 {
                let d = Vec3::new(ix as f64 * 0.25, 0.65, iz as f64 * 0.25)
                    .normalize()
                    .unwrap();
                let rad = sky_radiance_with_clouds(d, &clear, Some((&overcast, &vol)));
                if (rad[0] - blue[0]).abs() > 50.0 {
                    hit_cloud = true;
                }
                assert!(rad.iter().all(|v| v.is_finite() && *v >= 0.0));
            }
        }
        assert!(
            hit_cloud,
            "active cloud deck must modulate upper-sky radiance"
        );
    }
}
