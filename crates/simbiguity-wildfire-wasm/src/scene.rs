//! 3D PBR wildfire scene orchestrator composing terrain, burning conifer canopy,
//! HDR emissive fireline ribbons, wind-carried embers, dynamic firelight, and
//! downwind volumetric smoke.

use alloc::vec::Vec;

use simbiguity_math::float::{clamp_f64, cos, sin, sqrt};
use simbiguity_math::{Mat4, Vec3};
use simbiguity_render::{
    attach_layered_ground, encode_frame, eval_ground_layers, ClipmapConfig, CommandBuffer,
    FrameBuf, GroundFieldSample, GroundLayerWeights, Heightfield, InstanceSet, Instances, Look,
    Maps, Material, MeshId, OrbitCamera, Scene, Shading, TextureId,
};
use simbiguity_wildfire::CellBurnState;

use crate::geometry::{
    build_conifer_mesh, build_ember_mesh, build_flame_mesh, conifer_instances, ember_offsets,
    render_to_world_xz, sample_terrain_height, world_to_render, HORIZ_SCALE, VERT_SCALE,
};
use crate::lighting::apply_wildfire_lighting;
use crate::pick::pick_terrain;
use crate::presets::{CELL_SIZE_M, GRID_H, GRID_W};
use crate::scenes::WildfireScene;
use crate::textures::{bake_wildfire_textures, create_surface_texture, BlackbodyLut};

struct WildfireGroundHeightfield<'a> {
    ws: &'a WildfireScene,
}

impl WildfireGroundHeightfield<'_> {
    fn sample_cell_weights(&self, rx: f64, rz: f64) -> (f64, f32, f32, f32, f32, bool) {
        let domain_x = (GRID_W as f64) * CELL_SIZE_M;
        let domain_z = (GRID_H as f64) * CELL_SIZE_M;
        let (wx, wz) = render_to_world_xz(rx, rz);
        let inside = (0.0..=domain_x).contains(&wx) && (0.0..=domain_z).contains(&wz);
        let cx = clamp_f64(wx, 0.0, domain_x);
        let cz = clamp_f64(wz, 0.0, domain_z);
        let h_edge = sample_terrain_height(self.ws, cx, cz);

        if !inside {
            let ox = (wx - cx) * HORIZ_SCALE;
            let oz = (wz - cz) * HORIZ_SCALE;
            let dist = sqrt(ox * ox + oz * oz);
            let hills = (1.6 * sin(rx * 0.055 + rz * 0.042) + 0.9 * cos(rx * 0.095 - rz * 0.075))
                * clamp_f64(dist / 8.0, 0.0, 1.0);
            let y = (h_edge * VERT_SCALE + hills).clamp(-3.2, 20.0);
            return (y, 0.0, 0.0, 0.0, 0.44, false);
        }

        // Bilinearly blend burn state, moisture wetness, and firebreak mask across cells.
        let fx = clamp_f64(wx / CELL_SIZE_M - 0.5, 0.0, (GRID_W - 1) as f64);
        let fz = clamp_f64(wz / CELL_SIZE_M - 0.5, 0.0, (GRID_H - 1) as f64);
        let x0 = (fx as usize).min(GRID_W - 1);
        let z0 = (fz as usize).min(GRID_H - 1);
        let x1 = (x0 + 1).min(GRID_W - 1);
        let z1 = (z0 + 1).min(GRID_H - 1);
        let tx = (fx - x0 as f64) as f32;
        let tz = (fz - z0 as f64) as f32;
        let ws = [
            (1.0 - tx) * (1.0 - tz),
            tx * (1.0 - tz),
            (1.0 - tx) * tz,
            tx * tz,
        ];
        let idxs = [
            z0 * GRID_W + x0,
            z0 * GRID_W + x1,
            z1 * GRID_W + x0,
            z1 * GRID_W + x1,
        ];

        let burns = self.ws.fire.burn_states();
        let fuels = self.ws.fire.fuel_codes();
        let moisture = &self.ws.moisture_f64;
        let base_m = self.ws.dead_moisture;

        let mut burned = 0.0f32;
        let mut wetness = 0.0f32;
        let mut path = 0.0f32;
        let mut cover_moist = 0.0f32;

        for (k, &idx) in idxs.iter().enumerate() {
            let wk = ws[k];
            let b = match burns[idx] {
                CellBurnState::Burned => 1.0,
                CellBurnState::Burning => 0.78,
                CellBurnState::Unburned => 0.0,
            };
            burned += b * wk;

            let excess = (moisture[idx] - base_m).max(0.0);
            let wet = clamp_f64(excess * 2.4, 0.0, 1.0) as f32;
            wetness += wet * wk;

            let code = fuels[idx];
            if code == 0 {
                path += wk;
                cover_moist += 0.24 * wk;
            } else if code <= 3 || (101..=109).contains(&code) {
                cover_moist += 0.38 * wk;
            } else if code <= 7 || (121..=149).contains(&code) {
                cover_moist += 0.28 * wk;
            } else {
                cover_moist += 0.56 * wk;
            }
        }

        (
            h_edge * VERT_SCALE,
            burned,
            wetness,
            path,
            cover_moist,
            true,
        )
    }
}

impl Heightfield for WildfireGroundHeightfield<'_> {
    fn height_at(&self, x: f64, z: f64) -> f64 {
        self.sample_cell_weights(x, z).0
    }

    fn ground_layers_at(&self, x: f64, z: f64, spacing: f64) -> Option<GroundLayerWeights> {
        let s = spacing.max(0.05);
        let (y, burned, wetness, path, cover_moist, _inside) = self.sample_cell_weights(x, z);
        let hx = (self.height_at(x + s, z) - self.height_at(x - s, z)) / (2.0 * s);
        let hz = (self.height_at(x, z + s) - self.height_at(x, z - s)) / (2.0 * s);
        let n = Vec3::new(-hx, 1.0, -hz).normalize().unwrap_or(Vec3::Y);
        let slope = sqrt((1.0 - n.y * n.y).max(0.0)) as f32;
        Some(eval_ground_layers(&GroundFieldSample {
            elevation: (y as f32) * 24.0 + 45.0,
            slope,
            moisture: cover_moist,
            burned_fraction: burned,
            wetness,
            path,
            ..GroundFieldSample::default()
        }))
    }
}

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
        Look::realistic().apply_to_scene(&mut scene);

        // Register 4x2 terrain material atlas on texture IDs 0, 1, 2 first.
        let clip_cfg = ClipmapConfig {
            grid_size: 36,
            levels: 5,
            base_spacing: 0.48,
            min_height: -4.0,
            max_height: 24.0,
        };
        attach_layered_ground(&mut scene, clip_cfg, 280.0, 0.52, 64, 128, 702);

        let lut = BlackbodyLut::new();
        let terrain_tex = create_surface_texture(&mut scene);
        let glow_tex = create_surface_texture(&mut scene);

        let flame_mesh = scene.add_mesh(build_flame_mesh(ws));
        let conifer_mesh = scene.add_mesh(build_conifer_mesh());
        let ember_mesh = scene.add_mesh(build_ember_mesh());
        scene.dynamic_meshes.push(flame_mesh);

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

        {
            let hf = WildfireGroundHeightfield { ws };
            if let Some(t) = scene.terrain.as_mut() {
                t.clipmap.update_layered(0.0, 0.0, &hf);
            }
        }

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
                pitch: 0.36,
                distance: 20.5,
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

    /// Synchronizes textures, layered terrain splat weights, HDR flame ribbons,
    /// conifer charring, embers, dynamic firelight, and volumetric smoke.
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
        {
            let hf = WildfireGroundHeightfield { ws };
            if let Some(t) = self.scene.terrain.as_mut() {
                t.clipmap.invalidate();
                t.clipmap.update_layered(0.0, 0.0, &hf);
            }
            self.buf.terrain_sent = None;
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
