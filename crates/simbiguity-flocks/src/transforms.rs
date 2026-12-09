//! Packed per-instance transform buffer writer matching
//! `simbiguity_render::INSTANCE_TRANSFORM_STRIDE`.

use alloc::vec::Vec;

use crate::boids::Boid;
use crate::species::{Species, SpeciesKind};
use crate::TRANSFORM_STRIDE;

/// Computes the RGBA tint for one boid given its species, agitation and banking angle.
#[inline]
pub(crate) fn boid_tint(kind: SpeciesKind, agitation: f32, bank_rad: f64) -> [f32; 4] {
    let bank_glint = (bank_rad.abs() as f32 / 1.08).clamp(0.0, 1.0);
    match kind {
        SpeciesKind::Starling => [
            0.07 + 0.75 * agitation + 0.32 * bank_glint,
            0.06 + 0.42 * agitation + 0.20 * bank_glint,
            0.10 + 0.16 * agitation + 0.14 * bank_glint,
            1.0,
        ],
        SpeciesKind::Sardine => [
            0.58 + 0.36 * bank_glint + 0.10 * agitation,
            0.78 + 0.20 * bank_glint,
            0.94 + 0.06 * agitation,
            1.0,
        ],
        SpeciesKind::Midge => [0.95, 0.82 + 0.15 * bank_glint, 0.48 + 0.25 * agitation, 1.0],
    }
}

/// Packs `[tx, ty, tz, scale, qx, qy, qz, qw, r, g, b, a]` per boid into `out`.
pub(crate) fn write_instance_transforms(
    boids: &[Boid],
    species: &Species,
    out: &mut Vec<f32>,
) -> usize {
    let n = boids.len();
    out.clear();
    out.reserve(n * TRANSFORM_STRIDE);
    let scale = species.body_scale as f32;

    for b in boids {
        let q = b.orientation();
        let tint = boid_tint(species.kind, b.agitation as f32, b.bank_rad);
        out.extend_from_slice(&[
            b.position.x as f32,
            b.position.y as f32,
            b.position.z as f32,
            scale,
            q.x as f32,
            q.y as f32,
            q.z as f32,
            q.w as f32,
            tint[0],
            tint[1],
            tint[2],
            tint[3],
        ]);
    }
    out.len()
}
