//! Interior dust participating medium bounded to the walkable house's rooms.

use simbiguity_math::Vec3;
use simbiguity_render::portals::Level;
use simbiguity_render::{DensityVolume, Medium};

/// Builds a faint interior dust [`Medium`] spanning the bounding box of all
/// rooms in `level` so daylight and hallway shafts scatter softly inside the
/// house without tinting exterior air.
pub(crate) fn house_interior_dust(level: &Level) -> Medium {
    let mut cells = level.cells.iter();
    let Some(first) = cells.next() else {
        return Medium::default();
    };
    let (mut min, mut max) = (first.bounds.min, first.bounds.max);
    for cell in cells {
        let b = cell.bounds;
        min = Vec3::new(min.x.min(b.min.x), min.y.min(b.min.y), min.z.min(b.min.z));
        max = Vec3::new(max.x.max(b.max.x), max.y.max(b.max.y), max.z.max(b.max.z));
    }
    Medium {
        density: 0.0,
        scattering: 0.012,
        absorption: 0.012 * 0.1,
        g: 0.68,
        far: 24.0,
        volumes: std::vec![DensityVolume {
            min,
            max,
            density: 1.0,
        }],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use simbiguity_render::Aabb;

    /// Returns an inactive default medium when the house portal level has no room cells.
    #[test]
    fn empty_level_returns_inactive_medium() {
        let level = Level::new();
        let m = house_interior_dust(&level);
        assert!(!m.is_active());
        assert!(m.volumes.is_empty());
    }

    /// Combines all room cell bounds into one interior dust volume and keeps exterior air clear.
    #[test]
    fn single_and_multi_cell_levels_span_combined_bounds() {
        let mut level = Level::new();
        level.add_cell(Aabb {
            min: Vec3::new(0.0, 0.0, -4.0),
            max: Vec3::new(4.0, 2.6, 0.0),
        });
        level.add_cell(Aabb {
            min: Vec3::new(4.0, 0.0, -8.0),
            max: Vec3::new(12.0, 3.0, -4.0),
        });
        let m = house_interior_dust(&level);
        assert!(m.is_active());
        assert_eq!(m.density, 0.0);
        assert_eq!(m.volumes.len(), 1);
        assert_eq!(m.volumes[0].min, Vec3::new(0.0, 0.0, -8.0));
        assert_eq!(m.volumes[0].max, Vec3::new(12.0, 3.0, 0.0));
        assert!(m.density_at(Vec3::new(2.0, 1.3, -2.0)) > 0.0);
        assert_eq!(m.density_at(Vec3::new(-1.0, 1.3, -2.0)), 0.0);
    }
}
