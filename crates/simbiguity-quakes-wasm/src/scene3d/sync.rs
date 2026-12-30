//! Dynamic per-frame fault, building, triangulate, and block synchronization for [`QuakesView3d`].

use std::vec::Vec;

use simbiguity_math::{Mat4, Vec2, Vec3};
use simbiguity_quakes::{BuildingRow, OfcState};
use simbiguity_render::{Heightfield, MeshId, TextureId};

use crate::scene3d::buildings::{building_dims, update_building_mesh_in_place};
use crate::scene3d::geometry::{
    valley_heightfield, CUT_Z, DOMAIN_MAX_X, DOMAIN_MIN_X, DOMAIN_MIN_Z,
};
use crate::scene3d::textures::{quantize_stress_u16, stress_to_rgba, FAULT_TEX_SIZE};
use crate::scene3d::wave_geometry::build_surface_ring_mesh;
use crate::scene3d::QuakesView3d;

/// Maps an OFC cell flash value into its effective bit pattern for
/// [`stress_to_rgba`], collapsing sub-threshold values (`<= 0.02`) to `0`.
#[inline]
pub(crate) fn effective_flash_bits(fl: f32) -> u32 {
    if f64::from(fl) > 0.02 {
        fl.to_bits()
    } else {
        0
    }
}

/// Quantizes `stress` into `cache` in place and returns `true` if any cell
/// value or the cache length changed.
fn update_fault_stress_cache(cache: &mut Vec<u16>, stress: &[f64], threshold: f64) -> bool {
    let mut changed = cache.len() != stress.len();
    if changed {
        cache.resize(stress.len(), 0);
    }
    for (slot, &s) in cache.iter_mut().zip(stress) {
        let q = quantize_stress_u16(s, threshold);
        if *slot != q {
            *slot = q;
            changed = true;
        }
    }
    changed
}

/// Updates `cache` with effective flash bit patterns and returns `true` if any
/// visible flash cell changed.
fn update_fault_flash_cache(cache: &mut Vec<u32>, flash: &[f32], grid_cells: usize) -> bool {
    let mut changed = cache.len() != grid_cells;
    if changed {
        cache.resize(grid_cells, 0);
    }
    for (ci, slot) in cache.iter_mut().enumerate() {
        let bits = effective_flash_bits(flash.get(ci).copied().unwrap_or(0.0));
        if *slot != bits {
            *slot = bits;
            changed = true;
        }
    }
    changed
}

/// Bakes the `FAULT_TEX_SIZE × FAULT_TEX_SIZE` RGBA8 fault cutaway texture into
/// `pixels` in place with zero allocation when `pixels` is already sized.
fn bake_fault_texture_in_place(
    pixels: &mut Vec<u8>,
    gw: usize,
    gh: usize,
    stress_u16: &[u16],
    flash: &[f32],
) {
    let ts = FAULT_TEX_SIZE as usize;
    let expected_len = ts * ts * 4;
    if pixels.len() != expected_len {
        pixels.resize(expected_len, 0);
    }
    for ty in 0..ts {
        let gy = (ty * gh / ts).min(gh - 1);
        for tx in 0..ts {
            let gx = (tx * gw / ts).min(gw - 1);
            let ci = gy * gw + gx;
            let norm = f64::from(stress_u16.get(ci).copied().unwrap_or(0)) / 65535.0;
            let fl = f64::from(flash.get(ci).copied().unwrap_or(0.0));
            let rgba = stress_to_rgba(norm, fl);
            let off = (ty * ts + tx) * 4;
            pixels[off..off + 4].copy_from_slice(&rgba);
        }
    }
}

impl QuakesView3d {
    #[inline]
    pub(crate) fn mark_mesh_dirty(&mut self, mid: MeshId) {
        if let Some(v) = self.mesh_versions.get_mut(mid.0 as usize) {
            *v = v.wrapping_add(1);
        }
    }

    #[inline]
    pub(crate) fn mark_texture_dirty(&mut self, tid: TextureId) {
        if let Some(v) = self.texture_versions.get_mut(tid.0 as usize) {
            *v = v.wrapping_add(1);
        }
        self.texture_version = self.texture_version.wrapping_add(1);
    }

    #[inline]
    pub(crate) fn commit_dynamic_mesh(
        &mut self,
        mid: MeshId,
        nid: simbiguity_render::NodeId,
        mesh: simbiguity_render::Mesh,
    ) -> bool {
        let is_empty = mesh.indices.is_empty();
        self.scene.nodes[nid.0].visible = !is_empty;
        let existing = &self.scene.meshes[mid.0 as usize];
        if existing.indices.is_empty() && existing.vertices.is_empty() && is_empty {
            return false;
        }
        self.scene.meshes[mid.0 as usize] = mesh;
        self.mark_mesh_dirty(mid);
        true
    }

    /// Synchronises the OFC fault cutaway stress and rupture-flash texture from
    /// an [`OfcState`], preserving exact 16-bit normalised stress values.
    /// Re-bakes into the existing pixel buffer and bumps `texture_version` only
    /// when the grid dimensions, quantized stress, or visible flash changed.
    pub fn sync_fault(&mut self, ofc: &OfcState, threshold: f64, flash: &[f32]) {
        let gw = ofc.width.max(1);
        let gh = ofc.height.max(1);
        let dims_changed = self.fault_grid_dims != (gw, gh);
        self.fault_grid_dims = (gw, gh);

        let stress_changed =
            update_fault_stress_cache(&mut self.fault_stress_u16, &ofc.stress, threshold);
        let flash_changed = update_fault_flash_cache(&mut self.fault_flash_bits, flash, gw * gh);

        self.scene.nodes[self.fault_node.0].visible = true;
        if !self.fault_baked || dims_changed || stress_changed || flash_changed {
            if let Some(tex) = self.scene.textures.get_mut(self.fault_tex.0 as usize) {
                bake_fault_texture_in_place(&mut tex.pixels, gw, gh, &self.fault_stress_u16, flash);
            }
            self.fault_baked = true;
            self.mark_texture_dirty(self.fault_tex);
        }
    }

    /// Reads back the 16-bit normalised stress texel `[0.0..=1.0]` for OFC cell
    /// `index` (accurate to `±1/65535`).
    pub fn fault_stress_texel(&self, index: usize) -> Option<f64> {
        self.fault_stress_u16
            .get(index)
            .map(|&v| f64::from(v) / 65535.0)
    }

    /// Deforms each 3D building mesh in first-mode shear sway proportional to
    /// `Building::roof_drift_vec_m() * visual_gain` while keeping its foundation
    /// anchored in the valley floor. Rebuilds in place only for buildings whose
    /// clamped sway changed since the previous sync.
    pub fn sync_buildings(&mut self, row: &BuildingRow) {
        let gain = self.visual_gain;
        let mut any_changed = false;
        let count = self.building_meshes.len();
        for i in 0..count {
            let Some(b) = row.buildings().get(i) else {
                continue;
            };
            let (mid, _nid, storeys, _gx, _gz) = self.building_meshes[i];
            let (bw, bh, bd) = building_dims(storeys);
            let drift = b.roof_drift_vec_m();
            let max_sway = bh * 0.42;
            let sway_x = (drift.x * gain).clamp(-max_sway, max_sway);
            let sway_z = (drift.y * gain).clamp(-max_sway, max_sway);
            let sway_bits = (sway_x.to_bits(), sway_z.to_bits());
            if self.building_sway_bits[i] != sway_bits {
                update_building_mesh_in_place(
                    &mut self.scene.meshes[mid.0 as usize],
                    bw,
                    bh,
                    bd,
                    sway_x,
                    sway_z,
                );
                self.building_sway_bits[i] = sway_bits;
                self.mark_mesh_dirty(mid);
                any_changed = true;
            }
        }
        if any_changed {
            self.mesh_version = self.mesh_version.wrapping_add(1);
        }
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
        let mut any_changed = false;
        for i in 0..3 {
            let x = (stations[i].x * scale).clamp(DOMAIN_MIN_X + 1.5, DOMAIN_MAX_X - 1.5);
            let z = (stations[i].y * scale).clamp(DOMAIN_MIN_Z + 1.5, CUT_Z - 1.5);
            let y = hf.height_at(x, z) + 0.35;
            self.scene.nodes[self.hut_nodes[i].0].transform = Mat4::translation(Vec3::new(x, y, z));
            self.scene.nodes[self.hut_nodes[i].0].visible = true;

            let (cm, cn) = self.sp_circle_meshes[i];
            let r_render = radii_km[i] * scale;
            if arrived[i] && r_render > 0.3 {
                let key = [x.to_bits(), z.to_bits(), r_render.to_bits()];
                if self.sp_circle_keys[i] == Some(key) {
                    self.scene.nodes[cn.0].visible =
                        !self.scene.meshes[cm.0 as usize].indices.is_empty();
                } else {
                    let ring = build_surface_ring_mesh(&hf, x, z, r_render, 0.26, 0.22);
                    self.sp_circle_keys[i] = Some(key);
                    any_changed |= self.commit_dynamic_mesh(cm, cn, ring);
                }
            } else {
                self.scene.nodes[cn.0].visible = false;
            }
        }
        if any_changed {
            self.mesh_version = self.mesh_version.wrapping_add(1);
        }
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
