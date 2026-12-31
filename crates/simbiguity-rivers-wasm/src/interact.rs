//! Terrain ray-picking and click-interaction methods for [`crate::scene::RiversView`].

use simbiguity_core::Simulation;

use crate::scene::RiversView;
use crate::scenes::SceneKind;

impl RiversView {
    /// Ray-picks the terrain bed at screen pixel `(px, py)` inside a
    /// `width × height` viewport, returning the intersected grid cell `(ix, iz)`.
    #[cold]
    #[inline(never)]
    pub fn pick_terrain_cell(
        &self,
        px: f64,
        py: f64,
        width: f64,
        height: f64,
    ) -> Option<(usize, usize)> {
        let ray = self.camera.ray(px, py, width.max(1.0), height.max(1.0));
        let st = self.sim.field.state();
        let w = st.width();
        let h = st.height();
        let dx = st.cell_size();
        let bed = st.bed();

        // March along the ray through the bounding slab and find first crossing below bed.
        let mut best: Option<(usize, usize)> = None;
        let max_t = self.camera.distance * 2.5 + 30.0;
        let steps = 160;
        for step in 1..=steps {
            let t = (step as f64 / steps as f64) * max_t;
            let p = ray.origin + ray.dir * t;
            let wx = p.x / self.scale.horiz_scale + self.scale.half_x;
            let wz = p.z / self.scale.horiz_scale + self.scale.half_z;
            let fx = wx / dx;
            let fz = wz / dx;
            if fx >= 0.0 && fx <= (w - 1) as f64 && fz >= 0.0 && fz <= (h - 1) as f64 {
                let ix = (fx + 0.5) as usize;
                let iz = (fz + 0.5) as usize;
                if ix < w && iz < h {
                    let bed_y = (bed[iz * w + ix] - self.scale.base_y) * self.scale.vert_scale;
                    if p.y <= bed_y + 0.15 {
                        best = Some((ix, iz));
                        break;
                    }
                }
            }
        }
        best
    }

    /// Handles a 3D viewport click at `(px, py)` by breaching the dam (if intact
    /// in `DamBreak`) or injecting a local flood pulse at the picked terrain cell.
    #[cold]
    #[inline(never)]
    pub fn interact_screen(&mut self, px: f64, py: f64, width: f64, height: f64) -> bool {
        let Some((ix, iz)) = self.pick_terrain_cell(px, py, width, height) else {
            return false;
        };
        if self.sim.kind == SceneKind::DamBreak && !self.sim.dam_broken {
            if self.sim.breach_dam().is_ok() {
                self.rebuild_visuals();
                return true;
            }
            return false;
        }
        let st = self.sim.field.state();
        let w = st.width();
        let h = st.height();
        let cur_depth = st.depth().to_vec();
        let mut updated = false;
        for dz in -2isize..=2 {
            for dx in -2isize..=2 {
                let x = ix as isize + dx;
                let z = iz as isize + dz;
                if x >= 1 && x < (w as isize - 1) && z >= 1 && z < (h as isize - 1) {
                    let r2 = (dx * dx + dz * dz) as f64;
                    if r2 <= 5.0 {
                        let xu = x as usize;
                        let zu = z as usize;
                        let next = cur_depth[zu * w + xu] + 0.45 * (1.0 - r2 / 6.0);
                        if self.sim.field.set_depth(xu, zu, next).is_ok() {
                            updated = true;
                        }
                    }
                }
            }
        }
        if updated {
            let _ = self.sim.step(1, 0.01);
            self.rebuild_visuals();
        }
        updated
    }
}
