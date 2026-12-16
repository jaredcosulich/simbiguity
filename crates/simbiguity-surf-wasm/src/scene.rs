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

use crate::geometry::{build_beach_mesh, build_horizon_ocean_mesh, build_water_mesh};
use crate::lighting::apply_coastal_lighting;
use crate::markers::{
    build_buoy_offsets, build_spray_offsets, default_buoys, step_buoys, DriftBuoy,
};
use crate::presets::{
    build_bathymetry, build_preset_surf, preset_camera, render_to_world_xz, PresetKind, DOMAIN_X_M,
    DOMAIN_Z_M,
};
use crate::readouts::{compute_fingerprint, format_readouts};
use crate::textures::{
    bake_beach_textures, bake_water_textures, create_surf_textures, SurfTextures,
};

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
    sun_dir: Vec3,
    ibl_version: u32,
    textures: SurfTextures,
    beach_mesh: MeshId,
    water_mesh: MeshId,
    spray_idx: usize,
    buoy_idx: usize,
    buoys: Vec<DriftBuoy>,
    mesh_version: u32,
    buf: FrameBuf,
    out: CommandBuffer,
    text: String,
}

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

impl SurfView {
    /// Constructs one of the four coastal surf presets and warms it into a
    /// live, readable state.
    pub fn new(kind: PresetKind) -> Result<Self, SurfError> {
        let (sim, hour) = build_preset_surf(kind)?;

        let mut scene = Scene::new();
        Look::teaching(LookFlags::ALL.without_probes().without_taa()).apply_to_scene(&mut scene);

        let textures = create_surf_textures(&mut scene);
        let horizon_mesh = scene.add_mesh(build_horizon_ocean_mesh());
        let beach_mesh = scene.add_mesh(build_beach_mesh(&sim));
        let water_mesh = scene.add_mesh(build_water_mesh(&sim));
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

        let spray_mesh = scene.add_mesh(Mesh::sphere(0.085, 5, 6));
        let spray_idx = scene.instances.len();
        let mut spray_mat = catalog_material("fresh-snow", Finish::Raw, 0.0, 0);
        spray_mat.color = [0.96, 0.98, 1.0];
        spray_mat.roughness = 0.85;
        scene.instances.push(Instances {
            mesh: spray_mesh,
            material: spray_mat,
            scale: 1.0,
            offsets: build_spray_offsets(&sim),
        });

        let buoys = default_buoys(kind);
        let buoy_mesh = scene.add_mesh(Mesh::sphere(0.24, 8, 10));
        let buoy_idx = scene.instances.len();
        scene.instances.push(Instances {
            mesh: buoy_mesh,
            material: Material::debug_pbr([0.98, 0.38, 0.06], 0.25, 0.0),
            scale: 1.0,
            offsets: build_buoy_offsets(&sim, &buoys),
        });

        let sun_dir = apply_coastal_lighting(&mut scene, hour, 1);
        bake_beach_textures(&mut scene, textures, &sim);
        bake_water_textures(&mut scene, textures, &sim, sun_dir);

        let mut view = Self {
            kind,
            sim,
            hour,
            scene,
            camera: preset_camera(kind),
            sun_dir,
            ibl_version: 1,
            textures,
            beach_mesh,
            water_mesh,
            spray_idx,
            buoy_idx,
            buoys,
            mesh_version: 1,
            buf: FrameBuf::new(),
            out: CommandBuffer::new(),
            text: String::new(),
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
        self.rebuild_visuals(false);
    }

    /// Updates offshore wave height (`m`), period (`s`), incidence angle
    /// (`deg`), beach slope (`tan β`), and solar hour.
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
        self.rebuild_visuals(slope_changed);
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
        self.rebuild_visuals(false);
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
        self.rebuild_visuals(false);
    }

    fn rebuild_visuals(&mut self, rebuild_beach_mesh: bool) {
        if rebuild_beach_mesh {
            let bmesh = build_beach_mesh(&self.sim);
            if let Some(slot) = self.scene.meshes.get_mut(self.beach_mesh.0 as usize) {
                *slot = bmesh;
            }
        }
        let wmesh = build_water_mesh(&self.sim);
        if let Some(slot) = self.scene.meshes.get_mut(self.water_mesh.0 as usize) {
            *slot = wmesh;
        }
        if let Some(inst) = self.scene.instances.get_mut(self.spray_idx) {
            inst.offsets = build_spray_offsets(&self.sim);
        }
        if let Some(inst) = self.scene.instances.get_mut(self.buoy_idx) {
            inst.offsets = build_buoy_offsets(&self.sim, &self.buoys);
        }
        bake_beach_textures(&mut self.scene, self.textures, &self.sim);
        bake_water_textures(&mut self.scene, self.textures, &self.sim, self.sun_dir);
        self.mesh_version = self.mesh_version.wrapping_add(1).max(1);
        self.refresh_readouts();
    }

    fn refresh_readouts(&mut self) {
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

    /// Bit-exact FNV-1a 64-bit fingerprint over elevation, currents, foam, dye,
    /// and swash wetness fields for native-vs-WASM determinism checks.
    pub fn fingerprint(&self) -> u64 {
        compute_fingerprint(&self.sim)
    }
}
