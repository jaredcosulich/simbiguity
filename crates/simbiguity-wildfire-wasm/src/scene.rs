//! 3D PBR wildfire scene orchestrator composing terrain, burning conifer canopy,
//! HDR emissive fireline ribbons, wind-carried embers, dynamic firelight, and
//! downwind volumetric smoke.

use alloc::vec::Vec;

use simbiguity_math::{Mat4, Vec3};
use simbiguity_render::{
    encode_frame, CommandBuffer, FrameBuf, InstanceSet, Instances, Look, LookFlags, Maps, Material,
    MeshId, OrbitCamera, Scene, Shading, TextureId,
};

use crate::geometry::{
    build_conifer_mesh, build_ember_mesh, build_flame_mesh, build_terrain_mesh, conifer_instances,
    ember_offsets, sample_terrain_height, world_to_render,
};
use crate::lighting::apply_wildfire_lighting;
use crate::pick::pick_terrain;
use crate::presets::{CELL_SIZE_M, GRID_H, GRID_W};
use crate::scenes::WildfireScene;
use crate::textures::{bake_wildfire_textures, create_surface_texture, BlackbodyLut};

/// Render context for the 3D PBR wildfire demo.
pub struct WildfireRender {
    /// 3D PBR scene.
    pub scene: Scene,
    /// Orbitable perspective camera.
    pub camera: OrbitCamera,
    lut: BlackbodyLut,
    terrain_tex: TextureId,
    glow_tex: TextureId,
    flame_mesh: MeshId,
    mesh_version: u32,
    firelight_count: usize,
    /// Reusable frame scratch buffer.
    pub buf: FrameBuf,
    /// Encoded draw-command buffer.
    pub out: CommandBuffer,
}

impl WildfireRender {
    /// Constructs a new 3D PBR wildfire render context from `ws`.
    pub fn new(ws: &WildfireScene) -> Self {
        let mut scene = Scene::new();
        Look::teaching(LookFlags::ALL.without_probes()).apply_to_scene(&mut scene);

        let lut = BlackbodyLut::new();
        let terrain_tex = create_surface_texture(&mut scene);
        let glow_tex = create_surface_texture(&mut scene);

        let terrain_mesh = scene.add_mesh(build_terrain_mesh(ws));
        let flame_mesh = scene.add_mesh(build_flame_mesh(ws));
        let conifer_mesh = scene.add_mesh(build_conifer_mesh());
        let ember_mesh = scene.add_mesh(build_ember_mesh());
        scene.dynamic_meshes.push(flame_mesh);

        let terrain_maps = Maps {
            albedo: Some(terrain_tex),
            ..Maps::NONE
        };
        let terrain_mat = Material::textured(terrain_maps, 0.96, 0.0);
        scene.add_node(terrain_mesh, Mat4::IDENTITY, terrain_mat);

        let glow_maps = Maps {
            albedo: Some(glow_tex),
            ..Maps::NONE
        };
        let glow_mat = Material::textured(glow_maps, 0.95, 0.0).with_emissive(3.8);
        scene.add_node(flame_mesh, Mat4::IDENTITY, glow_mat);

        // Instanced conifer canopy tinted per-instance from lush green -> scorched orange -> blackened snag.
        scene.instance_sets.push(InstanceSet {
            mesh: conifer_mesh,
            material: Material::textured(Maps::NONE, 0.92, 0.0),
            transforms: conifer_instances(ws),
            lods: Vec::new(),
            impostor: None,
            casts_shadow: false,
        });

        // Self-lit additive ember particles lofted downwind from active flames.
        scene.instances.push(Instances {
            mesh: ember_mesh,
            material: Material {
                shading: Shading::Glow,
                ..Material::emissive([1.0, 0.56, 0.14], 0.5, 4.5)
            },
            scale: 0.06,
            offsets: ember_offsets(ws),
        });

        bake_wildfire_textures(&mut scene, terrain_tex, glow_tex, ws, &lut);
        let firelight_count = apply_wildfire_lighting(&mut scene, ws);

        let cx = 0.5 * GRID_W as f64 * CELL_SIZE_M;
        let cz = 0.5 * GRID_H as f64 * CELL_SIZE_M;
        let cy = sample_terrain_height(ws, cx, cz);

        Self {
            scene,
            camera: OrbitCamera {
                target: world_to_render(Vec3::new(cx, cy, cz)),
                yaw: 0.62,
                pitch: 0.56,
                distance: 22.0,
                min_pitch: 0.12,
                max_pitch: 1.48,
                min_distance: 4.0,
                max_distance: 64.0,
                ..OrbitCamera::default()
            },
            lut,
            terrain_tex,
            glow_tex,
            flame_mesh,
            mesh_version: 1,
            firelight_count,
            buf: FrameBuf::new(),
            out: CommandBuffer::new(),
        }
    }

    /// Synchronizes textures, HDR flame ribbons, conifer charring, embers,
    /// dynamic firelight, and volumetric smoke from the physics scene.
    pub fn sync(&mut self, ws: &WildfireScene) {
        if let Some(slot) = self.scene.meshes.get_mut(self.flame_mesh.0 as usize) {
            *slot = build_flame_mesh(ws);
        }
        if let Some(set) = self.scene.instance_sets.first_mut() {
            set.transforms = conifer_instances(ws);
        }
        if let Some(embers) = self.scene.instances.first_mut() {
            embers.offsets = ember_offsets(ws);
        }
        bake_wildfire_textures(
            &mut self.scene,
            self.terrain_tex,
            self.glow_tex,
            ws,
            &self.lut,
        );
        self.firelight_count = apply_wildfire_lighting(&mut self.scene, ws);
        self.mesh_version = self.mesh_version.wrapping_add(1);
    }

    /// Current dynamic mesh version counter.
    pub const fn mesh_version(&self) -> u32 {
        self.mesh_version
    }

    /// Number of active dynamic firelight point lights in the scene.
    pub const fn firelight_count(&self) -> usize {
        self.firelight_count
    }

    /// Casts a viewport ray against the 3D terrain heightfield, returning `(x_m, z_m)`.
    pub fn pick(
        &self,
        ws: &WildfireScene,
        screen_x: f64,
        screen_y: f64,
        width: f64,
        height: f64,
    ) -> Option<(f64, f64)> {
        pick_terrain(&self.camera, ws, screen_x, screen_y, width, height)
    }

    /// Encodes the 3D frame into `self.out`.
    pub fn encode(&mut self, width: u32, height: u32) {
        encode_frame(
            &self.scene,
            &self.camera,
            width.max(1),
            height.max(1),
            &mut self.buf,
            &mut self.out,
        );
    }
}
