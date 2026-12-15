//! Photorealistic 3D earthquake cutaway, wavefronts, and resonating valley town
//! built on `simbiguity-render` and `simbiguity-colour`.

mod geometry;
mod sync;
mod textures;

use std::vec;
use std::vec::Vec;

use simbiguity_math::{Mat4, Vec2, Vec3};
use simbiguity_quakes::BuildingRow;
use simbiguity_render::{
    encode_frame, CommandBuffer, Daylight, FrameBuf, Heightfield, Look, Maps, Material, Mesh,
    MeshId, Motes, NodeId, OrbitCamera, Ray, Scene, SkyIbl, Texture, TextureId,
};

pub use crate::scene3d::geometry::{
    surface_ring_radius_km, valley_elevation, valley_heightfield, CRUST_BOTTOM_Y, CUT_Z,
    DOMAIN_MAX_X, DOMAIN_MIN_X, DOMAIN_MIN_Z,
};
pub use crate::scene3d::textures::quantize_stress_u16;

use crate::scene3d::geometry::{
    build_building_mesh, build_crust_block_mesh, build_fault_cutaway_quad, build_terrain_mesh,
    building_dims,
};
use crate::scene3d::textures::{
    bake_building_texture, bake_strata_texture, bake_terrain_texture, sky_radiance, FAULT_TEX_SIZE,
};

/// Default terrain mesh resolution per side (64×64 for responsive browser WebGL2).
pub const DEFAULT_TERRAIN_GRID: usize = 64;
/// High-resolution terrain grid used by the 128×128 frame-pacing benchmark.
pub const BENCH_TERRAIN_GRID: usize = 128;

/// Complete 3D earthquake scene holding the cutaway crust block, valley terrain,
/// fault plane texture, P/S wavefront shells & surface rings, 30 resonating
/// buildings, dust motes, and optional scene-specific props.
pub struct QuakesView3d {
    /// Underlying `simbiguity-render` scene graph.
    pub scene: Scene,
    /// Interactive orbit camera.
    pub camera: OrbitCamera,
    /// Terrain resolution per side (`64` default, `128` for benchmark).
    pub terrain_grid: usize,
    /// Visual exaggeration multiplier applied to terrain heave and roof sway.
    pub visual_gain: f64,
    last_aspect: f64,
    pub(crate) mesh_version: u32,
    pub(crate) texture_version: u32,
    pub(crate) fault_stress_u16: Vec<u16>,
    pub(crate) fault_grid_dims: (usize, usize),

    pub(crate) terrain_mesh: MeshId,
    pub(crate) base_terrain_y: Vec<f64>,
    pub(crate) fault_tex: TextureId,
    pub(crate) fault_node: NodeId,
    pub(crate) p_ring_mesh: MeshId,
    pub(crate) p_ring_node: NodeId,
    pub(crate) s_ring_mesh: MeshId,
    pub(crate) s_ring_node: NodeId,
    pub(crate) p_arc_mesh: MeshId,
    pub(crate) p_arc_node: NodeId,
    pub(crate) s_arc_mesh: MeshId,
    pub(crate) s_arc_node: NodeId,
    pub(crate) hypo_node: NodeId,
    pub(crate) building_meshes: Vec<(MeshId, NodeId, u32, f64, f64)>,
    pub(crate) hut_nodes: Vec<NodeId>,
    pub(crate) sp_circle_meshes: Vec<(MeshId, NodeId)>,
    pub(crate) block_nodes: Vec<NodeId>,
    pub(crate) driver_node: NodeId,

    buf: FrameBuf,
    out: CommandBuffer,
}

struct SceneTextures {
    terrain: TextureId,
    strata: TextureId,
    bldg_low: TextureId,
    bldg_mid: TextureId,
    bldg_high: TextureId,
    fault: TextureId,
}

fn setup_outdoor_lighting(scene: &mut Scene) {
    scene.clear = [0.46, 0.65, 0.87, 1.0];
    let sun_toward = Vec3::new(-0.52, 0.48, 0.71).normalize().unwrap_or(Vec3::Y);
    scene.set_daylight(&Daylight {
        sun_toward,
        sun_lux: 64_000.0,
        sun_color: [1.0, 0.95, 0.86],
        ambient_lux: 15_000.0,
    });
    scene.ev100 = 13.7;

    let mut sky_ibl = SkyIbl::from_radiance(16, |d| sky_radiance(d, sun_toward), 1);
    sky_ibl.outdoor = true;
    scene.sky_ibl = Some(sky_ibl);
}

fn add_scene_textures(scene: &mut Scene, hf: &impl Heightfield) -> SceneTextures {
    SceneTextures {
        terrain: scene.add_texture(bake_terrain_texture(hf)),
        strata: scene.add_texture(bake_strata_texture()),
        bldg_low: scene.add_texture(bake_building_texture(0)),
        bldg_mid: scene.add_texture(bake_building_texture(1)),
        bldg_high: scene.add_texture(bake_building_texture(2)),
        fault: scene.add_texture(Texture {
            width: FAULT_TEX_SIZE,
            height: FAULT_TEX_SIZE,
            pixels: vec![28u8; (FAULT_TEX_SIZE * FAULT_TEX_SIZE * 4) as usize],
            srgb: true,
        }),
    }
}

fn add_town_buildings(
    scene: &mut Scene,
    hf: &impl Heightfield,
    tex: &SceneTextures,
) -> Vec<(MeshId, NodeId, u32, f64, f64)> {
    let default_row = BuildingRow::valley_town(Vec2::new(-10.0, 0.0))
        .expect("default valley town layout is valid");
    let mut building_meshes = Vec::with_capacity(default_row.buildings().len());
    for (idx, b) in default_row.buildings().iter().enumerate() {
        let (bw, bh, bd) = building_dims(b.storeys);
        let mid = scene.add_mesh(build_building_mesh(bw, bh, bd, 0.0, 0.0));
        let (tid, rough, metal) = if b.storeys <= 3 {
            (tex.bldg_low, 0.85, 0.0)
        } else if b.storeys <= 10 {
            (tex.bldg_mid, 0.72, 0.02)
        } else {
            (tex.bldg_high, 0.28, 0.25)
        };
        let mat = Material::textured(
            Maps {
                albedo: Some(tid),
                ..Maps::NONE
            },
            rough,
            metal,
        );
        let gx = b.position_km.x;
        let gz = b.position_km.y;
        let gy = hf.height_at(gx, gz) - 0.25;
        let nid = scene.add_node(mid, Mat4::translation(Vec3::new(gx, gy, gz)), mat);
        scene.nodes[nid.0].pick = Some(100 + idx as u32);
        building_meshes.push((mid, nid, b.storeys, gx, gz));
    }
    building_meshes
}

fn add_triangulate_props(
    scene: &mut Scene,
    bldg_tex_mid: TextureId,
) -> (Vec<NodeId>, Vec<(MeshId, NodeId)>) {
    let hut_mesh = scene.add_mesh(Mesh::cuboid(Vec3::new(1.2, 1.1, 1.2)));
    let hut_colors: [[f32; 3]; 3] = [[0.22, 0.74, 0.97], [0.65, 0.55, 0.98], [0.20, 0.83, 0.60]];
    let mut hut_nodes = Vec::with_capacity(3);
    let mut sp_circle_meshes = Vec::with_capacity(3);
    for &col in &hut_colors {
        let hmat = Material::textured(
            Maps {
                albedo: Some(bldg_tex_mid),
                ..Maps::NONE
            },
            0.65,
            0.05,
        );
        let hn = scene.add_node(hut_mesh, Mat4::IDENTITY, hmat);
        scene.nodes[hn.0].visible = false;
        hut_nodes.push(hn);

        let cm = scene.add_mesh(Mesh::default());
        let cmat = Material::pbr(col, 0.4, 0.0)
            .with_alpha(0.65)
            .with_emissive(1.8);
        let cn = scene.add_node(cm, Mat4::IDENTITY, cmat);
        scene.nodes[cn.0].visible = false;
        sp_circle_meshes.push((cm, cn));
    }
    (hut_nodes, sp_circle_meshes)
}

fn add_block_props(
    scene: &mut Scene,
    strata_tex: TextureId,
    bldg_tex_high: TextureId,
) -> (Vec<NodeId>, NodeId) {
    let block_mesh = scene.add_mesh(Mesh::cuboid(Vec3::new(2.2, 1.4, 2.2)));
    let mut block_nodes = Vec::with_capacity(12);
    for _ in 0..12 {
        let bmat = Material::textured(
            Maps {
                albedo: Some(strata_tex),
                ..Maps::NONE
            },
            0.82,
            0.05,
        );
        let bn = scene.add_node(block_mesh, Mat4::IDENTITY, bmat);
        scene.nodes[bn.0].visible = false;
        block_nodes.push(bn);
    }
    let driver_mesh = scene.add_mesh(Mesh::cuboid(Vec3::new(24.0, 0.55, 0.7)));
    let driver_mat = Material::textured(
        Maps {
            albedo: Some(bldg_tex_high),
            ..Maps::NONE
        },
        0.38,
        0.72,
    );
    let driver_node = scene.add_node(driver_mesh, Mat4::IDENTITY, driver_mat);
    scene.nodes[driver_node.0].visible = false;
    (block_nodes, driver_node)
}

impl QuakesView3d {
    /// Constructs a new photorealistic 3D valley + cutaway crust scene at the
    /// default terrain resolution (`64 × 64`).
    pub fn new() -> Self {
        Self::with_grid(DEFAULT_TERRAIN_GRID)
    }

    /// Constructs the 3D scene with an explicit terrain resolution per side
    /// (e.g., `128` for the `128 × 128` terrain-heave benchmark).
    pub fn with_grid(grid: usize) -> Self {
        let terrain_grid = grid.max(8);
        let hf = valley_heightfield();
        let mut scene = Scene::new();
        setup_outdoor_lighting(&mut scene);
        let tex = add_scene_textures(&mut scene, &hf);

        let terrain_m = build_terrain_mesh(&hf, terrain_grid);
        let base_terrain_y: Vec<f64> = terrain_m
            .vertices
            .chunks_exact(6)
            .map(|v| f64::from(v[1]))
            .collect();
        let terrain_mesh = scene.add_mesh(terrain_m);
        let terrain_mat = Material::textured(
            Maps {
                albedo: Some(tex.terrain),
                ..Maps::NONE
            },
            0.90,
            0.0,
        );
        let terrain_node = scene.add_node(terrain_mesh, Mat4::IDENTITY, terrain_mat);
        scene.nodes[terrain_node.0].pick = Some(1);

        let crust_mesh = scene.add_mesh(build_crust_block_mesh(&hf, 32));
        let crust_mat = Material::textured(
            Maps {
                albedo: Some(tex.strata),
                ..Maps::NONE
            },
            0.92,
            0.0,
        );
        scene.add_node(crust_mesh, Mat4::IDENTITY, crust_mat);

        let fault_mesh = scene.add_mesh(build_fault_cutaway_quad(
            -18.0,
            18.0,
            CRUST_BOTTOM_Y + 0.5,
            -0.3,
            CUT_Z + 0.04,
        ));
        let fault_mat = Material::textured(
            Maps {
                albedo: Some(tex.fault),
                ..Maps::NONE
            },
            0.75,
            0.0,
        )
        .with_emissive(1.25);
        let fault_node = scene.add_node(fault_mesh, Mat4::IDENTITY, fault_mat);
        scene.nodes[fault_node.0].visible = false;

        let building_meshes = add_town_buildings(&mut scene, &hf, &tex);

        let p_mat = Material::pbr([0.20, 0.82, 1.0], 0.30, 0.0)
            .with_alpha(0.84)
            .with_emissive(3.4);
        let s_mat = Material::pbr([1.0, 0.48, 0.12], 0.30, 0.0)
            .with_alpha(0.90)
            .with_emissive(4.0);
        let p_ring_mesh = scene.add_mesh(Mesh::default());
        let p_ring_node = scene.add_node(p_ring_mesh, Mat4::IDENTITY, p_mat);
        scene.nodes[p_ring_node.0].visible = false;
        let s_ring_mesh = scene.add_mesh(Mesh::default());
        let s_ring_node = scene.add_node(s_ring_mesh, Mat4::IDENTITY, s_mat);
        scene.nodes[s_ring_node.0].visible = false;
        let p_arc_mesh = scene.add_mesh(Mesh::default());
        let p_arc_node = scene.add_node(p_arc_mesh, Mat4::IDENTITY, p_mat);
        scene.nodes[p_arc_node.0].visible = false;
        let s_arc_mesh = scene.add_mesh(Mesh::default());
        let s_arc_node = scene.add_node(s_arc_mesh, Mat4::IDENTITY, s_mat);
        scene.nodes[s_arc_node.0].visible = false;

        let hypo_mesh = scene.add_mesh(Mesh::sphere(0.65, 16, 12));
        let hypo_mat = Material::pbr([1.0, 0.35, 0.10], 0.3, 0.0).with_emissive(4.5);
        let hypo_node = scene.add_node(
            hypo_mesh,
            Mat4::translation(Vec3::new(-10.0, -8.5, CUT_Z + 0.15)),
            hypo_mat,
        );
        scene.nodes[hypo_node.0].visible = false;

        let (hut_nodes, sp_circle_meshes) = add_triangulate_props(&mut scene, tex.bldg_mid);
        let (block_nodes, driver_node) = add_block_props(&mut scene, tex.strata, tex.bldg_high);

        let mote_mesh = scene.add_mesh(Mesh::sphere(0.08, 6, 4));
        scene.motes = Some(Motes::new(
            mote_mesh,
            120,
            Vec3::new(-4.0, 0.4, -8.5),
            Vec3::new(17.5, 4.8, 8.5),
            0.09,
            42,
        ));
        Look::realistic().apply_to_scene(&mut scene);

        Self {
            scene,
            camera: Self::default_town_camera(),
            terrain_grid,
            visual_gain: 12.0,
            last_aspect: 1.5,
            mesh_version: 1,
            texture_version: 1,
            fault_stress_u16: Vec::new(),
            fault_grid_dims: (0, 0),
            terrain_mesh,
            base_terrain_y,
            fault_tex: tex.fault,
            fault_node,
            p_ring_mesh,
            p_ring_node,
            s_ring_mesh,
            s_ring_node,
            p_arc_mesh,
            p_arc_node,
            s_arc_mesh,
            s_arc_node,
            hypo_node,
            building_meshes,
            hut_nodes,
            sp_circle_meshes,
            block_nodes,
            driver_node,
            buf: FrameBuf::new(),
            out: CommandBuffer::new(),
        }
    }

    /// Default sunlit camera framing both the cutaway strata face and the
    /// valley town rows.
    pub fn default_town_camera() -> OrbitCamera {
        OrbitCamera {
            target: Vec3::new(3.0, -0.5, 0.0),
            yaw: 0.42,
            pitch: 0.40,
            distance: 42.0,
            fov_y: 42f64.to_radians(),
            near: 0.2,
            far: 240.0,
            min_pitch: 0.08,
            max_pitch: 1.42,
            min_distance: 10.0,
            max_distance: 110.0,
        }
    }

    /// Sets which preset's props are visible (`0=block, 1=ofc, 2=triangulate, 3=waves, 4=town`).
    pub fn configure_for_scene(&mut self, scene_code: u32) {
        let show_buildings = scene_code == 3 || scene_code == 4;
        for &(_, nid, _, _, _) in &self.building_meshes {
            self.scene.nodes[nid.0].visible = show_buildings;
        }
        self.scene.nodes[self.fault_node.0].visible = scene_code == 1;
        for &hn in &self.hut_nodes {
            self.scene.nodes[hn.0].visible = scene_code == 2;
        }
        for &(_, cn) in &self.sp_circle_meshes {
            self.scene.nodes[cn.0].visible = scene_code == 2;
        }
        for &bn in &self.block_nodes {
            self.scene.nodes[bn.0].visible = false;
        }
        self.scene.nodes[self.driver_node.0].visible = scene_code == 0;

        self.camera = match scene_code {
            0 => OrbitCamera {
                target: Vec3::new(0.0, 1.0, 0.0),
                yaw: 0.32,
                pitch: 0.48,
                distance: 32.0,
                ..Self::default_town_camera()
            },
            1 => OrbitCamera {
                target: Vec3::new(0.0, -5.0, CUT_Z),
                yaw: 0.16,
                pitch: 0.22,
                distance: 38.0,
                ..Self::default_town_camera()
            },
            2 => OrbitCamera {
                target: Vec3::new(0.0, 0.5, -2.0),
                yaw: 0.22,
                pitch: 0.72,
                distance: 46.0,
                ..Self::default_town_camera()
            },
            _ => Self::default_town_camera(),
        };
    }

    /// Casts a camera ray through normalised device coordinates `(ndc_x, ndc_y)`
    /// (`[-1, 1]²`, `+Y` up) and intersects the valley terrain surface, returning
    /// `(x_km, y_km)` on hit.
    pub fn pick_surface_km(&self, ndc_x: f64, ndc_y: f64) -> Option<(f64, f64)> {
        if !ndc_x.is_finite() || !ndc_y.is_finite() {
            return None;
        }
        let w = 1000.0 * self.last_aspect.max(0.25);
        let h = 1000.0;
        let px = (ndc_x + 1.0) * 0.5 * w;
        let py = (1.0 - ndc_y) * 0.5 * h;
        let ray: Ray = self.camera.ray(px, py, w, h);

        if ray.dir.y.abs() < 1e-6 {
            return None;
        }
        let mut t = (0.25 - ray.origin.y) / ray.dir.y;
        if t <= 0.0 {
            return None;
        }
        for _ in 0..4 {
            let p = ray.at(t);
            let h_surf = valley_elevation(
                p.x.clamp(DOMAIN_MIN_X, DOMAIN_MAX_X),
                p.z.clamp(DOMAIN_MIN_Z, CUT_Z),
            );
            t += (h_surf - p.y) / ray.dir.y;
        }
        let hit = ray.at(t);
        if hit.x < DOMAIN_MIN_X - 2.0
            || hit.x > DOMAIN_MAX_X + 2.0
            || hit.z < DOMAIN_MIN_Z - 2.0
            || hit.z > CUT_Z + 2.0
        {
            return None;
        }
        Some((
            hit.x.clamp(DOMAIN_MIN_X, DOMAIN_MAX_X),
            hit.z.clamp(DOMAIN_MIN_Z, CUT_Z),
        ))
    }

    /// Encodes a 3D frame into the command buffer and returns its word count.
    pub fn encode(&mut self, width: u32, height: u32) -> usize {
        let w = width.max(1);
        let h = height.max(1);
        self.last_aspect = f64::from(w) / f64::from(h);
        encode_frame(
            &self.scene,
            &self.camera,
            w,
            h,
            &mut self.buf,
            &mut self.out,
        );
        self.out.words().len()
    }

    /// Pointer to the encoded `u32` draw-command words.
    pub fn commands_ptr(&self) -> *const u32 {
        self.out.words().as_ptr()
    }

    /// Length in `u32` words of the last encoded command buffer.
    pub fn commands_len(&self) -> usize {
        self.out.words().len()
    }

    /// Current dynamic mesh version counter.
    pub const fn mesh_version(&self) -> u32 {
        self.mesh_version
    }

    /// Current dynamic texture version counter.
    pub const fn texture_version(&self) -> u32 {
        self.texture_version
    }

    /// Underlying OFC fault grid dimensions `(width, height)` last synced.
    pub const fn fault_grid_dims(&self) -> (usize, usize) {
        self.fault_grid_dims
    }
}

impl Default for QuakesView3d {
    fn default() -> Self {
        Self::new()
    }
}
