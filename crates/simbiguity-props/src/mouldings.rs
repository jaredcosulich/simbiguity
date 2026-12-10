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

/// Standard period torus/ogee skirting board cross-section `(projection, height)`
/// in metres: back sits on `u = 0`, base sits on `v = 0`, face projects into `+u`.
pub fn skirting_profile() -> Vec<[f64; 2]> {
    let t = SKIRTING_THICKNESS;
    let h = SKIRTING_HEIGHT;
    alloc::vec![
        [0.0, 0.0],
        [t, 0.0],
        [t, h * 0.62],
        [t * 0.82, h * 0.72],
        [t * 0.94, h * 0.82],
        [t * 0.68, h * 0.92],
        [t * 0.25, h],
        [0.0, h],
    ]
}

/// Stepped ogee architrave profile `(projection, width)` in metres for framing
/// doorways and windows.
pub fn architrave_profile() -> Vec<[f64; 2]> {
    let t = ARCHITRAVE_THICKNESS;
    let w = ARCHITRAVE_WIDTH;
    alloc::vec![
        [0.0, 0.0],
        [t * 0.55, 0.0],
        [t * 0.70, w * 0.16],
        [t, w * 0.30],
        [t, w * 0.66],
        [t * 0.76, w * 0.80],
        [t * 0.42, w * 0.92],
        [0.0, w],
    ]
}

/// Classic coved ceiling cornice profile `(projection, drop)` in metres:
/// top edge meets the ceiling at `v = 0`, back meets the wall at `u = 0`,
/// hanging down to `v = -CORNICE_HEIGHT`.
pub fn cornice_profile() -> Vec<[f64; 2]> {
    let p = CORNICE_PROJECTION;
    let h = CORNICE_HEIGHT;
    alloc::vec![
        [0.0, -h],
        [p * 0.18, -h],
        [p * 0.24, -h * 0.84],
        [p * 0.34, -h * 0.66],
        [p * 0.50, -h * 0.45],
        [p * 0.70, -h * 0.26],
        [p * 0.88, -h * 0.14],
        [p, -h * 0.08],
        [p, 0.0],
        [0.0, 0.0],
    ]
}

/// Period picture rail profile `(projection, height)` in metres with an upper
/// hook lip for picture brass hooks.
pub fn picture_rail_profile() -> Vec<[f64; 2]> {
    let p = PICTURE_RAIL_PROJECTION;
    let h = PICTURE_RAIL_HEIGHT;
    alloc::vec![
        [0.0, 0.0],
        [p * 0.45, 0.0],
        [p * 0.72, h * 0.25],
        [p, h * 0.55],
        [p * 0.92, h * 0.85],
        [p * 0.55, h],
        [0.0, h],
    ]
}

/// Sweeps a skirting board along `path` (e.g. a wall segment or closed room
/// perimeter at floor height `y = 0`).
pub fn skirting(path: &[Vec3], material: &'static str, seed: u64) -> Result<Prop, PropError> {
    build_moulding(&skirting_profile(), path, material, Finish::Raw, seed)
}

/// Sweeps an architrave moulding along `path` (e.g. up one jamb, across the
/// head and down the other jamb).
pub fn architrave(path: &[Vec3], material: &'static str, seed: u64) -> Result<Prop, PropError> {
    build_moulding(&architrave_profile(), path, material, Finish::Raw, seed)
}

/// Sweeps a ceiling cornice along `path` at ceiling height.
pub fn cornice(path: &[Vec3], material: &'static str, seed: u64) -> Result<Prop, PropError> {
    build_moulding(&cornice_profile(), path, material, Finish::Raw, seed)
}

/// Sweeps a picture rail along `path`.
pub fn picture_rail(path: &[Vec3], material: &'static str, seed: u64) -> Result<Prop, PropError> {
    build_moulding(&picture_rail_profile(), path, material, Finish::Raw, seed)
}

fn build_moulding(
    profile: &[[f64; 2]],
    path: &[Vec3],
    material: &'static str,
    finish: Finish,
    seed: u64,
) -> Result<Prop, PropError> {
    check_material(material)?;
    let mesh = TriMesh::sweep(profile, path);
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
