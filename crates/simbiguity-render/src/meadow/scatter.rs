//! Deterministic Thomas-process clumped grass scatter with exclusions and tint variation.

use alloc::vec::Vec;

use simbiguity_core::Rng;
use simbiguity_math::float::{clamp_f32, clamp_f64, floor, sin_cos, sqrt};
use simbiguity_math::{Quat, Vec3};

use crate::meadow::{MeadowExclusion, MeadowSpec};
use crate::scene::InstanceTransform;

/// Deterministic clumped meadow scatter driven by [`MeadowSpec`].
///
/// Places parent tussock centres uniformly across `[origin_xz, origin_xz + span_xz]`
/// and spawns jittered child clumps around each parent (wrapping modulo `span_xz`
/// so edge density matches the interior). Exclusions remove clumps inside tree
/// trunks or obstacles, `height_at(x, z)` grounds every clump on the terrain,
/// and per-clump colour variation plus `dry_tip_fraction` breaks visual uniformity.
pub fn scatter_meadow(
    spec: &MeadowSpec,
    height_at: impl Fn(f64, f64) -> f64,
    exclusions: &[MeadowExclusion],
) -> Vec<InstanceTransform> {
    scatter_meadow_dyn(spec, &height_at, exclusions)
}

#[inline(never)]
fn scatter_meadow_dyn(
    spec: &MeadowSpec,
    height_at: &dyn Fn(f64, f64) -> f64,
    exclusions: &[MeadowExclusion],
) -> Vec<InstanceTransform> {
    let target = spec.clump_count();
    if target == 0 {
        return Vec::new();
    }

    let ox = spec.origin_xz[0];
    let oz = spec.origin_xz[1];
    let sx = spec.span_xz[0].max(1e-6);
    let sz = spec.span_xz[1].max(1e-6);
    let h_min = spec.blade_height_m[0].min(spec.blade_height_m[1]).max(1e-4);
    let h_max = spec.blade_height_m[0]
        .max(spec.blade_height_m[1])
        .max(h_min);
    let dry_frac = clamp_f32(spec.dry_tip_fraction, 0.0, 1.0);
    let children = (spec.children_per_parent.max(1)) as usize;

    let mut rng = Rng::new(spec.seed);
    let mut out = Vec::with_capacity(target);

    // Allow bounded extra parent draws when exclusions reject some candidates so
    // non-excluded ground keeps its target density.
    let max_parents = target.div_ceil(children).saturating_mul(3).max(1);
    for _ in 0..max_parents {
        if out.len() >= target {
            break;
        }
        let px = ox + rng.next_f64() * sx;
        let pz = oz + rng.next_f64() * sz;
        let parent_shade = (0.90 + 0.20 * rng.next_f64()) as f32;
        let parent_height_bias = 0.88 + 0.24 * rng.next_f64();

        for _ in 0..children {
            if out.len() >= target {
                break;
            }
            let (cx, cz) = if spec.clump_radius_m > 0.0 {
                let r = spec.clump_radius_m * sqrt(rng.next_f64());
                let theta = rng.next_f64() * core::f64::consts::TAU;
                let (st, ct) = sin_cos(theta);
                let wx = wrap_interval(px + r * ct, ox, sx);
                let wz = wrap_interval(pz + r * st, oz, sz);
                (wx, wz)
            } else {
                (ox + rng.next_f64() * sx, oz + rng.next_f64() * sz)
            };

            let yaw = rng.next_f64() * core::f64::consts::TAU;
            let h_u = rng.next_f64();
            let shade_u = rng.next_f64();
            let dry_u = rng.next_f64() as f32;
            let dry_blend_u = rng.next_f64() as f32;

            if exclusions.iter().any(|ex| ex.contains(cx, cz)) {
                continue;
            }

            let cy = height_at(cx, cz);
            let base_h = h_min + (h_max - h_min) * h_u;
            let scale = clamp_f64(base_h * parent_height_bias, h_min * 0.85, h_max * 1.15);

            let local_shade = (0.86 + 0.28 * shade_u) as f32 * parent_shade;
            let mut r = clamp_f32(spec.base_tint[0] * local_shade, 0.0, 1.0);
            let mut g = clamp_f32(spec.base_tint[1] * local_shade, 0.0, 1.0);
            let mut b = clamp_f32(spec.base_tint[2] * local_shade, 0.0, 1.0);

            if dry_u < dry_frac {
                let k = 0.25 + 0.35 * dry_blend_u;
                let straw = [0.46_f32, 0.38_f32, 0.14_f32];
                r = clamp_f32(r + (straw[0] - r) * k, 0.0, 1.0);
                g = clamp_f32(g + (straw[1] - g) * k, 0.0, 1.0);
                b = clamp_f32(b + (straw[2] - b) * k, 0.0, 1.0);
            }

            out.push(InstanceTransform {
                translation: Vec3::new(cx, cy, cz),
                rotation: Quat::from_axis_angle(Vec3::Y, yaw),
                scale,
                tint: [r, g, b, 1.0],
            });
        }
    }

    out
}

#[inline]
fn wrap_interval(v: f64, origin: f64, span: f64) -> f64 {
    let mut rel = v - origin;
    if rel < 0.0 || rel >= span {
        rel -= floor(rel / span) * span;
    }
    origin + clamp_f64(rel, 0.0, span)
}
