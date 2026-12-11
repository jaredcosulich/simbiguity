//! Parametric furniture built to real ergonomic dimensions with lathed turned
//! legs, bevelled timber surfaces, separate convex colliders and seeded
//! imperfection.

mod casegoods;
mod easel;
mod seating;

use simbiguity_core::Rng;
use simbiguity_geometry::TriMesh;

pub use casegoods::{bed, chest_of_drawers, shelf, table, ChestOfDrawers};
pub use easel::{easel, easel_with, EaselSpec};
pub use seating::{chair, sofa_frame};

/// Turned furniture leg profile from `y = 0` (floor) up to `height` with subtle
/// seeded variation in swell and bead placement.
pub(crate) fn turned_leg_mesh(
    height: f64,
    base_radius: f64,
    top_radius: f64,
    seed: u64,
) -> TriMesh {
    let mut rng = Rng::with_stream(seed, 41);
    let swell = 1.0 + (rng.next_f64() - 0.5) * 0.16;
    let bead_y = 0.72 + (rng.next_f64() - 0.5) * 0.06;
    let neck_r = base_radius * (0.76 + (rng.next_f64() - 0.5) * 0.08);
    let bulb_r = top_radius * 1.15 * swell;

    let profile = [
        [0.0, 0.0],
        [base_radius * 0.85, 0.0],
        [base_radius, height * 0.04],
        [base_radius * 0.88, height * 0.09],
        [base_radius * 0.95, height * 0.20],
        [top_radius * 0.96, height * 0.58],
        [neck_r, height * (bead_y - 0.05)],
        [bulb_r, height * bead_y],
        [neck_r * 1.04, height * (bead_y + 0.06)],
        [top_radius, height * 0.86],
        [top_radius, height],
        [0.0, height],
    ];
    TriMesh::lathe(&profile, 14)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dimensions::{CHAIR_SEAT_HEIGHT, TABLE_HEIGHT};

    /// Tables rest on y = 0 with their top surface at exact TABLE_HEIGHT (0.75 m),
    /// and chairs put their cushion top at exact CHAIR_SEAT_HEIGHT (0.45 m).
    #[test]
    fn table_and_chair_ergonomic_dimensions() {
        let tbl = table(1.36, 0.72, TABLE_HEIGHT, 101).unwrap();
        let tb = tbl.bounds();
        assert!(tb.min.y.abs() < 1e-9);
        assert!((tb.max.y - TABLE_HEIGHT).abs() < 1e-9);
        assert_eq!(tbl.colliders.len(), 5);

        let ch = chair(101);
        let cushion = ch
            .parts
            .iter()
            .find(|p| p.material == "linen")
            .expect("chair cushion");
        assert!((cushion.mesh.bounds().max.y - CHAIR_SEAT_HEIGHT).abs() < 1e-9);
        assert_eq!(ch.colliders.len(), 2);

        // Distinct seeds produce distinct chairs while remaining reproducible.
        assert_ne!(chair(101), chair(202));
        assert_eq!(chair(101), chair(101));
    }

    /// Shelf, bed and sofa_frame validate dimensions, emit valid meshes and
    /// carry convex colliders.
    #[test]
    fn shelf_bed_and_sofa_validate_and_reject_invalid_sizes() {
        let sh = shelf(1.2, 0.32, 2.04, 4, true, 17).unwrap();
        assert_eq!(sh.parts[0].mesh.validate(), Ok(()));
        assert_eq!(sh.colliders.len(), 1);
        assert!(shelf(0.1, 0.3, 1.0, 2, false, 1).is_err());

        let bd = bed(1.5, 2.0, 19).unwrap();
        assert_eq!(bd.parts.len(), 2);
        assert_eq!(bd.colliders.len(), 2);
        assert!(bed(0.4, 2.0, 1).is_err());

        let sf = sofa_frame(1.52, 0.80, 23).unwrap();
        assert_eq!(sf.parts.len(), 2);
        assert_eq!(sf.colliders.len(), 2);
        assert!(sofa_frame(0.3, 0.8, 1).is_err());
        assert!(table(0.2, 0.2, 0.1, 1).is_err());
    }
}
