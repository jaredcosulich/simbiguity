//! Stateful 3D coastal beach scene (`SurfView`) connecting `simbiguity-surf`,
//! `simbiguity-sky`, and `simbiguity-render`.

use std::string::String;
use std::vec::Vec;

use simbiguity_core::{Seconds, Simulation};
use simbiguity_math::{Mat4, Vec3};
use simbiguity_render::catalog_material::{catalog_material, Finish};
use simbiguity_render::{
    encode_frame, CommandBuffer, FrameBuf, Instances, Look, LookFlags, Maps, Material, Mesh,
    MeshId, OrbitCamera, Scene, Subsurface,
};
use simbiguity_surf::{SurfError, SurfZone};

use crate::geometry::{
    build_beach_mesh, build_horizon_ocean_mesh, fill_beach_vis_y, update_water_mesh,
};
use crate::lighting::apply_coastal_lighting;
use crate::markers::{
    build_buoy_offsets_into, build_spray_offsets_into, default_buoys, step_buoys, DriftBuoy,
    MAX_SPRAY_INSTANCES,
};
use crate::presets::{
    build_bathymetry, build_preset_surf, preset_camera, render_to_world_xz, PresetKind, DOMAIN_X_M,
    DOMAIN_Z_M, GRID_H, GRID_W,
};
use crate::readouts::{compute_fingerprint, format_readouts};
use crate::textures::{
    bake_beach_textures_cached, create_surf_textures, SurfTexCache, SurfTextures,
};
use crate::water_kernels::hash_texture_bytes;
use crate::water_textures::bake_water_textures_cached;

/// Running 3D breaking-surf, rip-current, and wet-swash coastal showcase.
pub struct SurfView {
    /// Active coastal preset (`Spilling`, `Plunging`, `Rip`, or `Longshore`).
    pub kind: PresetKind,
    /// Underlying 2D coastal hydrodynamics simulation.
    pub sim: SurfZone,
    /// Active solar hour (`6.0..=19.0`).
    pub hour: f64,
    /// 3D PBR scene graph.
    pub scene: Scene,
    /// Orbitable coastal viewpoint camera.
    pub camera: OrbitCamera,
    pub(crate) sun_dir: Vec3,
    pub(crate) ibl_version: u32,
    pub(crate) textures: SurfTextures,
    pub(crate) beach_mesh: MeshId,
    pub(crate) water_mesh: MeshId,
    pub(crate) spray_idx: usize,
    pub(crate) buoy_idx: usize,
    pub(crate) buoys: Vec<DriftBuoy>,
    pub(crate) mesh_version: u32,
    pub(crate) texture_versions: [u32; 5],
    pub(crate) water_hashes: [u64; 3],
    pub(crate) water_positions: Vec<Vec3>,
    pub(crate) beach_vis_y: Vec<f64>,
    pub(crate) tex_cache: SurfTexCache,
    pub(crate) buf: FrameBuf,
    pub(crate) out: CommandBuffer,
    pub(crate) text: String,
}

pub(crate) fn water_texture_hashes(scene: &Scene, textures: SurfTextures) -> [u64; 3] {
    [
        hash_texture_bytes(&scene.textures[textures.water_albedo.0 as usize].pixels),
        hash_texture_bytes(&scene.textures[textures.water_mr.0 as usize].pixels),
        hash_texture_bytes(&scene.textures[textures.water_normal.0 as usize].pixels),
    ]
}

#[inline(never)]
fn build_water_material(textures: SurfTextures) -> Material {
    let water_maps = Maps {
        albedo: Some(textures.water_albedo),
        metal_rough: Some(textures.water_mr),
        normal: Some(textures.water_normal),
        ..Maps::NONE
    };
    let mut water_mat = Material::textured(water_maps, 1.0, 0.0);
    water_mat.ior = 1.333;
    water_mat.clearcoat = 0.40;
    water_mat.clearcoat_roughness = 0.06;
    water_mat.subsurface = Subsurface {
        mfp: [0.05, 0.30, 0.36],
        scale: 1.0,
        single_scatter_albedo: [0.20, 0.85, 0.88],
        g: 0.72,
    };
    water_mat
}

pub(crate) struct InitialMeshes {
    pub(crate) beach_mesh: MeshId,
    pub(crate) water_mesh: MeshId,
    pub(crate) beach_vis_y: Vec<f64>,
    pub(crate) water_positions: Vec<Vec3>,
}

#[inline(never)]
pub(crate) fn init_scene_meshes(
    scene: &mut Scene,
    sim: &SurfZone,
    textures: SurfTextures,
) -> InitialMeshes {
    let horizon_mesh = scene.add_mesh(build_horizon_ocean_mesh());
    let beach_mesh = scene.add_mesh(build_beach_mesh(sim));
    let mut beach_vis_y = Vec::with_capacity(GRID_W * GRID_H);
    fill_beach_vis_y(sim, &mut beach_vis_y);
    let mut water_positions = Vec::with_capacity(GRID_W * GRID_H);
    let mut water_mesh_data = Mesh {
        vertices: Vec::with_capacity(GRID_W * GRID_H * 6),
        surface: Vec::with_capacity(GRID_W * GRID_H * 6),
        indices: Vec::with_capacity((GRID_W - 1) * (GRID_H - 1) * 6),
    };
    update_water_mesh(
        sim,
        &beach_vis_y,
        &mut water_positions,
        &mut water_mesh_data,
    );
    let water_mesh = scene.add_mesh(water_mesh_data);
    scene.dynamic_meshes.push(beach_mesh);
    scene.dynamic_meshes.push(water_mesh);

    let mut horizon_mat = catalog_material("water", Finish::Polished, 0.0, 0);
    horizon_mat.color = [0.012, 0.068, 0.165];
    horizon_mat.roughness = 0.09;
    horizon_mat.ior = 1.333;
    horizon_mat.transmission = 0.0;
    horizon_mat.subsurface = Subsurface::NONE;
    scene.add_node(horizon_mesh, Mat4::IDENTITY, horizon_mat);

    let beach_maps = Maps {
        albedo: Some(textures.beach_albedo),
        metal_rough: Some(textures.beach_mr),
        ..Maps::NONE
    };
    scene.add_node(
        beach_mesh,
        Mat4::IDENTITY,
        Material::textured(beach_maps, 1.0, 0.0),
    );
    scene.add_node(water_mesh, Mat4::IDENTITY, build_water_material(textures));

    InitialMeshes {
        beach_mesh,
        water_mesh,
        beach_vis_y,
        water_positions,
    }
}

#[inline(never)]
pub(crate) fn init_scene_instances(
    scene: &mut Scene,
    sim: &SurfZone,
    kind: PresetKind,
) -> (usize, usize, Vec<DriftBuoy>) {
    let spray_mesh = scene.add_mesh(Mesh::sphere(0.085, 5, 6));
    let spray_idx = scene.instances.len();
    let mut spray_mat = catalog_material("fresh-snow", Finish::Raw, 0.0, 0);
    spray_mat.color = [0.96, 0.98, 1.0];
    spray_mat.roughness = 0.85;
    let mut spray_offsets = Vec::with_capacity(MAX_SPRAY_INSTANCES);
    build_spray_offsets_into(sim, &mut spray_offsets);
    scene.instances.push(Instances {
        mesh: spray_mesh,
        material: spray_mat,
        scale: 1.0,
        offsets: spray_offsets,
    });

    let buoys = default_buoys(kind);
    let buoy_mesh = scene.add_mesh(Mesh::sphere(0.24, 8, 10));
    let buoy_idx = scene.instances.len();
    let mut buoy_offsets = Vec::with_capacity(buoys.len().max(16));
    build_buoy_offsets_into(sim, &buoys, &mut buoy_offsets);
    scene.instances.push(Instances {
        mesh: buoy_mesh,
        material: Material::debug_pbr([0.98, 0.38, 0.06], 0.25, 0.0),
        scale: 1.0,
        offsets: buoy_offsets,
    });

    (spray_idx, buoy_idx, buoys)
}

impl SurfView {
    /// Constructs one of the four coastal surf presets and warms it into a
    /// live, readable state.
    #[inline(never)]
    pub fn new(kind: PresetKind) -> Result<Self, SurfError> {
        let (sim, hour) = build_preset_surf(kind)?;

        let mut scene = Scene::new();
        Look::teaching(LookFlags::ALL.without_probes().without_taa()).apply_to_scene(&mut scene);

        let textures = create_surf_textures(&mut scene);
        let meshes = init_scene_meshes(&mut scene, &sim, textures);
        let (spray_idx, buoy_idx, buoys) = init_scene_instances(&mut scene, &sim, kind);

        let sun_dir = apply_coastal_lighting(&mut scene, hour, 1);
        let mut tex_cache = SurfTexCache::new(&sim);
        bake_beach_textures_cached(&mut scene, textures, &sim, &mut tex_cache);
        bake_water_textures_cached(&mut scene, textures, &sim, sun_dir, &mut tex_cache);
        let water_hashes = water_texture_hashes(&scene, textures);

        let mut buf = FrameBuf::new();
        buf.offsets.reserve(MAX_SPRAY_INSTANCES);

        let mut view = Self {
            kind,
            sim,
            hour,
            scene,
            camera: preset_camera(kind),
            sun_dir,
            ibl_version: 1,
            textures,
            beach_mesh: meshes.beach_mesh,
            water_mesh: meshes.water_mesh,
            spray_idx,
            buoy_idx,
            buoys,
            mesh_version: 1,
            texture_versions: [1; 5],
            water_hashes,
            water_positions: meshes.water_positions,
            beach_vis_y: meshes.beach_vis_y,
            tex_cache,
            buf,
            out: CommandBuffer::new(),
            text: String::with_capacity(512),
        };
        view.refresh_readouts();
        Ok(view)
    }

    /// Advances the surf simulation, drift buoys, 3D curling water mesh,
    /// spray particles, and wet-sand/foam/dye textures by `dt` seconds.
    pub fn step(&mut self, dt: f64) {
        if !(dt.is_finite() && dt > 0.0) {
            return;
        }
        let mut remaining = dt.min(20.0);
        while remaining > 1e-6 {
            let chunk = remaining.min(0.2);
            self.sim.step(Seconds(chunk));
            step_buoys(&self.sim, &mut self.buoys, chunk);
            remaining -= chunk;
        }
        self.rebuild_visuals(false, true);
    }

    /// Updates offshore wave height (`m`), period (`s`), incidence angle
    /// (`deg`), beach slope (`tan β`), and solar hour.
    #[inline(never)]
    pub fn set_params(
        &mut self,
        offshore_height: f64,
        wave_period: f64,
        angle_deg: f64,
        beach_slope: f64,
        hour: f64,
    ) -> Result<(), SurfError> {
        let slope_changed = (beach_slope - self.sim.params().beach_slope).abs() > 1e-4;
        if slope_changed {
            let bed = build_bathymetry(self.kind, beach_slope);
            self.sim.set_bathymetry(beach_slope, bed)?;
        }
        self.sim
            .set_swell(offshore_height, wave_period, angle_deg.to_radians())?;

        let next_hour = hour.clamp(6.0, 19.0);
        if (next_hour - self.hour).abs() > 1e-3 {
            self.hour = next_hour;
            self.ibl_version = self.ibl_version.wrapping_add(1).max(1);
            self.sun_dir = apply_coastal_lighting(&mut self.scene, self.hour, self.ibl_version);
        }

        for _ in 0..8 {
            self.sim.step(Seconds(0.15));
            step_buoys(&self.sim, &mut self.buoys, 0.15);
        }
        self.rebuild_visuals(slope_changed, true);
        Ok(())
    }

    /// Sets orbit camera spherical coordinates directly (for URL-hash captures).
    pub fn set_camera(&mut self, yaw: f64, pitch: f64, distance: f64) {
        if yaw.is_finite() {
            self.camera.yaw = yaw;
        }
        if pitch.is_finite() {
            self.camera.pitch = pitch;
        }
        if distance.is_finite() {
            self.camera.distance = distance;
        }
        self.camera.clamp();
    }

    /// Casts a 3D camera ray from canvas pixel `(px, py)` onto the coastal
    /// water plane (`y ≈ 0`) and injects a Rhodamine WT dye patch + drifter buoy.
    /// Returns `true` if the ray landed in the water.
    pub fn drop_dye_at_pixel(&mut self, px: f64, py: f64, width: f64, height: f64) -> bool {
        if !(px.is_finite() && py.is_finite() && width > 1.0 && height > 1.0) {
            return false;
        }
        let ray = self.camera.ray(px, py, width, height);
        if ray.dir.y.abs() < 1e-5 {
            return false;
        }
        let t = -ray.origin.y / ray.dir.y;
        if t <= 0.0 {
            return false;
        }
        let hit = ray.at(t);
        let (wx, wz) = render_to_world_xz(hit.x, hit.z);
        if !(0.0..=DOMAIN_X_M).contains(&wx) || !(0.0..=DOMAIN_Z_M).contains(&wz) {
            return false;
        }
        if self.sim.bed_at(wx, wz) >= -0.05 {
            return false;
        }
        self.drop_dye_world(wx, wz);
        true
    }

    /// Drops a Rhodamine WT fluorescent dye patch and floating drifter buoy at
    /// coastal world coordinates `(x_m, z_m)`.
    pub fn drop_dye_world(&mut self, x_m: f64, z_m: f64) {
        self.sim.inject_dye(x_m, z_m, 3.6, 1.35);
        if self.buoys.len() >= 14 {
            self.buoys.remove(0);
        }
        self.buoys.push(DriftBuoy { x_m, z_m });
        self.rebuild_visuals(false, false);
    }

    /// Drops a Rhodamine dye patch into the active surf zone or rip throat.
    pub fn drop_dye_default(&mut self) {
        let (x, z) = match self.kind {
            PresetKind::Rip => (DOMAIN_X_M * 0.56, DOMAIN_Z_M * 0.50),
            PresetKind::Longshore => (DOMAIN_X_M * 0.58, DOMAIN_Z_M * 0.26),
            _ => (DOMAIN_X_M * 0.58, DOMAIN_Z_M * 0.50),
        };
        self.drop_dye_world(x, z);
    }

    /// Clears all fluorescent dye tracers and extra drifter buoys.
    pub fn clear_dye(&mut self) {
        self.sim.apply(simbiguity_surf::SurfInput::ClearDye);
        self.buoys.clear();
        self.rebuild_visuals(false, false);
    }

    fn bump_texture_version(&mut self, id: simbiguity_render::TextureId) {
        if let Some(slot) = self.texture_versions.get_mut(id.0 as usize) {
            *slot = slot.wrapping_add(1).max(1);
        }
    }

    fn sync_water_texture_versions(&mut self) {
        let next = water_texture_hashes(&self.scene, self.textures);
        let water_ids = [
            self.textures.water_albedo,
            self.textures.water_mr,
            self.textures.water_normal,
        ];
        for (slot, id) in water_ids.into_iter().enumerate() {
            if next[slot] != self.water_hashes[slot] {
                self.water_hashes[slot] = next[slot];
                self.bump_texture_version(id);
            }
        }
    }

    fn rebuild_visuals(&mut self, rebuild_beach_mesh: bool, wave_field_changed: bool) {
        if rebuild_beach_mesh {
            let bmesh = build_beach_mesh(&self.sim);
            if let Some(slot) = self.scene.meshes.get_mut(self.beach_mesh.0 as usize) {
                *slot = bmesh;
            }
            fill_beach_vis_y(&self.sim, &mut self.beach_vis_y);
        }
        if rebuild_beach_mesh || wave_field_changed {
            self.tex_cache
                .refresh_static_fields(&self.sim, rebuild_beach_mesh);
        }
        if let Some(slot) = self.scene.meshes.get_mut(self.water_mesh.0 as usize) {
            update_water_mesh(
                &self.sim,
                &self.beach_vis_y,
                &mut self.water_positions,
                slot,
            );
        }
        if let Some(inst) = self.scene.instances.get_mut(self.spray_idx) {
            build_spray_offsets_into(&self.sim, &mut inst.offsets);
        }
        if let Some(inst) = self.scene.instances.get_mut(self.buoy_idx) {
            build_buoy_offsets_into(&self.sim, &self.buoys, &mut inst.offsets);
        }
        if bake_beach_textures_cached(
            &mut self.scene,
            self.textures,
            &self.sim,
            &mut self.tex_cache,
        ) {
            self.bump_texture_version(self.textures.beach_albedo);
            self.bump_texture_version(self.textures.beach_mr);
        }
        bake_water_textures_cached(
            &mut self.scene,
            self.textures,
            &self.sim,
            self.sun_dir,
            &mut self.tex_cache,
        );
        self.sync_water_texture_versions();
        self.mesh_version = self.mesh_version.wrapping_add(1).max(1);
        self.refresh_readouts();
    }

    pub(crate) fn refresh_readouts(&mut self) {
        let dye_active = self.sim.dye().iter().any(|&d| d > 0.05);
        format_readouts(self.kind, &self.sim, self.hour, dye_active, &mut self.text);
    }

    /// Encodes one WebGL2 draw-command buffer frame for viewport `width × height`.
    pub fn encode(&mut self, width: u32, height: u32) -> usize {
        encode_frame(
            &self.scene,
            &self.camera,
            width.max(1),
            height.max(1),
            &mut self.buf,
            &mut self.out,
        );
        self.out.words().len()
    }

    /// Pointer to the encoded command buffer words.
    pub fn commands_ptr(&self) -> *const u32 {
        self.out.words().as_ptr()
    }

    /// Pointer to the UTF-8 JSON readout buffer.
    pub fn text_ptr(&self) -> *const u8 {
        self.text.as_ptr()
    }

    /// Byte length of the UTF-8 JSON readout buffer.
    pub fn text_len(&self) -> usize {
        self.text.len()
    }

    /// Monotonically increasing revision counter bumped whenever mesh or texture changes.
    pub fn mesh_version(&self) -> u32 {
        self.mesh_version
    }

    /// Per-texture monotonic revision counter (`0` for an invalid texture id).
    pub fn texture_version(&self, id: u32) -> u32 {
        self.texture_versions.get(id as usize).copied().unwrap_or(0)
    }

    /// Bit-exact FNV-1a 64-bit fingerprint over elevation, currents, foam, dye,
    /// and swash wetness fields for native-vs-WASM determinism checks.
    pub fn fingerprint(&self) -> u64 {
        compute_fingerprint(&self.sim)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    use simbiguity_core::timing::{check_ratio_budget, measure_interleaved_ratio};

    use crate::geometry::build_water_mesh;
    use crate::markers::{build_buoy_offsets, build_spray_offsets};
    use crate::textures::bake_beach_textures;
    use crate::water_textures::bake_water_textures;

    fn full_rebuild_visuals(view: &mut SurfView, rebuild_beach_mesh: bool) {
        if rebuild_beach_mesh {
            let bmesh = build_beach_mesh(&view.sim);
            if let Some(slot) = view.scene.meshes.get_mut(view.beach_mesh.0 as usize) {
                *slot = bmesh;
            }
        }
        let wmesh = build_water_mesh(&view.sim);
        if let Some(slot) = view.scene.meshes.get_mut(view.water_mesh.0 as usize) {
            *slot = wmesh;
        }
        if let Some(inst) = view.scene.instances.get_mut(view.spray_idx) {
            inst.offsets = build_spray_offsets(&view.sim);
        }
        if let Some(inst) = view.scene.instances.get_mut(view.buoy_idx) {
            inst.offsets = build_buoy_offsets(&view.sim, &view.buoys);
        }
        bake_beach_textures(&mut view.scene, view.textures, &view.sim);
        bake_water_textures(&mut view.scene, view.textures, &view.sim, view.sun_dir);
        view.mesh_version = view.mesh_version.wrapping_add(1).max(1);
        view.refresh_readouts();
    }

    fn assert_views_bit_identical(fast: &mut SurfView, reference: &mut SurfView, stage: &str) {
        assert_eq!(
            fast.encode(640, 400),
            reference.encode(640, 400),
            "{stage}: command word count mismatch"
        );
        assert_eq!(
            fast.out.words(),
            reference.out.words(),
            "{stage}: encoded command words mismatch"
        );
        assert_eq!(
            fast.scene.meshes.len(),
            reference.scene.meshes.len(),
            "{stage}: mesh count mismatch"
        );
        for (idx, (m_fast, m_ref)) in fast
            .scene
            .meshes
            .iter()
            .zip(reference.scene.meshes.iter())
            .enumerate()
        {
            assert_eq!(
                m_fast.vertices, m_ref.vertices,
                "{stage}: mesh {idx} vertices"
            );
            assert_eq!(m_fast.surface, m_ref.surface, "{stage}: mesh {idx} surface");
            assert_eq!(m_fast.indices, m_ref.indices, "{stage}: mesh {idx} indices");
        }
        for (idx, (t_fast, t_ref)) in fast
            .scene
            .textures
            .iter()
            .zip(reference.scene.textures.iter())
            .enumerate()
        {
            assert_eq!(t_fast.pixels, t_ref.pixels, "{stage}: texture {idx} pixels");
        }
        assert_eq!(fast.text, reference.text, "{stage}: readouts mismatch");
    }

    /// Verifies the incremental buffer-reusing frame path produces bit-identical
    /// encoded command words, meshes, all five textures, and readouts compared
    /// to a forced full rebuild across stepping, dye injection, clearing, and
    /// parameter/slope changes, and keeps beach texture versions stable when
    /// sand inputs are unchanged.
    #[test]
    fn surf_incremental_frame_matches_full_rebuild_bit_for_bit() {
        let mut fast = SurfView::new(PresetKind::Rip).expect("fast rip view");
        let mut reference = SurfView::new(PresetKind::Rip).expect("ref rip view");
        full_rebuild_visuals(&mut reference, true);
        assert_views_bit_identical(&mut fast, &mut reference, "initial");
        assert_eq!(fast.texture_version(99), 0);

        for step_idx in 0..3 {
            fast.step(0.22);
            let mut rem = 0.22_f64;
            while rem > 1e-6 {
                let chunk = rem.min(0.2);
                reference.sim.step(Seconds(chunk));
                step_buoys(&reference.sim, &mut reference.buoys, chunk);
                rem -= chunk;
            }
            full_rebuild_visuals(&mut reference, false);
            assert_views_bit_identical(&mut fast, &mut reference, &format!("step-{step_idx}"));
        }

        // Injecting and clearing dye leaves beach sand unchanged -> beach
        // texture versions must stay unchanged while water textures advance.
        let beach_albedo_v0 = fast.texture_version(fast.textures.beach_albedo.0);
        let beach_mr_v0 = fast.texture_version(fast.textures.beach_mr.0);
        let water_v0 = fast.texture_version(fast.textures.water_albedo.0);

        fast.drop_dye_world(DOMAIN_X_M * 0.52, DOMAIN_Z_M * 0.48);
        reference
            .sim
            .inject_dye(DOMAIN_X_M * 0.52, DOMAIN_Z_M * 0.48, 3.6, 1.35);
        if reference.buoys.len() >= 14 {
            reference.buoys.remove(0);
        }
        reference.buoys.push(DriftBuoy {
            x_m: DOMAIN_X_M * 0.52,
            z_m: DOMAIN_Z_M * 0.48,
        });
        full_rebuild_visuals(&mut reference, false);
        assert_views_bit_identical(&mut fast, &mut reference, "drop_dye");
        assert_eq!(
            fast.texture_version(fast.textures.beach_albedo.0),
            beach_albedo_v0
        );
        assert_eq!(fast.texture_version(fast.textures.beach_mr.0), beach_mr_v0);
        assert!(fast.texture_version(fast.textures.water_albedo.0) > water_v0);

        fast.clear_dye();
        reference.sim.apply(simbiguity_surf::SurfInput::ClearDye);
        reference.buoys.clear();
        full_rebuild_visuals(&mut reference, false);
        assert_views_bit_identical(&mut fast, &mut reference, "clear_dye");
        assert_eq!(
            fast.texture_version(fast.textures.beach_albedo.0),
            beach_albedo_v0
        );
        assert_eq!(fast.texture_version(fast.textures.beach_mr.0), beach_mr_v0);

        // Changing beach slope rebuilds the beach mesh and beach textures.
        fast.set_params(1.75, 9.5, 10.0, 0.085, 16.8)
            .expect("fast set_params");
        let bed = build_bathymetry(reference.kind, 0.085);
        reference
            .sim
            .set_bathymetry(0.085, bed)
            .expect("ref bathymetry");
        reference
            .sim
            .set_swell(1.75, 9.5, 10.0_f64.to_radians())
            .expect("ref swell");
        reference.hour = 16.8;
        reference.ibl_version = reference.ibl_version.wrapping_add(1).max(1);
        reference.sun_dir =
            apply_coastal_lighting(&mut reference.scene, reference.hour, reference.ibl_version);
        for _ in 0..8 {
            reference.sim.step(Seconds(0.15));
            step_buoys(&reference.sim, &mut reference.buoys, 0.15);
        }
        full_rebuild_visuals(&mut reference, true);
        assert_views_bit_identical(&mut fast, &mut reference, "set_params");
        assert!(fast.texture_version(fast.textures.beach_albedo.0) > beach_albedo_v0);
    }

    /// Plan acceptance (`surf_paused_frame_uploads_no_water_texture == 0`):
    /// verifies zero water texture version bumps occur when paused (`step(0.0)`,
    /// camera-only redraw, or re-baking identical state), and that versions bump
    /// only for textures whose baked bytes actually change.
    #[test]
    fn surf_paused_frame_uploads_no_water_texture() {
        let mut view = SurfView::new(PresetKind::Rip).expect("rip view");
        let v_before = [
            view.texture_version(view.textures.water_albedo.0),
            view.texture_version(view.textures.water_mr.0),
            view.texture_version(view.textures.water_normal.0),
        ];

        // Paused frame: zero-dt step, camera orbit, and re-encode must not bump versions.
        view.step(0.0);
        view.camera.orbit(0.12, -0.04);
        assert!(view.encode(800, 500) > 0);
        // Even an explicit water re-bake + version sync on unchanged sim state
        // hashes identically -> 0 bumps.
        bake_water_textures_cached(
            &mut view.scene,
            view.textures,
            &view.sim,
            view.sun_dir,
            &mut view.tex_cache,
        );
        view.sync_water_texture_versions();
        view.rebuild_visuals(false, false);

        let v_after_pause = [
            view.texture_version(view.textures.water_albedo.0),
            view.texture_version(view.textures.water_mr.0),
            view.texture_version(view.textures.water_normal.0),
        ];
        let bumps: u32 = v_after_pause
            .iter()
            .zip(v_before.iter())
            .map(|(a, b)| a - b)
            .sum();
        assert_eq!(bumps, 0, "paused frame must produce 0 water texture bumps");

        // Advancing time changes water bytes -> versions advance.
        view.step(0.22);
        assert!(view.texture_version(view.textures.water_albedo.0) > v_before[0]);
        assert!(view.texture_version(view.textures.water_normal.0) > v_before[2]);
    }

    /// Plan acceptance (`surf_browser_ratio <= 60` scalar, `<= 40` SIMD):
    /// verifies `site/bench-budget.txt` pins `max_ratio surf <= 60.0` and
    /// `max_ratio surf_simd <= 40.0`, and that the Plunging benchmark preset
    /// bakes water textures and encodes cleanly.
    #[test]
    fn surf_browser_ratio() {
        let budget_path =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../site/bench-budget.txt");
        let text = std::fs::read_to_string(&budget_path)
            .unwrap_or_else(|e| panic!("read {}: {e}", budget_path.display()));
        let read_ratio = |key: &str| -> f64 {
            text.lines()
                .find_map(|line| {
                    let mut parts = line.split_whitespace();
                    if parts.next() == Some("max_ratio") && parts.next() == Some(key) {
                        parts.next().and_then(|v| v.parse::<f64>().ok())
                    } else {
                        None
                    }
                })
                .unwrap_or_else(|| panic!("missing max_ratio {key} in site/bench-budget.txt"))
        };
        let scalar_ceiling = read_ratio("surf");
        let simd_ceiling = read_ratio("surf_simd");
        assert!(
            scalar_ceiling <= 60.0,
            "surf scalar browser ratio ceiling {scalar_ceiling} exceeded 60.0"
        );
        assert!(
            simd_ceiling <= 40.0,
            "surf_simd browser ratio ceiling {simd_ceiling} exceeded 40.0"
        );
        let mut view = SurfView::new(PresetKind::Plunging).expect("plunging benchmark view");
        view.step(0.22);
        bake_water_textures_cached(
            &mut view.scene,
            view.textures,
            &view.sim,
            view.sun_dir,
            &mut view.tex_cache,
        );
        assert_eq!(
            view.scene.textures[view.textures.water_albedo.0 as usize]
                .pixels
                .len(),
            (crate::SURF_TEX_SIZE * crate::SURF_TEX_SIZE * 4) as usize
        );
        assert!(view.encode(800, 500) > 0);
    }

    /// Plan acceptance (`surf_live_frame_cost_ratio <= 0.25`): measures the
    /// interleaved ratio of the buffer-reusing incremental frame to a forced
    /// full rebuild on `PresetKind::Rip` and prints a stage-by-stage breakdown.
    #[test]
    #[ignore = "same_run_ratio"]
    fn surf_live_frame_cost_ratio() {
        let mut fast = SurfView::new(PresetKind::Rip).expect("fast rip view");
        let mut full = SurfView::new(PresetKind::Rip).expect("full rip view");

        // One warm-up frame on each view.
        fast.step(0.22);
        let _ = fast.encode(800, 500);
        full.sim.step(Seconds(0.2));
        step_buoys(&full.sim, &mut full.buoys, 0.2);
        full.sim.step(Seconds(0.02));
        step_buoys(&full.sim, &mut full.buoys, 0.02);
        full_rebuild_visuals(&mut full, false);
        let _ = full.encode(800, 500);

        // Print stage-by-stage before/after breakdown over one live frame.
        let mut stage_fast = SurfView::new(PresetKind::Rip).expect("stage fast");
        let mut stage_full = SurfView::new(PresetKind::Rip).expect("stage full");
        stage_fast.step(0.22);
        let _ = stage_fast.encode(800, 500);
        stage_full.step(0.22);
        let _ = stage_full.encode(800, 500);

        let t0 = Instant::now();
        stage_full.sim.step(Seconds(0.2));
        step_buoys(&stage_full.sim, &mut stage_full.buoys, 0.2);
        stage_full.sim.step(Seconds(0.02));
        step_buoys(&stage_full.sim, &mut stage_full.buoys, 0.02);
        let full_sim_ms = t0.elapsed().as_secs_f64() * 1e3;

        let t1 = Instant::now();
        let wm = build_water_mesh(&stage_full.sim);
        stage_full.scene.meshes[stage_full.water_mesh.0 as usize] = wm;
        let full_mesh_ms = t1.elapsed().as_secs_f64() * 1e3;

        let t2 = Instant::now();
        stage_full.scene.instances[stage_full.spray_idx].offsets =
            build_spray_offsets(&stage_full.sim);
        stage_full.scene.instances[stage_full.buoy_idx].offsets =
            build_buoy_offsets(&stage_full.sim, &stage_full.buoys);
        let full_markers_ms = t2.elapsed().as_secs_f64() * 1e3;

        let t3 = Instant::now();
        bake_beach_textures(&mut stage_full.scene, stage_full.textures, &stage_full.sim);
        let full_beach_ms = t3.elapsed().as_secs_f64() * 1e3;

        let t4 = Instant::now();
        bake_water_textures(
            &mut stage_full.scene,
            stage_full.textures,
            &stage_full.sim,
            stage_full.sun_dir,
        );
        let full_water_ms = t4.elapsed().as_secs_f64() * 1e3;

        let t5 = Instant::now();
        let _ = stage_full.encode(800, 500);
        let full_encode_ms = t5.elapsed().as_secs_f64() * 1e3;

        let f0 = Instant::now();
        stage_fast.sim.step(Seconds(0.2));
        step_buoys(&stage_fast.sim, &mut stage_fast.buoys, 0.2);
        stage_fast.sim.step(Seconds(0.02));
        step_buoys(&stage_fast.sim, &mut stage_fast.buoys, 0.02);
        let fast_sim_ms = f0.elapsed().as_secs_f64() * 1e3;

        let f1 = Instant::now();
        update_water_mesh(
            &stage_fast.sim,
            &stage_fast.beach_vis_y,
            &mut stage_fast.water_positions,
            &mut stage_fast.scene.meshes[stage_fast.water_mesh.0 as usize],
        );
        let fast_mesh_ms = f1.elapsed().as_secs_f64() * 1e3;

        let f2 = Instant::now();
        build_spray_offsets_into(
            &stage_fast.sim,
            &mut stage_fast.scene.instances[stage_fast.spray_idx].offsets,
        );
        build_buoy_offsets_into(
            &stage_fast.sim,
            &stage_fast.buoys,
            &mut stage_fast.scene.instances[stage_fast.buoy_idx].offsets,
        );
        let fast_markers_ms = f2.elapsed().as_secs_f64() * 1e3;

        let f3 = Instant::now();
        let _ = bake_beach_textures_cached(
            &mut stage_fast.scene,
            stage_fast.textures,
            &stage_fast.sim,
            &mut stage_fast.tex_cache,
        );
        let fast_beach_ms = f3.elapsed().as_secs_f64() * 1e3;

        let f4 = Instant::now();
        bake_water_textures_cached(
            &mut stage_fast.scene,
            stage_fast.textures,
            &stage_fast.sim,
            stage_fast.sun_dir,
            &mut stage_fast.tex_cache,
        );
        let fast_water_ms = f4.elapsed().as_secs_f64() * 1e3;

        let f5 = Instant::now();
        let _ = stage_fast.encode(800, 500);
        let fast_encode_ms = f5.elapsed().as_secs_f64() * 1e3;

        std::eprintln!(
            "SURF_STAGE_BREAKDOWN (ms) — Rip preset:\n  \
             sim_step:    full={full_sim_ms:.3}  fast={fast_sim_ms:.3}\n  \
             water_mesh:  full={full_mesh_ms:.3}  fast={fast_mesh_ms:.3}\n  \
             markers:     full={full_markers_ms:.3}  fast={fast_markers_ms:.3}\n  \
             beach_bake:  full={full_beach_ms:.3}  fast={fast_beach_ms:.3}\n  \
             water_bake:  full={full_water_ms:.3}  fast={fast_water_ms:.3}\n  \
             encode:      full={full_encode_ms:.3}  fast={fast_encode_ms:.3}"
        );

        let measurement = measure_interleaved_ratio(
            7,
            || {
                fast.step(0.22);
                let _ = core::hint::black_box(fast.encode(800, 500));
            },
            || {
                full.sim.step(Seconds(0.2));
                step_buoys(&full.sim, &mut full.buoys, 0.2);
                full.sim.step(Seconds(0.02));
                step_buoys(&full.sim, &mut full.buoys, 0.02);
                full_rebuild_visuals(&mut full, false);
                let _ = core::hint::black_box(full.encode(800, 500));
            },
        );
        std::eprintln!(
            "SURF_LIVE_FRAME_COST_RATIO: median={:.3}x (range {:.3}x..{:.3}x; fast={:.3} ms vs full={:.3} ms)",
            measurement.median_ratio,
            measurement.min_ratio,
            measurement.max_ratio,
            measurement.median_subject_ms,
            measurement.median_reference_ms,
        );
        check_ratio_budget(&measurement, 0.25, true, "surf_live_frame_cost_ratio")
            .unwrap_or_else(|e| panic!("{e}"));
    }
}
