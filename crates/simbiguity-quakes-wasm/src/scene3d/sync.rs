//! Dynamic per-frame mesh and texture synchronization for [`QuakesView3d`].

use std::vec;

use simbiguity_math::float::{clamp_f64, sqrt};
use simbiguity_math::{Mat4, Vec2, Vec3};
use simbiguity_quakes::{ground_shaking_at, BuildingRow, OfcState, QuakeEvent, WaveModel};
use simbiguity_render::{DensityVolume, Heightfield};

use crate::scene3d::geometry::{
    build_building_mesh, build_cutaway_arc_mesh, build_surface_ring_mesh, building_dims,
    surface_ring_radius_km, valley_heightfield, CRUST_BOTTOM_Y, CUT_Z, DOMAIN_MAX_X, DOMAIN_MIN_X,
    DOMAIN_MIN_Z,
};
use crate::scene3d::textures::{quantize_stress_u16, stress_to_rgba, FAULT_TEX_SIZE};
use crate::scene3d::QuakesView3d;

impl QuakesView3d {
    /// Synchronises the OFC fault cutaway stress and rupture-flash texture from
    /// an [`OfcState`], preserving exact 16-bit normalised stress values.
    pub fn sync_fault(&mut self, ofc: &OfcState, threshold: f64, flash: &[f32]) {
        let gw = ofc.width.max(1);
        let gh = ofc.height.max(1);
        self.fault_grid_dims = (gw, gh);
        self.fault_stress_u16.clear();
        self.fault_stress_u16.reserve(ofc.stress.len());
        for &s in &ofc.stress {
            self.fault_stress_u16
                .push(quantize_stress_u16(s, threshold));
        }

        let ts = FAULT_TEX_SIZE as usize;
        let mut pixels = vec![0u8; ts * ts * 4];
        for ty in 0..ts {
            let gy = (ty * gh / ts).min(gh - 1);
            for tx in 0..ts {
                let gx = (tx * gw / ts).min(gw - 1);
                let ci = gy * gw + gx;
                let norm = f64::from(self.fault_stress_u16.get(ci).copied().unwrap_or(0)) / 65535.0;
                let fl = f64::from(flash.get(ci).copied().unwrap_or(0.0));
                let rgba = stress_to_rgba(norm, fl);
                let off = (ty * ts + tx) * 4;
                pixels[off..off + 4].copy_from_slice(&rgba);
            }
        }
        if let Some(tex) = self.scene.textures.get_mut(self.fault_tex.0 as usize) {
            tex.pixels = pixels;
        }
        self.scene.nodes[self.fault_node.0].visible = true;
        self.texture_version = self.texture_version.wrapping_add(1);
    }

    /// Reads back the 16-bit normalised stress texel `[0.0..=1.0]` for OFC cell
    /// `index` (accurate to `±1/65535`).
    pub fn fault_stress_texel(&self, index: usize) -> Option<f64> {
        self.fault_stress_u16
            .get(index)
            .map(|&v| f64::from(v) / 65535.0)
    }

    /// Updates expanding P- and S-wave hemispherical cutaway arcs, surface rings,
    /// exaggerated terrain heave from `ground_shaking_at`, and S-wave dust density.
    pub fn sync_waves(&mut self, events: &[QuakeEvent], time_s: f64, wave_model: &WaveModel) {
        let active_ev = events.last();
        let has_shaking = active_ev.is_some_and(|ev| time_s > ev.time_s + 1e-6);

        self.update_terrain_heave(events, time_s, wave_model, has_shaking);
        if let Some(ev) = active_ev.filter(|_| has_shaking) {
            self.update_wave_rings(ev, time_s, wave_model);
            self.update_dust_medium(ev, time_s, wave_model);
        } else {
            self.hide_wave_rings();
        }
        self.mesh_version = self.mesh_version.wrapping_add(1);
    }

    fn update_terrain_heave(
        &mut self,
        events: &[QuakeEvent],
        time_s: f64,
        wave_model: &WaveModel,
        has_shaking: bool,
    ) {
        let n = self.terrain_grid;
        let dx = (DOMAIN_MAX_X - DOMAIN_MIN_X) / (n - 1) as f64;
        let dz = (CUT_Z - DOMAIN_MIN_Z) / (n - 1) as f64;

        let Some(mesh) = self.scene.meshes.get_mut(self.terrain_mesh.0 as usize) else {
            return;
        };
        let heave_scale = 0.22 * self.visual_gain;
        if has_shaking {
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
                    let y = self.base_terrain_y[idx] + (vz * heave_scale).clamp(-1.4, 1.4);
                    mesh.vertices[idx * 6 + 1] = y as f32;
                }
            }
        } else {
            for (idx, &base_y) in self.base_terrain_y.iter().enumerate() {
                mesh.vertices[idx * 6 + 1] = base_y as f32;
            }
        }

        let inv_2dx = 1.0 / (2.0 * dx);
        let inv_2dz = 1.0 / (2.0 * dz);
        for iz in 0..n {
            let izb = iz.saturating_sub(1);
            let izf = (iz + 1).min(n - 1);
            for ix in 0..n {
                let ixl = ix.saturating_sub(1);
                let ixr = (ix + 1).min(n - 1);
                let hl = f64::from(mesh.vertices[(iz * n + ixl) * 6 + 1]);
                let hr = f64::from(mesh.vertices[(iz * n + ixr) * 6 + 1]);
                let hb = f64::from(mesh.vertices[(izb * n + ix) * 6 + 1]);
                let hf_y = f64::from(mesh.vertices[(izf * n + ix) * 6 + 1]);
                let nx = -(hr - hl) * inv_2dx;
                let nz = -(hf_y - hb) * inv_2dz;
                let inv_l = 1.0 / sqrt(nx * nx + 1.0 + nz * nz);
                let off = (iz * n + ix) * 6;
                mesh.vertices[off + 3] = (nx * inv_l) as f32;
                mesh.vertices[off + 4] = inv_l as f32;
                mesh.vertices[off + 5] = (nz * inv_l) as f32;
            }
        }
    }

    fn update_wave_rings(&mut self, ev: &QuakeEvent, time_s: f64, wave_model: &WaveModel) {
        let hf = valley_heightfield();
        let elapsed = (time_s - ev.time_s).max(0.0);
        let r_p = wave_model.vp_km_s * elapsed;
        let r_s = wave_model.vs_km_s * elapsed;
        let depth = ev.epicentre_km.z.abs();
        let ex = ev.epicentre_km.x.clamp(DOMAIN_MIN_X, DOMAIN_MAX_X);
        let ez = ev.epicentre_km.y.clamp(DOMAIN_MIN_Z, CUT_Z);

        let p_ring = surface_ring_radius_km(r_p, depth)
            .map(|rs| build_surface_ring_mesh(&hf, ex, ez, rs, 0.50, 0.24))
            .unwrap_or_default();
        self.scene.nodes[self.p_ring_node.0].visible = !p_ring.indices.is_empty();
        self.scene.meshes[self.p_ring_mesh.0 as usize] = p_ring;

        let s_ring = surface_ring_radius_km(r_s, depth)
            .map(|rs| build_surface_ring_mesh(&hf, ex, ez, rs, 0.72, 0.28))
            .unwrap_or_default();
        self.scene.nodes[self.s_ring_node.0].visible = !s_ring.indices.is_empty();
        self.scene.meshes[self.s_ring_mesh.0 as usize] = s_ring;

        let hypo_y = (-depth).clamp(CRUST_BOTTOM_Y + 0.8, -0.5);
        let p_arc = build_cutaway_arc_mesh(ex, hypo_y, r_p, 0.42, CUT_Z + 0.08);
        self.scene.nodes[self.p_arc_node.0].visible = !p_arc.indices.is_empty();
        self.scene.meshes[self.p_arc_mesh.0 as usize] = p_arc;

        let s_arc = build_cutaway_arc_mesh(ex, hypo_y, r_s, 0.58, CUT_Z + 0.12);
        self.scene.nodes[self.s_arc_node.0].visible = !s_arc.indices.is_empty();
        self.scene.meshes[self.s_arc_mesh.0 as usize] = s_arc;

        self.scene.nodes[self.hypo_node.0].transform =
            Mat4::translation(Vec3::new(ex, hypo_y, CUT_Z + 0.16));
        self.scene.nodes[self.hypo_node.0].visible = true;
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

    /// Deforms each 3D building mesh in first-mode shear sway proportional to
    /// `Building::roof_drift_vec_m() * visual_gain` while keeping its foundation
    /// anchored in the valley floor.
    pub fn sync_buildings(&mut self, row: &BuildingRow) {
        let hf = valley_heightfield();
        let gain = self.visual_gain;
        for (i, &(mid, nid, storeys, gx, gz)) in self.building_meshes.iter().enumerate() {
            let Some(b) = row.buildings().get(i) else {
                continue;
            };
            let (bw, bh, bd) = building_dims(storeys);
            let drift = b.roof_drift_vec_m();
            let max_sway = bh * 0.42;
            let sway_x = (drift.x * gain).clamp(-max_sway, max_sway);
            let sway_z = (drift.y * gain).clamp(-max_sway, max_sway);
            self.scene.meshes[mid.0 as usize] = build_building_mesh(bw, bh, bd, sway_x, sway_z);
            let gy = hf.height_at(gx, gz) - 0.25;
            self.scene.nodes[nid.0].transform = Mat4::translation(Vec3::new(gx, gy, gz));
        }
        self.mesh_version = self.mesh_version.wrapping_add(1);
    }

    /// Synchronises the three 3D seismograph huts and S−P distance rings for
    /// the Triangulate scene (mapping `[-100, 100]` km into the 40 km viewport).
    pub fn sync_triangulate(
        &mut self,
        stations: &[Vec2; 3],
        radii_km: &[f64; 3],
        arrived: &[bool; 3],
    ) {
        let hf = valley_heightfield();
        let scale = 0.16;
        for i in 0..3 {
            let x = (stations[i].x * scale).clamp(DOMAIN_MIN_X + 1.5, DOMAIN_MAX_X - 1.5);
            let z = (stations[i].y * scale).clamp(DOMAIN_MIN_Z + 1.5, CUT_Z - 1.5);
            let y = hf.height_at(x, z) + 0.35;
            self.scene.nodes[self.hut_nodes[i].0].transform = Mat4::translation(Vec3::new(x, y, z));
            self.scene.nodes[self.hut_nodes[i].0].visible = true;

            let (cm, cn) = self.sp_circle_meshes[i];
            let r_render = radii_km[i] * scale;
            if arrived[i] && r_render > 0.3 {
                let ring = build_surface_ring_mesh(&hf, x, z, r_render, 0.26, 0.22);
                self.scene.nodes[cn.0].visible = !ring.indices.is_empty();
                self.scene.meshes[cm.0 as usize] = ring;
            } else {
                self.scene.nodes[cn.0].visible = false;
            }
        }
        self.mesh_version = self.mesh_version.wrapping_add(1);
    }

    /// Synchronises the 3D stick-slip block(s) and tectonic loader bar for Scene 0.
    pub fn sync_blocks(&mut self, blocks: &[f64], driver_pos: f64) {
        let hf = valley_heightfield();
        let count = (blocks.len() / 5).min(self.block_nodes.len());
        let spacing = if count <= 1 { 0.0 } else { 2.6 };
        let start_x = -0.5 * spacing * (count.saturating_sub(1) as f64);

        for (i, &bn) in self.block_nodes.iter().enumerate() {
            if i < count {
                let pos = blocks[i * 5];
                let slipping = blocks[i * 5 + 4] > 0.5;
                let x = (start_x + i as f64 * spacing + (pos % 12.0) * 0.45)
                    .clamp(DOMAIN_MIN_X + 2.0, DOMAIN_MAX_X - 2.0);
                let z = 0.0;
                let y = hf.height_at(x, z) + 0.55;
                self.scene.nodes[bn.0].transform = Mat4::translation(Vec3::new(x, y, z));
                self.scene.nodes[bn.0].material.emissive = if slipping { 2.0 } else { 0.0 };
                self.scene.nodes[bn.0].visible = true;
            } else {
                self.scene.nodes[bn.0].visible = false;
            }
        }
        let dx = ((driver_pos % 12.0) * 0.45 - 2.0).clamp(-10.0, 10.0);
        let dy = hf.height_at(dx, -4.5) + 0.85;
        self.scene.nodes[self.driver_node.0].transform = Mat4::translation(Vec3::new(dx, dy, -4.5));
        self.scene.nodes[self.driver_node.0].visible = true;
    }
}
