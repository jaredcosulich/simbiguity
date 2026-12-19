//! CPU reference volumetric ray-marching and ground cloud-shadow projection
//! matching `site/js/shaders/clouds.frag` and `site/js/shaders/cloud_shadow.frag`.

use simbiguity_math::{float, Vec3};

use crate::cloud_lighting::{
    clamp01, cloud_transmittance, multiple_scatter_octaves, MULTIPLE_SCATTER_OCTAVES,
};
use crate::cloud_volumes::CloudNoiseVolume;
use crate::clouds::CloudLayer;
use crate::media::Scatter;

/// Ray–slab intersection distances `(t_enter, t_exit)` for a ray leaving `eye`
/// along unit `dir` against the horizontal altitude band `[base_m, top_m]`,
/// capped at `max_dist`. Returns `None` if the ray misses the band.
pub fn intersect_slab(
    eye: Vec3,
    dir: Vec3,
    base_m: f64,
    top_m: f64,
    max_dist: f64,
) -> Option<(f64, f64)> {
    if top_m <= base_m || max_dist <= 0.0 {
        return None;
    }
    let (t0, t1) = if float::abs(dir.y) < 1e-6 {
        if eye.y >= base_m && eye.y <= top_m {
            (0.0, max_dist)
        } else {
            return None;
        }
    } else {
        let ta = (base_m - eye.y) / dir.y;
        let tb = (top_m - eye.y) / dir.y;
        if ta < tb {
            (ta, tb)
        } else {
            (tb, ta)
        }
    };
    let enter = t0.max(0.0);
    let exit = t1.min(max_dist);
    if exit > enter {
        Some((enter, exit))
    } else {
        None
    }
}

/// CPU reference of `site/js/shaders/clouds.frag`: marches one ray through
/// `layer` in `steps` fixed steps, evaluating Wrenninge multiple scattering
/// along 6-step shadow rays toward the sun.
pub fn march_cloud_ray(
    layer: &CloudLayer,
    volume: &CloudNoiseVolume,
    eye: Vec3,
    dir: Vec3,
    max_dist: f64,
    steps: usize,
) -> Scatter {
    if !layer.is_active() || steps == 0 {
        return Scatter::CLEAR;
    }
    let Some((t_enter, t_exit)) = intersect_slab(eye, dir, layer.base_m, layer.top_m, max_dist)
    else {
        return Scatter::CLEAR;
    };
    let sun = layer.sun_direction.normalize().unwrap_or(Vec3::Y);
    let cos_theta = sun.dot(dir);
    let dt = (t_exit - t_enter) / steps as f64;
    let light_step = (layer.thickness_m() * 0.14).max(30.0);

    let mut out = Scatter::CLEAR;
    for i in 0..steps {
        if out.transmittance < 0.01 {
            break;
        }
        let t = t_enter + (i as f64 + 0.5) * dt;
        let p = eye + dir * t;
        let sigma_t = layer.extinction_at(p, volume);
        if sigma_t <= 1e-6 {
            continue;
        }
        // Light march toward the sun.
        let mut tau_sun = 0.0;
        for j in 0..6 {
            let lp = p + sun * ((j as f64 + 0.5) * light_step);
            if lp.y > layer.top_m || lp.y < layer.base_m {
                break;
            }
            tau_sun += layer.extinction_at(lp, volume) * light_step;
        }
        let scatter_sun =
            layer.sun_lux * multiple_scatter_octaves(tau_sun, cos_theta, MULTIPLE_SCATTER_OCTAVES);
        let h = clamp01((p.y - layer.base_m) / layer.thickness_m().max(1.0));
        let ambient = layer.sky_nits * (0.25 + 0.55 * h);
        let source = scatter_sun + ambient;

        let step_t = cloud_transmittance(sigma_t, dt);
        let integ = (1.0 - step_t) / sigma_t;
        out.in_scatter += out.transmittance * sigma_t * source * integ;
        out.transmittance *= step_t;
    }
    out
}

/// Transmittance of sunlight through `layer` reaching ground point `ground_pos`
/// (`1.0` = clear sun, `0.0` = full cloud shadow).
pub fn sun_shadow_at(layer: &CloudLayer, volume: &CloudNoiseVolume, ground_pos: Vec3) -> f64 {
    if !layer.is_active() {
        return 1.0;
    }
    let mut sun = layer.sun_direction.normalize().unwrap_or(Vec3::Y);
    // Keep shadow rays rising steeply enough to cross the layer cleanly even
    // near sunset.
    if sun.y < 0.2 {
        sun = Vec3::new(sun.x, 0.2, sun.z).normalize().unwrap_or(Vec3::Y);
    }
    let Some((t0, t1)) = intersect_slab(ground_pos, sun, layer.base_m, layer.top_m, 40_000.0)
    else {
        return 1.0;
    };
    const STEPS: usize = 8;
    let dt = (t1 - t0) / STEPS as f64;
    let mut tau = 0.0;
    for i in 0..STEPS {
        let p = ground_pos + sun * (t0 + (i as f64 + 0.5) * dt);
        tau += layer.extinction_at(p, volume) * dt;
    }
    cloud_transmittance(tau, 1.0)
}

/// Mean cloud-shaded ground fraction (`0..=1`) over a `grid × grid` patch of
/// width `span_m` centred at the origin: `mean(1 − T_sun)`.
pub fn shaded_ground_fraction(
    layer: &CloudLayer,
    volume: &CloudNoiseVolume,
    grid: usize,
    span_m: f64,
) -> f64 {
    let n = grid.max(1);
    let mut sum = 0.0;
    let step = span_m / n as f64;
    let half = 0.5 * span_m;
    for j in 0..n {
        let z = -half + (j as f64 + 0.5) * step;
        for i in 0..n {
            let x = -half + (i as f64 + 0.5) * step;
            let t = sun_shadow_at(layer, volume, Vec3::new(x, 0.0, z));
            sum += 1.0 - t;
        }
    }
    sum / (n * n) as f64
}
