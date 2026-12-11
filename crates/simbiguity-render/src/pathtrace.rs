//! A reference path tracer: the slow, simple, right answer the probes
//! ([`crate::probes`]) are checked against.
//!
//! To know how much light reaches a point, follow light backwards: fire a
//! ray from the point, see what it hits, and ask what light leaves *that*
//! surface toward us, which means firing another ray from there, and so
//! on. Average many such random paths and the answer converges on the
//! truth (Kajiya's rendering equation, solved by Monte Carlo).
//!
//! Two tricks keep it from taking all day, both exact on average:
//!
//! - **Cosine-weighted sampling.** A matte (Lambertian) surface scatters
//!   most light near its normal, so pick directions with probability ∝
//!   cos θ. The cosine then cancels: each bounce simply multiplies by the
//!   albedo.
//! - **Next-event estimation.** A point lamp is too small for a random
//!   ray ever to hit, so at every bounce ask each lamp directly, with a
//!   shadow ray ([`GiScene::direct`]).
//! - **Russian roulette.** After a few bounces, continue a path only with
//!   probability `p` (and count it `1/p` times when it does), so paths end
//!   without biasing the sum.
//!
//! It sees the world exactly as the probes do ([`GiScene`]), so any
//! difference between them is the probes' own error. It is for tests and
//! offline tools, never the browser: thousands of rays per point.

use simbiguity_core::Rng;
use simbiguity_math::{float, Vec3};

use crate::probes::{GiScene, EPSILON};
pub use crate::trace::{
    balance_heuristic, ggx_vndf_aniso_pdf, power_heuristic, sample_ggx_vndf_aniso, smith_g1_aniso,
    trace_radiance, trace_radiance_with, Bsdf, BsdfSample, DirectStrategy, PhotoRenderer,
    SphereLight, TraceHit, TraceMaterial, TraceScene, TraceTriangle,
};

/// Bounces always followed before Russian roulette may end a path.
pub const MIN_BOUNCES: usize = 3;
/// No path goes further than this.
pub const MAX_BOUNCES: usize = 64;
/// How far a ray looks, metres.
pub const MAX_DISTANCE: f64 = 1.0e4;

/// Two unit vectors perpendicular to unit `n` and to each other.
pub fn basis(n: Vec3) -> (Vec3, Vec3) {
    let helper = if float::abs(n.x) < 0.9 {
        Vec3::X
    } else {
        Vec3::Y
    };
    let t = n.cross(helper).normalize().unwrap_or(Vec3::Z);
    (t, n.cross(t))
}

/// A direction on the hemisphere around unit `n`, chosen with probability
/// ∝ cos θ from uniform `(u1, u2) ∈ [0, 1)²` (Malley's method).
pub fn cosine_direction_uv(n: Vec3, u1: f64, u2: f64) -> Vec3 {
    let r = float::sqrt(u1.clamp(0.0, 1.0));
    let (s, c) = float::sin_cos(2.0 * core::f64::consts::PI * u2);
    let (t, b) = basis(n);
    let up = float::sqrt((1.0 - u1.clamp(0.0, 1.0)).max(0.0));
    (t * (r * c) + b * (r * s) + n * up)
        .normalize()
        .unwrap_or(n)
}

/// A direction on the hemisphere around unit `n`, chosen with probability
/// ∝ cos θ (Malley's method: pick a point evenly on the unit disc, then
/// lift it onto the hemisphere).
pub fn cosine_direction(n: Vec3, rng: &mut Rng) -> Vec3 {
    let (u1, u2) = (rng.next_f64(), rng.next_f64());
    cosine_direction_uv(n, u1, u2)
}

/// Radiance arriving at `origin` from unit direction `dir` (nits): one
/// random path's estimate.
pub fn radiance(scene: &GiScene, origin: Vec3, dir: Vec3, rng: &mut Rng) -> [f64; 3] {
    let mut total = [0.0; 3];
    let mut weight = [1.0; 3];
    let (mut from, mut toward) = (origin, dir);
    for bounce in 0..MAX_BOUNCES {
        let Some(hit) = scene.cast(from, toward, MAX_DISTANCE) else {
            for c in 0..3 {
                total[c] += weight[c] * scene.sky[c];
            }
            break;
        };
        if hit.inside {
            break;
        }
        let b = &scene.boxes[hit.index];
        let direct = scene.direct(hit.point, hit.normal);
        for c in 0..3 {
            total[c] +=
                weight[c] * (b.emission[c] + b.albedo[c] / core::f64::consts::PI * direct[c]);
            weight[c] *= b.albedo[c];
        }
        if bounce + 1 >= MIN_BOUNCES {
            let keep = weight[0].max(weight[1]).max(weight[2]).min(0.95);
            if keep <= 0.0 || rng.next_f64() >= keep {
                break;
            }
            for w in weight.iter_mut() {
                *w /= keep;
            }
        }
        from = hit.point + hit.normal * EPSILON;
        toward = cosine_direction(hit.normal, rng);
    }
    total
}

/// Light arriving at `point` on a surface facing `normal`, lux per
/// channel: the lamps' direct light (exact) plus `samples` cosine-weighted
/// paths for everything else. With cosine sampling, irradiance is simply
/// π × the mean radiance of the paths.
pub fn irradiance(
    scene: &GiScene,
    point: Vec3,
    normal: Vec3,
    samples: usize,
    seed: u64,
) -> [f64; 3] {
    let mut rng = Rng::new(seed);
    let from = point + normal * EPSILON;
    let mut sum = [0.0; 3];
    let n = samples.max(1);
    for _ in 0..n {
        let dir = cosine_direction(normal, &mut rng);
        let l = radiance(scene, from, dir, &mut rng);
        for c in 0..3 {
            sum[c] += l[c];
        }
    }
    let direct = scene.direct(point, normal);
    let mut e = [0.0; 3];
    for c in 0..3 {
        e[c] = direct[c] + core::f64::consts::PI * sum[c] / n as f64;
    }
    e
}

/// Only the light that has bounced (or glowed) on its way to `point`:
/// [`irradiance`] without the lamps' direct light. This is the part the
/// probes are responsible for, since the shader computes the direct part
/// exactly.
pub fn indirect_irradiance(
    scene: &GiScene,
    point: Vec3,
    normal: Vec3,
    samples: usize,
    seed: u64,
) -> [f64; 3] {
    let e = irradiance(scene, point, normal, samples, seed);
    let d = scene.direct(point, normal);
    [e[0] - d[0], e[1] - d[1], e[2] - d[2]]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::probes::rooms::{closed, cornell};
    use alloc::vec::Vec;

    /// `basis` finishes a right-handed frame around any normal: three
    /// mutually perpendicular unit vectors, including for the axes
    /// themselves (where the helper axis has to switch).
    #[test]
    fn basis_is_orthonormal() {
        for n in [
            Vec3::X,
            Vec3::Y,
            Vec3::Z,
            Vec3::new(1.0, 2.0, -3.0).normalize().unwrap(),
        ] {
            let (t, b) = basis(n);
            assert!(float::abs(t.length() - 1.0) < 1e-12 && float::abs(b.length() - 1.0) < 1e-12);
            assert!(float::abs(t.dot(n)) < 1e-12 && float::abs(b.dot(n)) < 1e-12);
            assert!(float::abs(t.dot(b)) < 1e-12);
        }
    }

    /// Cosine-weighted directions stay on the normal's side and have the
    /// right average: for probability ∝ cos θ, the mean of cos θ is 2/3.
    #[test]
    fn cosine_directions_have_mean_cosine_two_thirds() {
        let mut rng = Rng::new(3);
        let n = Vec3::new(0.0, 1.0, 0.0);
        let count = 20_000;
        let mut total = 0.0;
        for _ in 0..count {
            let d = cosine_direction(n, &mut rng);
            let c = d.dot(n);
            assert!(c >= 0.0);
            total += c;
        }
        let mean = total / count as f64;
        assert!(float::abs(mean - 2.0 / 3.0) < 0.01, "{mean}");
    }

    /// The white furnace, solved by the path tracer: walls glowing at 1
    /// nit that reflect half the light give L = 1 / (1 − ½) = 2 nits
    /// everywhere, so irradiance π·L = 2π. Russian roulette ends paths at
    /// random but, weighted, gives the right answer on average.
    #[test]
    fn white_furnace_path_tracer_gives_two_pi() {
        let scene = closed([[0.5; 3]; 6], [1.0; 3], Vec::new());
        let e = irradiance(&scene, Vec3::new(1.0, 0.0, 1.0), Vec3::Y, 4000, 11);
        let truth = 2.0 * core::f64::consts::PI;
        for c in e {
            assert!(float::abs(c / truth - 1.0) < 0.03, "{}", c / truth);
        }
    }

    /// Black walls and no glow: nothing bounces, so the indirect light is
    /// exactly zero and the total is just the bulb's direct light.
    #[test]
    fn black_room_has_no_indirect_light() {
        let lamp = cornell().lights;
        let scene = closed([[0.0; 3]; 6], [0.0; 3], lamp);
        let at = (Vec3::new(1.0, 0.0, 1.0), Vec3::Y);
        assert_eq!(indirect_irradiance(&scene, at.0, at.1, 200, 1), [0.0; 3]);
        assert_eq!(
            irradiance(&scene, at.0, at.1, 200, 1),
            scene.direct(at.0, at.1)
        );
    }

    /// Light escaping into the open sees the sky: a floor under an empty
    /// sky of 1 nit receives π lux, the irradiance of a uniform hemisphere.
    #[test]
    fn open_sky_gives_pi_times_sky() {
        let mut scene = GiScene::new(Vec::new(), Vec::new());
        scene.sky = [1.0; 3];
        let e = irradiance(&scene, Vec3::new(0.0, 0.0, 0.0), Vec3::Y, 50, 5);
        assert!(float::abs(e[0] - core::f64::consts::PI) < 1e-9);
    }

    /// Same seed, same answer: the reference is deterministic, so a test
    /// built on it never flickers.
    #[test]
    fn same_seed_same_answer() {
        let s = cornell();
        let a = irradiance(&s, Vec3::new(1.0, 0.0, 1.0), Vec3::Y, 100, 9);
        let b = irradiance(&s, Vec3::new(1.0, 0.0, 1.0), Vec3::Y, 100, 9);
        assert_eq!(a, b);
    }

    /// Cosine-weighted hemisphere sampling from explicit `(u1, u2)` coordinates
    /// stays in the upper hemisphere around the normal and maps `(0, _)` to the
    /// normal itself.
    #[test]
    fn cosine_direction_uv_lies_in_hemisphere_around_normal() {
        let n = Vec3::new(0.0, 1.0, 0.0);
        let pole = cosine_direction_uv(n, 0.0, 0.0);
        assert!((pole - n).length() < 1e-12);
        for &u1 in &[0.1, 0.25, 0.5, 0.75, 0.95] {
            for &u2 in &[0.0, 0.25, 0.5, 0.75] {
                let d = cosine_direction_uv(n, u1, u2);
                assert!((d.length() - 1.0).abs() < 1e-9);
                assert!(d.dot(n) >= 0.0);
            }
        }
    }
}
