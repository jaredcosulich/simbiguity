//! Architectural mouldings built by sweeping standard cross-section profiles
//! along room and opening paths with [`TriMesh::sweep`].
//!
//! Includes skirting boards (torus/ogee profile), door and window architraves,
//! ceiling cornices (stepped coving), and picture rails.

use alloc::vec::Vec;

use simbiguity_geometry::TriMesh;
use simbiguity_materials::Finish;
use simbiguity_math::Vec3;

use crate::dimensions::{
    ARCHITRAVE_THICKNESS, ARCHITRAVE_WIDTH, CORNICE_HEIGHT, CORNICE_PROJECTION,
    PICTURE_RAIL_HEIGHT, PICTURE_RAIL_PROJECTION, SKIRTING_HEIGHT, SKIRTING_THICKNESS,
};
use crate::{check_material, ConvexPart, Prop, PropError, PropPart};

const SKIRTING_PROFILE: &[[f32; 2]] = &[
    [0.0, 0.0],
    [SKIRTING_THICKNESS as f32, 0.0],
    [SKIRTING_THICKNESS as f32, (SKIRTING_HEIGHT * 0.62) as f32],
    [
        (SKIRTING_THICKNESS * 0.82) as f32,
        (SKIRTING_HEIGHT * 0.72) as f32,
    ],
    [
        (SKIRTING_THICKNESS * 0.94) as f32,
        (SKIRTING_HEIGHT * 0.82) as f32,
    ],
    [
        (SKIRTING_THICKNESS * 0.68) as f32,
        (SKIRTING_HEIGHT * 0.92) as f32,
    ],
    [(SKIRTING_THICKNESS * 0.25) as f32, SKIRTING_HEIGHT as f32],
    [0.0, SKIRTING_HEIGHT as f32],
];

const ARCHITRAVE_PROFILE: &[[f32; 2]] = &[
    [0.0, 0.0],
    [(ARCHITRAVE_THICKNESS * 0.55) as f32, 0.0],
    [
        (ARCHITRAVE_THICKNESS * 0.70) as f32,
        (ARCHITRAVE_WIDTH * 0.16) as f32,
    ],
    [
        ARCHITRAVE_THICKNESS as f32,
        (ARCHITRAVE_WIDTH * 0.30) as f32,
    ],
    [
        ARCHITRAVE_THICKNESS as f32,
        (ARCHITRAVE_WIDTH * 0.66) as f32,
    ],
    [
        (ARCHITRAVE_THICKNESS * 0.76) as f32,
        (ARCHITRAVE_WIDTH * 0.80) as f32,
    ],
    [
        (ARCHITRAVE_THICKNESS * 0.42) as f32,
        (ARCHITRAVE_WIDTH * 0.92) as f32,
    ],
    [0.0, ARCHITRAVE_WIDTH as f32],
];

const CORNICE_PROFILE: &[[f32; 2]] = &[
    [0.0, -CORNICE_HEIGHT as f32],
    [(CORNICE_PROJECTION * 0.18) as f32, -CORNICE_HEIGHT as f32],
    [
        (CORNICE_PROJECTION * 0.24) as f32,
        -(CORNICE_HEIGHT * 0.84) as f32,
    ],
    [
        (CORNICE_PROJECTION * 0.34) as f32,
        -(CORNICE_HEIGHT * 0.66) as f32,
    ],
    [
        (CORNICE_PROJECTION * 0.50) as f32,
        -(CORNICE_HEIGHT * 0.45) as f32,
    ],
    [
        (CORNICE_PROJECTION * 0.70) as f32,
        -(CORNICE_HEIGHT * 0.26) as f32,
    ],
    [
        (CORNICE_PROJECTION * 0.88) as f32,
        -(CORNICE_HEIGHT * 0.14) as f32,
    ],
    [CORNICE_PROJECTION as f32, -(CORNICE_HEIGHT * 0.08) as f32],
    [CORNICE_PROJECTION as f32, 0.0],
    [0.0, 0.0],
];

const PICTURE_RAIL_PROFILE: &[[f32; 2]] = &[
    [0.0, 0.0],
    [(PICTURE_RAIL_PROJECTION * 0.45) as f32, 0.0],
    [
        (PICTURE_RAIL_PROJECTION * 0.72) as f32,
        (PICTURE_RAIL_HEIGHT * 0.25) as f32,
    ],
    [
        PICTURE_RAIL_PROJECTION as f32,
        (PICTURE_RAIL_HEIGHT * 0.55) as f32,
    ],
    [
        (PICTURE_RAIL_PROJECTION * 0.92) as f32,
        (PICTURE_RAIL_HEIGHT * 0.85) as f32,
    ],
    [
        (PICTURE_RAIL_PROJECTION * 0.55) as f32,
        PICTURE_RAIL_HEIGHT as f32,
    ],
    [0.0, PICTURE_RAIL_HEIGHT as f32],
];

#[inline(never)]
fn to_f64_profile(profile: &[[f32; 2]]) -> Vec<[f64; 2]> {
    let mut out = Vec::with_capacity(profile.len());
    for &[u, v] in profile {
        out.push([f64::from(u), f64::from(v)]);
    }
    out
}

/// Standard period torus/ogee skirting board cross-section `(projection, height)`
/// in metres: back sits on `u = 0`, base sits on `v = 0`, face projects into `+u`.
pub fn skirting_profile() -> Vec<[f64; 2]> {
    to_f64_profile(SKIRTING_PROFILE)
}

/// Stepped ogee architrave profile `(projection, width)` in metres for framing
/// doorways and windows.
pub fn architrave_profile() -> Vec<[f64; 2]> {
    to_f64_profile(ARCHITRAVE_PROFILE)
}

/// Classic coved ceiling cornice profile `(projection, drop)` in metres:
/// top edge meets the ceiling at `v = 0`, back meets the wall at `u = 0`,
/// hanging down to `v = -CORNICE_HEIGHT`.
pub fn cornice_profile() -> Vec<[f64; 2]> {
    to_f64_profile(CORNICE_PROFILE)
}

/// Period picture rail profile `(projection, height)` in metres with an upper
/// hook lip for picture brass hooks.
pub fn picture_rail_profile() -> Vec<[f64; 2]> {
    to_f64_profile(PICTURE_RAIL_PROFILE)
}

/// Sweeps a skirting board along `path` (e.g. a wall segment or closed room
/// perimeter at floor height `y = 0`).
pub fn skirting(path: &[Vec3], material: &'static str, seed: u64) -> Result<Prop, PropError> {
    build_moulding(SKIRTING_PROFILE, path, material, Finish::Raw, seed)
}

/// Sweeps an architrave moulding along `path` (e.g. up one jamb, across the
/// head and down the other jamb).
pub fn architrave(path: &[Vec3], material: &'static str, seed: u64) -> Result<Prop, PropError> {
    build_moulding(ARCHITRAVE_PROFILE, path, material, Finish::Raw, seed)
}

/// Sweeps a ceiling cornice along `path` at ceiling height.
pub fn cornice(path: &[Vec3], material: &'static str, seed: u64) -> Result<Prop, PropError> {
    build_moulding(CORNICE_PROFILE, path, material, Finish::Raw, seed)
}

/// Sweeps a picture rail along `path`.
pub fn picture_rail(path: &[Vec3], material: &'static str, seed: u64) -> Result<Prop, PropError> {
    build_moulding(PICTURE_RAIL_PROFILE, path, material, Finish::Raw, seed)
}

#[inline(never)]
fn build_moulding(
    profile: &[[f32; 2]],
    path: &[Vec3],
    material: &'static str,
    finish: Finish,
    seed: u64,
) -> Result<Prop, PropError> {
    check_material(material)?;
    let prof = to_f64_profile(profile);
    let mesh = TriMesh::sweep(&prof, path);
    if mesh.triangle_count() == 0 {
        return Err(PropError::InvalidDimension(
            "moulding path needs >= 2 distinct points",
        ));
    }
    let bounds = mesh.bounds();
    let mut prop = Prop::new();
    prop.push_part(PropPart::new(mesh, material, finish, seed));
    prop.push_collider(ConvexPart::from_min_max(bounds.min, bounds.max));
    Ok(prop)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Skirting, architrave, cornice and picture rail profiles have >= 4 points
    /// and sweep valid closed meshes along paths while rejecting bad inputs.
    #[test]
    fn mouldings_sweep_valid_meshes_and_reject_bad_inputs() {
        assert!(skirting_profile().len() >= 4);
        assert!(architrave_profile().len() >= 4);
        assert!(cornice_profile().len() >= 4);
        assert!(picture_rail_profile().len() >= 4);
        let wall_path = [
            Vec3::ZERO,
            Vec3::new(2.0, 0.0, 0.0),
            Vec3::new(2.0, 0.0, 1.5),
        ];
        for res in [
            skirting(&wall_path, "pine", 1),
            architrave(&wall_path, "pine", 2),
            cornice(&wall_path, "pine", 3),
            picture_rail(&wall_path, "oak", 4),
        ] {
            let prop = res.unwrap();
            assert_eq!(prop.parts.len(), 1);
            assert_eq!(prop.parts[0].mesh.validate(), Ok(()));
            assert!(prop.parts[0].mesh.signed_volume() > 0.0);
            assert_eq!(prop.colliders.len(), 1);
        }
        assert!(matches!(
            skirting(&wall_path, "unobtanium", 1),
            Err(PropError::UnknownMaterial("unobtanium"))
        ));
        assert!(matches!(
            skirting(&[Vec3::ZERO], "pine", 1),
            Err(PropError::InvalidDimension(_))
        ));
    }
}
