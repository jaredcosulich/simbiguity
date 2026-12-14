//! Disturbance, felling, and on-demand 3D [`Plant`] expansion methods for [`Forest`].

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_math::Vec3;

use super::dynamics::record_fallen;
use super::traits::clamp_f64;
use super::Forest;
use crate::colonisation::Plant;
use crate::error::PlantError;
use crate::light::NeighbourCanopy;

impl Forest {
    /// Applies stand disturbance to the specified `(ix, iz)` grid cells (for
    /// example burned cells from `simbiguity-wildfire` or a windthrow footprint),
    /// removing affected trees, recording fallen logs, and refreshing canopy light.
    /// Returns the number of trees felled.
    pub fn disturb(&mut self, cells: &[(usize, usize)]) -> usize {
        self.disturb_with_severity(cells, 1.0)
    }

    /// Applies disturbance to `cells` with mortality probability `severity ∈ [0, 1]`.
    pub fn disturb_with_severity(&mut self, cells: &[(usize, usize)], severity: f64) -> usize {
        if cells.is_empty() || severity <= 0.0 {
            return 0;
        }
        let sev = clamp_f64(severity, 0.0, 1.0);
        let n_cells = self.canopy.nx * self.canopy.nz;
        let mut mask = vec![false; n_cells];
        for &(ix, iz) in cells {
            if ix < self.canopy.nx && iz < self.canopy.nz {
                mask[self.canopy.cell_index(ix, iz)] = true;
            }
        }

        let mut removed = 0usize;
        let mut i = 0usize;
        while i < self.trees.len() {
            let (ix, iz) = self
                .canopy
                .position_to_cell(self.trees[i].position.x, self.trees[i].position.z);
            let ci = self.canopy.cell_index(ix, iz);
            if mask[ci] && (sev >= 1.0 || self.rng.next_f64() < sev) {
                let dead = self.trees.swap_remove(i);
                record_fallen(&mut self.fallen, &dead, self.year, &mut self.rng);
                removed += 1;
            } else {
                i += 1;
            }
        }
        if removed > 0 {
            self.canopy
                .evaluate_stand(&mut self.trees, self.extinction_k, self.light_dir);
            self.sync_state_cache();
        }
        removed
    }

    /// Windthrow storm felling trees inside the circular patch `(center, radius_m)`.
    /// Taller canopy trees are preferentially windthrown while low saplings may
    /// survive if `severity < 1.0`.
    pub fn windthrow(&mut self, center: Vec3, radius_m: f64, severity: f64) -> usize {
        if !(radius_m.is_finite() && radius_m > 0.0 && severity.is_finite() && severity > 0.0) {
            return 0;
        }
        let r2 = radius_m * radius_m;
        let sev = clamp_f64(severity, 0.0, 1.0);
        let mut removed = 0usize;
        let mut i = 0usize;
        while i < self.trees.len() {
            let dx = self.trees[i].position.x - center.x;
            let dz = self.trees[i].position.z - center.z;
            if dx * dx + dz * dz <= r2 {
                // Tall trees catch more wind load; saplings bend and often survive partial storms.
                let height_bias = clamp_f64(self.trees[i].height_m / 12.0, 0.25, 1.0);
                let p = if sev >= 0.999 { 1.0 } else { sev * height_bias };
                if self.rng.next_f64() < p {
                    let dead = self.trees.swap_remove(i);
                    record_fallen(&mut self.fallen, &dead, self.year, &mut self.rng);
                    removed += 1;
                    continue;
                }
            }
            i += 1;
        }
        if removed > 0 {
            self.canopy
                .evaluate_stand(&mut self.trees, self.extinction_k, self.light_dir);
            self.sync_state_cache();
        }
        removed
    }

    /// Fells the tree with identifier `tree_id`, opening a canopy gap.
    pub fn fell_tree(&mut self, tree_id: u32) -> bool {
        let Some(idx) = self.trees.iter().position(|t| t.id == tree_id) else {
            return false;
        };
        let dead = self.trees.swap_remove(idx);
        record_fallen(&mut self.fallen, &dead, self.year, &mut self.rng);
        self.canopy
            .evaluate_stand(&mut self.trees, self.extinction_k, self.light_dir);
        self.sync_state_cache();
        true
    }

    /// Fells the tallest / nearest living tree within `max_radius_m` of `pos`,
    /// returning its `tree_id` if one was felled.
    pub fn fell_nearest(&mut self, pos: Vec3, max_radius_m: f64) -> Option<u32> {
        let max_r2 = max_radius_m.max(0.1) * max_radius_m.max(0.1);
        let mut best: Option<(usize, f64)> = None;
        for (i, t) in self.trees.iter().enumerate() {
            let dx = t.position.x - pos.x;
            let dz = t.position.z - pos.z;
            let d2 = dx * dx + dz * dz;
            // Allow picking within crown footprint or max_radius_m.
            let pick_r2 = max_r2.max(t.crown_radius_m * t.crown_radius_m);
            if d2 <= pick_r2 {
                // Prefer nearby canopy giants when crowns overlap.
                let score = d2 - t.height_m * 0.45;
                if best.map_or(true, |(_, bs)| score < bs) {
                    best = Some((i, score));
                }
            }
        }
        let (idx, _) = best?;
        let id = self.trees[idx].id;
        self.fell_tree(id);
        Some(id)
    }

    /// Expands individual forest tree `tree_id` into a full 3D space-colonisation
    /// [`Plant`] grown in the shade of its actual neighbouring forest trees.
    pub fn to_plant(&self, tree_id: u32) -> Result<Plant, PlantError> {
        let tree = self
            .trees
            .iter()
            .find(|t| t.id == tree_id)
            .ok_or(PlantError::InvalidParameter("unknown forest tree_id"))?;

        let mut neighbours = Vec::new();
        for other in &self.trees {
            if other.id == tree.id {
                continue;
            }
            let rel = other.position - tree.position;
            let dist2 = rel.x * rel.x + rel.z * rel.z;
            if dist2 <= 18.0 * 18.0 && other.height_m >= tree.height_m * 0.45 {
                neighbours.push(NeighbourCanopy::new(
                    Vec3::new(rel.x, 0.0, rel.z),
                    other.height_m,
                    other.crown_radius_m,
                ));
            }
        }

        let tree_seed = self
            .seed
            .wrapping_add(u64::from(tree.id).wrapping_mul(0x9E37_79B9_7F4A_7C15));
        let mut plant = Plant::new(tree.species.species(), tree_seed)?;
        let grow_yrs = tree.age_years.clamp(1, 50);
        plant.grow_years(grow_yrs, self.light_dir, &neighbours)?;
        Ok(plant)
    }
}
