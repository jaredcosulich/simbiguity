//! Incremental terrain-heave, wavefront ring/arc, and dust synchronization for [`QuakesView3d`].

use simbiguity_math::float::{clamp_f64, sqrt};
use simbiguity_math::{Mat4, Vec3};
use simbiguity_quakes::{ground_shaking_at, QuakeEvent, WaveModel};
use simbiguity_render::{DensityVolume, MeshId, NodeId};

use crate::scene3d::geometry::{
    recompute_terrain_normals, valley_heightfield, CRUST_BOTTOM_Y, CUT_Z, DOMAIN_MAX_X,
    DOMAIN_MIN_X, DOMAIN_MIN_Z,
};
use crate::scene3d::wave_geometry::{
    build_cutaway_arc_mesh, build_surface_ring_mesh, surface_ring_radius_km,
};
use crate::scene3d::QuakesView3d;

/// Exact bit-pattern key identifying a single-event terrain heave evaluation.
pub(crate) type TerrainWaveKey = [u64; 14];

/// Returns `true` if any event in `events` can produce non-zero ground shaking
/// at any vertex of the valley terrain box at `time_s`.
pub(crate) fn events_affect_terrain(
    events: &[QuakeEvent],
    time_s: f64,
    wave_model: &WaveModel,
) -> bool {
    if !time_s.is_finite() {
        return false;
    }
    for ev in events {
        if time_s < ev.time_s {
            continue;
        }
        let elapsed = time_s - ev.time_s;
        let cx = ev.epicentre_km.x.clamp(DOMAIN_MIN_X, DOMAIN_MAX_X);
        let cy = ev.epicentre_km.y.clamp(DOMAIN_MIN_Z, CUT_Z);
        let min_dx = cx - ev.epicentre_km.x;
        let min_dy = cy - ev.epicentre_km.y;
        let dz = -ev.epicentre_km.z;
        let min_dist = sqrt(min_dx * min_dx + min_dy * min_dy + dz * dz);
        if elapsed <= min_dist / wave_model.vp_km_s - 1e-9 {
            continue;
        }

        let max_dx = (ev.epicentre_km.x - DOMAIN_MIN_X)
            .abs()
            .max((DOMAIN_MAX_X - ev.epicentre_km.x).abs());
        let max_dy = (ev.epicentre_km.y - DOMAIN_MIN_Z)
            .abs()
            .max((CUT_Z - ev.epicentre_km.y).abs());
        let max_dist = sqrt(max_dx * max_dx + max_dy * max_dy + dz * dz);
        let mag_dur = clamp_f64(0.6 + 0.45 * (ev.magnitude - 3.0), 0.5, 6.0);
        let p_decay_max = 1.4 + 0.35 * mag_dur + 0.008 * max_dist;
        let s_decay_max = 2.8 + 0.9 * mag_dur + 0.018 * max_dist;
        let min_tau_p = elapsed - max_dist / wave_model.vp_km_s;
        let min_tau_s = elapsed - max_dist / wave_model.vs_km_s;
        if min_tau_p > 12.0 * p_decay_max + 1e-9 && min_tau_s > 12.0 * s_decay_max + 1e-9 {
            continue;
        }
        return true;
    }
    false
}

/// Builds a [`TerrainWaveKey`] for the common single-event case.
fn single_event_terrain_key(
    events: &[QuakeEvent],
    time_s: f64,
    wave_model: &WaveModel,
    visual_gain: f64,
) -> Option<TerrainWaveKey> {
    let [ev] = events else {
        return None;
    };
    Some([
        ev.id,
        ev.time_s.to_bits(),
        ev.epicentre_km.x.to_bits(),
        ev.epicentre_km.y.to_bits(),
        ev.epicentre_km.z.to_bits(),
        ev.magnitude.to_bits(),
        time_s.to_bits(),
        visual_gain.to_bits(),
        wave_model.vp_km_s.to_bits(),
        wave_model.vs_km_s.to_bits(),
        wave_model.depth_reg_km.to_bits(),
        wave_model.p_to_s_ratio.to_bits(),
        wave_model.p_freq_hz.to_bits(),
        wave_model.s_freq_hz.to_bits(),
    ])
}

impl QuakesView3d {
    /// Updates expanding P- and S-wave hemispherical cutaway arcs, surface rings,
    /// exaggerated terrain heave from `ground_shaking_at`, and S-wave dust density.
    pub fn sync_waves(&mut self, events: &[QuakeEvent], time_s: f64, wave_model: &WaveModel) {
        let active_ev = events.last();
        let has_shaking = active_ev.is_some_and(|ev| time_s > ev.time_s + 1e-6);

        let terrain_dirty = self.update_terrain_heave(events, time_s, wave_model, has_shaking);
        let mut rings_dirty = false;
        if let Some(ev) = active_ev.filter(|_| has_shaking) {
            rings_dirty = self.update_wave_rings(ev, time_s, wave_model);
            self.update_dust_medium(ev, time_s, wave_model);
        } else {
            self.hide_wave_rings();
        }
        if terrain_dirty || rings_dirty {
            self.mesh_version = self.mesh_version.wrapping_add(1);
        }
    }

    fn reset_terrain_to_base(&mut self, n: usize, dx: f64, dz: f64, force: bool) -> bool {
        if !self.terrain_displaced && !force {
            return false;
        }
        let Some(mesh) = self.scene.meshes.get_mut(self.terrain_mesh.0 as usize) else {
            return false;
        };
        let mut height_changed = false;
        for (idx, &base_y) in self.base_terrain_y.iter().enumerate() {
            let target = base_y as f32;
            let slot = &mut mesh.vertices[idx * 6 + 1];
            if slot.to_bits() != target.to_bits() {
                *slot = target;
                height_changed = true;
            }
        }
        if height_changed || force {
            recompute_terrain_normals(&mut mesh.vertices, n, dx, dz);
        }
        self.terrain_displaced = false;
        self.terrain_force_rebuild = false;
        self.terrain_wave_key = None;
        if height_changed || force {
            self.mark_mesh_dirty(self.terrain_mesh);
            true
        } else {
            false
        }
    }

    fn update_terrain_heave(
        &mut self,
        events: &[QuakeEvent],
        time_s: f64,
        wave_model: &WaveModel,
        has_shaking: bool,
    ) -> bool {
        let n = self.terrain_grid;
        let dx = (DOMAIN_MAX_X - DOMAIN_MIN_X) / (n - 1) as f64;
        let dz = (CUT_Z - DOMAIN_MIN_Z) / (n - 1) as f64;
        let terrain_active = has_shaking && events_affect_terrain(events, time_s, wave_model);
        let force = self.terrain_force_rebuild;

        if !terrain_active {
            return self.reset_terrain_to_base(n, dx, dz, force);
        }

        let key = single_event_terrain_key(events, time_s, wave_model, self.visual_gain);
        if !force && key.is_some() && key == self.terrain_wave_key {
            return false;
        }

        let Some(mesh) = self.scene.meshes.get_mut(self.terrain_mesh.0 as usize) else {
            return false;
        };
        let heave_scale = 0.22 * self.visual_gain;
        let mut height_changed = false;
        let mut any_displaced = false;
        for iz in 0..n {
            let z = DOMAIN_MIN_Z + iz as f64 * dz;
            for ix in 0..n {
                let x = DOMAIN_MIN_X + ix as f64 * dx;
                let idx = iz * n + ix;
                let mut vz = 0.0;
                let pos_km = Vec3::new(x, z, 0.0);
                for ev in events {
                    let gm = ground_shaking_at(ev, pos_km, time_s, *wave_model);
                    vz += gm.velocity_m_s.z + 0.35 * gm.velocity_m_s.y;
                }
                let base_y = self.base_terrain_y[idx];
                let new_y = (base_y + (vz * heave_scale).clamp(-1.4, 1.4)) as f32;
                let slot = &mut mesh.vertices[idx * 6 + 1];
                if slot.to_bits() != new_y.to_bits() {
                    *slot = new_y;
                    height_changed = true;
                }
                if new_y.to_bits() != (base_y as f32).to_bits() {
                    any_displaced = true;
                }
            }
        }
        if height_changed || force {
            recompute_terrain_normals(&mut mesh.vertices, n, dx, dz);
        }
        self.terrain_displaced = any_displaced;
        self.terrain_force_rebuild = false;
        self.terrain_wave_key = key;
        if height_changed || force {
            self.mark_mesh_dirty(self.terrain_mesh);
            true
        } else {
            false
        }
    }

    fn wave_mesh_cached(&mut self, slot: usize, mid: MeshId, nid: NodeId, key: [u64; 3]) -> bool {
        if self.wave_mesh_keys[slot] == Some(key) {
            self.scene.nodes[nid.0].visible = !self.scene.meshes[mid.0 as usize].indices.is_empty();
            true
        } else {
            false
        }
    }

    fn update_wave_rings(&mut self, ev: &QuakeEvent, time_s: f64, wave_model: &WaveModel) -> bool {
        let hf = valley_heightfield();
        let elapsed = (time_s - ev.time_s).max(0.0);
        let r_p = wave_model.vp_km_s * elapsed;
        let r_s = wave_model.vs_km_s * elapsed;
        let depth = ev.epicentre_km.z.abs();
        let ex = ev.epicentre_km.x.clamp(DOMAIN_MIN_X, DOMAIN_MAX_X);
        let ez = ev.epicentre_km.y.clamp(DOMAIN_MIN_Z, CUT_Z);

        let mut dirty = false;
        let p_rad = surface_ring_radius_km(r_p, depth);
        let k0 = [ex.to_bits(), ez.to_bits(), p_rad.unwrap_or(-1.0).to_bits()];
        if !self.wave_mesh_cached(0, self.p_ring_mesh, self.p_ring_node, k0) {
            let mesh = p_rad
                .map(|rs| build_surface_ring_mesh(&hf, ex, ez, rs, 0.50, 0.24))
                .unwrap_or_default();
            self.wave_mesh_keys[0] = Some(k0);
            dirty |= self.commit_dynamic_mesh(self.p_ring_mesh, self.p_ring_node, mesh);
        }

        let s_rad = surface_ring_radius_km(r_s, depth);
        let k1 = [ex.to_bits(), ez.to_bits(), s_rad.unwrap_or(-1.0).to_bits()];
        if !self.wave_mesh_cached(1, self.s_ring_mesh, self.s_ring_node, k1) {
            let mesh = s_rad
                .map(|rs| build_surface_ring_mesh(&hf, ex, ez, rs, 0.72, 0.28))
                .unwrap_or_default();
            self.wave_mesh_keys[1] = Some(k1);
            dirty |= self.commit_dynamic_mesh(self.s_ring_mesh, self.s_ring_node, mesh);
        }

        let hypo_y = (-depth).clamp(CRUST_BOTTOM_Y + 0.8, -0.5);
        let k2 = [ex.to_bits(), hypo_y.to_bits(), r_p.to_bits()];
        if !self.wave_mesh_cached(2, self.p_arc_mesh, self.p_arc_node, k2) {
            let mesh = build_cutaway_arc_mesh(ex, hypo_y, r_p, 0.42, CUT_Z + 0.08);
            self.wave_mesh_keys[2] = Some(k2);
            dirty |= self.commit_dynamic_mesh(self.p_arc_mesh, self.p_arc_node, mesh);
        }

        let k3 = [ex.to_bits(), hypo_y.to_bits(), r_s.to_bits()];
        if !self.wave_mesh_cached(3, self.s_arc_mesh, self.s_arc_node, k3) {
            let mesh = build_cutaway_arc_mesh(ex, hypo_y, r_s, 0.58, CUT_Z + 0.12);
            self.wave_mesh_keys[3] = Some(k3);
            dirty |= self.commit_dynamic_mesh(self.s_arc_mesh, self.s_arc_node, mesh);
        }

        self.scene.nodes[self.hypo_node.0].transform =
            Mat4::translation(Vec3::new(ex, hypo_y, CUT_Z + 0.16));
        self.scene.nodes[self.hypo_node.0].visible = true;
        dirty
    }

    fn update_dust_medium(&mut self, ev: &QuakeEvent, time_s: f64, wave_model: &WaveModel) {
        let mid_town = ground_shaking_at(ev, Vec3::new(5.0, 0.0, 0.0), time_s, *wave_model);
        let dust_level = clamp_f64(mid_town.s_envelope_m_s * 1.8, 0.0, 1.0);
        if dust_level > 0.02 {
            self.scene.medium.density = 0.004 * dust_level;
            self.scene.medium.scattering = 0.045;
            self.scene.medium.absorption = 0.008;
            self.scene.medium.g = 0.65;
            self.scene.medium.volumes.clear();
            self.scene.medium.volumes.push(DensityVolume {
                min: Vec3::new(-4.0, 0.0, -9.0),
                max: Vec3::new(18.0, 5.2, 9.0),
                density: 0.85 * dust_level,
            });
            if let Some(motes) = self.scene.motes.as_mut() {
                motes.step(0.05);
            }
        } else {
            self.scene.medium.density = 0.0;
            self.scene.medium.volumes.clear();
        }
    }

    fn hide_wave_rings(&mut self) {
        self.scene.nodes[self.p_ring_node.0].visible = false;
        self.scene.nodes[self.s_ring_node.0].visible = false;
        self.scene.nodes[self.p_arc_node.0].visible = false;
        self.scene.nodes[self.s_arc_node.0].visible = false;
        self.scene.nodes[self.hypo_node.0].visible = false;
        self.scene.medium.density = 0.0;
        self.scene.medium.volumes.clear();
    }
}
