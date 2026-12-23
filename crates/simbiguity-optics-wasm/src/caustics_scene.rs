//! 3D sunlit swimming pool and pebble creek scene orchestration for
//! `simbiguity-optics-wasm`.
//!
//! Coordinates procedural textures ([`crate::caustics_textures`]), 3D basin and
//! animated water meshes ([`crate::caustics_geometry`]), and live dispersive RGB
//! caustic lightmap + outdoor `SkyIbl` updates ([`crate::caustics_lighting`]).

use alloc::vec;
use alloc::vec::Vec;
use simbiguity_math::{float, Mat4, Quat, Vec3};
use simbiguity_optics::SpectralCausticMap;
use simbiguity_render::{
    encode_frame, CommandBuffer, FrameBuf, Look, LookFlags, Maps, Material, Mesh, MeshId, NodeId,
    OrbitCamera, Scene, Texture, TextureId,
};

use crate::caustics_lens::CausticsLens;

use crate::caustics_geometry::{
    build_creek_environment, build_pool_architecture, build_water_volume_mesh, build_xy_quad,
    build_xz_quad, update_water_volume_mesh, CreekStoneRecord, COPING_HEIGHT, WATER_RES,
};
use crate::caustics_lighting::{
    apply_sunlit_lighting, bake_floor_caustics_texture, bake_wall_caustics_texture,
    beer_lambert_rgb, update_creek_cobble_caustics,
};
use crate::caustics_textures::{
    build_creek_floor_albedo, build_pebble_normal_texture, build_pool_floor_albedo,
    build_riverbank_texture, build_tile_normal_texture, build_travertine_texture,
    sun_rgb_for_altitude,
};

/// Basin environment preset.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BasinKind {
    /// Sunlit ceramic-tiled swimming pool with travertine coping and ladder.
    Pool,
    /// Natural sunlit pebble creek bed with 3D river cobbles and mossy banks.
    Creek,
}

impl BasinKind {
    /// Decodes a numeric preset tag (`0 = Pool`, `1 = Creek`).
    pub fn from_u32(v: u32) -> Option<Self> {
        match v {
            0 => Some(Self::Pool),
            1 => Some(Self::Creek),
            _ => None,
        }
    }
}

/// Complete 3D caustic pool / creek scene state owned by a pool handle.
pub struct CausticsScene {
    span: f64,
    depth: f64,
    sun_alt_deg: f64,
    sun_az_deg: f64,
    dispersion_scale: f64,
    basin: BasinKind,
    sky_version: u64,
    camera: OrbitCamera,
    lens: CausticsLens,
    scene: Scene,
    buf: FrameBuf,
    cmds: CommandBuffer,
    floor_tex_id: TextureId,
    wall_tex_id: TextureId,
    water_mesh_id: MeshId,
    water_node: NodeId,
    floor_node: NodeId,
    pool_wall_nodes: [NodeId; 4],
    pool_coping_nodes: Vec<NodeId>,
    pool_ladder_nodes: Vec<NodeId>,
    creek_stone_nodes: Vec<CreekStoneRecord>,
    creek_bank_nodes: Vec<NodeId>,
    pool_floor_base: Vec<[f64; 3]>,
    creek_floor_base: Vec<[f64; 3]>,
    tex_w: usize,
    tex_h: usize,
}

impl CausticsScene {
    /// Constructs a new 3D sunlit pool & creek scene matching a `nx × ny` pool
    /// of physical width `span` metres.
    pub fn new(nx: usize, ny: usize, span: f64) -> Self {
        let mut scene = Scene::new();
        let depth = 1.0;
        let sun_alt_deg = 75.0;
        let sun_az_deg = 28.0;

        let floor_tex_id = scene.add_texture(Texture {
            width: nx as u32,
            height: ny as u32,
            pixels: vec![128; nx * ny * 4],
            srgb: true,
        });
        let wall_tex_id = scene.add_texture(Texture {
            width: nx as u32,
            height: 64,
            pixels: vec![128; nx * 64 * 4],
            srgb: true,
        });
        let coping_tex_id = scene.add_texture(build_travertine_texture(128));
        let bank_tex_id = scene.add_texture(build_riverbank_texture(128));
        let tile_normal_id = scene.add_texture(build_tile_normal_texture(128));
        let pebble_normal_id = scene.add_texture(build_pebble_normal_texture(128));

        let pool_floor_base = build_pool_floor_albedo(nx, ny);
        let creek_floor_base = build_creek_floor_albedo(nx, ny);

        let floor_mesh = scene.add_mesh(build_xz_quad(span, span));
        let floor_mat = Material::textured(
            Maps {
                albedo: Some(floor_tex_id),
                normal: Some(tile_normal_id),
                normal_strength: 0.45,
                ..Maps::NONE
            },
            0.24,
            0.0,
        )
        .with_emissive(0.72);
        let floor_node = scene.add_node(
            floor_mesh,
            Mat4::translation(Vec3::new(0.0, -depth, 0.0)),
            floor_mat,
        );

        let wall_mesh = scene.add_mesh(build_xy_quad(1.0, 1.0));
        let wall_mat = Material::textured(
            Maps {
                albedo: Some(wall_tex_id),
                normal: Some(tile_normal_id),
                normal_strength: 0.35,
                ..Maps::NONE
            },
            0.26,
            0.0,
        )
        .with_emissive(0.42);
        let pool_wall_nodes = [
            scene.add_node(wall_mesh, Mat4::IDENTITY, wall_mat),
            scene.add_node(wall_mesh, Mat4::IDENTITY, wall_mat),
            scene.add_node(wall_mesh, Mat4::IDENTITY, wall_mat),
            scene.add_node(wall_mesh, Mat4::IDENTITY, wall_mat),
        ];

        let (pool_coping_nodes, pool_ladder_nodes, apron_long, apron_side) =
            build_pool_architecture(&mut scene, span, coping_tex_id);
        let (creek_stone_nodes, creek_bank_nodes) = build_creek_environment(
            &mut scene,
            span,
            coping_tex_id,
            bank_tex_id,
            pebble_normal_id,
            apron_long,
            apron_side,
        );

        let water_mesh_id = scene.add_mesh(build_water_volume_mesh(WATER_RES, span));
        scene.dynamic_meshes.push(water_mesh_id);
        let water_mat = Material::textured(Maps::NONE, 0.028, 0.0)
            .with_tint([0.97, 0.995, 1.0])
            .with_transmission(0.96)
            .with_ior(1.333)
            .with_attenuation([0.86, 0.97, 0.99], 1.6)
            .with_dispersion(0.0031);
        let water_node = scene.add_node(water_mesh_id, Mat4::IDENTITY, water_mat);

        let camera = OrbitCamera {
            target: Vec3::new(0.0, -0.26, 0.0),
            yaw: 0.58,
            pitch: 0.72,
            distance: 2.68,
            fov_y: 44f64.to_radians(),
            near: 0.08,
            far: 60.0,
            min_pitch: 0.14,
            max_pitch: 1.48,
            min_distance: 1.35,
            max_distance: 7.5,
        };

        let mut this = CausticsScene {
            span,
            depth,
            sun_alt_deg,
            sun_az_deg,
            dispersion_scale: 1.0,
            basin: BasinKind::Pool,
            sky_version: 0,
            camera,
            lens: CausticsLens::default(),
            scene,
            buf: FrameBuf::new(),
            cmds: CommandBuffer::new(),
            floor_tex_id,
            wall_tex_id,
            water_mesh_id,
            water_node,
            floor_node,
            pool_wall_nodes,
            pool_coping_nodes,
            pool_ladder_nodes,
            creek_stone_nodes,
            creek_bank_nodes,
            pool_floor_base,
            creek_floor_base,
            tex_w: nx,
            tex_h: ny,
        };
        this.sync_basin_geometry(depth);
        this.update_lighting(sun_alt_deg, sun_az_deg);
        let mut look = Look::teaching(
            LookFlags::ALL
                .without_taa()
                .without_auto_exposure()
                .without_dynamic_resolution()
                .without_probes(),
        );
        look.post.bloom = 0.14;
        look.post.glow = 1.0;
        look.apply_to_scene(&mut this.scene);
        this
    }

    /// Switches between the tiled ceramic swimming pool and pebble creek bed.
    pub fn set_basin(&mut self, basin: BasinKind) {
        if self.basin == basin {
            return;
        }
        self.basin = basin;
        let is_pool = basin == BasinKind::Pool;
        for &n in &self.pool_coping_nodes {
            self.scene.nodes[n.0].visible = is_pool;
        }
        for &n in &self.pool_ladder_nodes {
            self.scene.nodes[n.0].visible = is_pool;
        }
        for &(n, ..) in &self.creek_stone_nodes {
            self.scene.nodes[n.0].visible = !is_pool;
        }
        for &n in &self.creek_bank_nodes {
            self.scene.nodes[n.0].visible = !is_pool;
        }
        let floor_mat = &mut self.scene.nodes[self.floor_node.0].material;
        floor_mat.maps.normal = Some(TextureId(if is_pool { 4 } else { 5 }));
        floor_mat.roughness = if is_pool { 0.24 } else { 0.62 };
        self.sync_basin_geometry(self.depth);
    }

    /// Sets the chromatic dispersion exaggeration factor (`0.0..=3.0`).
    pub fn set_dispersion(&mut self, scale: f64) {
        self.dispersion_scale = float::clamp_f64(scale, 0.0, 3.0);
        let cauchy_b = (0.0031 * self.dispersion_scale) as f32;
        self.scene.nodes[self.water_node.0].material.dispersion = cauchy_b;
    }

    /// Sets orbit camera spherical coordinates (radians, metres).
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

    /// Orbits the camera by `(d_yaw_deg, d_pitch_deg)` degrees.
    pub fn orbit_deg(&mut self, d_yaw_deg: f64, d_pitch_deg: f64) {
        self.camera
            .orbit(d_yaw_deg.to_radians(), d_pitch_deg.to_radians());
    }

    /// Multiplies the orbit camera distance by `factor`.
    pub fn zoom(&mut self, factor: f64) {
        self.camera.zoom(factor);
    }

    /// Casts a camera ray through pixel `(px, py)` on a `width × height`
    /// viewport onto the water surface (`y = 0`) and returns `(x, z)` in pool
    /// metres (`[0, span]²`) if the ray hits inside the water basin.
    pub fn pick_water_surface(
        &self,
        px: f64,
        py: f64,
        width: f64,
        height: f64,
    ) -> Option<(f64, f64)> {
        if width <= 0.0 || height <= 0.0 || !px.is_finite() || !py.is_finite() {
            return None;
        }
        let ray = self.camera.ray(px, py, width, height);
        if float::abs(ray.dir.y) < 1e-6 {
            return None;
        }
        let t = -ray.origin.y / ray.dir.y;
        if t <= 0.0 || !t.is_finite() {
            return None;
        }
        let hit = ray.at(t);
        let half = self.span * 0.5;
        let margin = self.span * 0.04;
        if hit.x < -half || hit.x > half || hit.z < -half || hit.z > half {
            return None;
        }
        let u = float::clamp_f64(hit.x + half, margin, self.span - margin);
        let v = float::clamp_f64(hit.z + half, margin, self.span - margin);
        Some((u, v))
    }

    /// Updates floor/wall caustic textures, animated 3D water mesh, basin
    /// depth, and sunlit `SkyIbl` lighting from the latest [`SpectralCausticMap`].
    #[allow(clippy::too_many_arguments)]
    pub fn update_from_caustics(
        &mut self,
        heights: &[f64],
        nx: usize,
        ny: usize,
        cell_size: f64,
        spectral: &SpectralCausticMap,
        sun_alt_deg: f64,
        sun_az_deg: f64,
        depth: f64,
        dispersion_scale: f64,
    ) {
        if float::abs(depth - self.depth) > 1e-4 {
            self.depth = depth;
            self.sync_basin_geometry(depth);
        }
        if float::abs(dispersion_scale - self.dispersion_scale) > 1e-4 {
            self.set_dispersion(dispersion_scale);
        }
        if float::abs(sun_alt_deg - self.sun_alt_deg) > 0.1
            || float::abs(sun_az_deg - self.sun_az_deg) > 0.1
        {
            self.update_lighting(sun_alt_deg, sun_az_deg);
        }

        if let Some(mesh) = self.scene.meshes.get_mut(self.water_mesh_id.0 as usize) {
            update_water_volume_mesh(mesh, WATER_RES, heights, nx, ny, cell_size);
        }

        let sun_alt_rad = float::clamp_f64(sun_alt_deg, 5.0, 90.0).to_radians();
        let sun_sin = float::sin(sun_alt_rad);
        let sun_tint = sun_rgb_for_altitude(sun_alt_deg);
        let is_pool = self.basin == BasinKind::Pool;

        let floor_emissive = (0.64 + 0.56 * sun_sin) as f32;
        self.scene.nodes[self.floor_node.0].material.emissive = floor_emissive;
        for &wn in &self.pool_wall_nodes {
            self.scene.nodes[wn.0].material.emissive = floor_emissive * 0.82;
        }

        let beer_floor = beer_lambert_rgb(depth, 1.25);
        let base_albedo = if is_pool {
            &self.pool_floor_base
        } else {
            &self.creek_floor_base
        };
        if let Some(tex) = self.scene.textures.get_mut(self.floor_tex_id.0 as usize) {
            bake_floor_caustics_texture(
                tex,
                base_albedo,
                spectral,
                beer_floor,
                sun_tint,
                self.tex_w,
                self.tex_h,
            );
        }

        if !is_pool {
            update_creek_cobble_caustics(
                &mut self.scene,
                &self.creek_stone_nodes,
                self.span,
                nx,
                ny,
                spectral,
                beer_floor,
                sun_tint,
            );
        }

        if let Some(wtex) = self.scene.textures.get_mut(self.wall_tex_id.0 as usize) {
            bake_wall_caustics_texture(wtex, is_pool, nx, ny, depth, spectral, sun_tint);
        }
    }

    /// Updates floor, wall, and creek-cobble node transforms for the current depth.
    fn sync_basin_geometry(&mut self, depth: f64) {
        let half = self.span * 0.5;
        let wall_h = depth + COPING_HEIGHT;
        let wall_cy = COPING_HEIGHT - wall_h * 0.5;

        self.scene.nodes[self.floor_node.0].transform =
            Mat4::translation(Vec3::new(0.0, -depth, 0.0));
        self.scene.nodes[self.pool_wall_nodes[0].0].transform =
            Mat4::translation(Vec3::new(0.0, wall_cy, -half))
                * Mat4::scale(Vec3::new(self.span, wall_h, 1.0));
        self.scene.nodes[self.pool_wall_nodes[1].0].transform =
            Mat4::translation(Vec3::new(0.0, wall_cy, half))
                * Mat4::rotation(Quat::from_axis_angle(Vec3::Y, core::f64::consts::PI))
                * Mat4::scale(Vec3::new(self.span, wall_h, 1.0));
        self.scene.nodes[self.pool_wall_nodes[2].0].transform =
            Mat4::translation(Vec3::new(-half, wall_cy, 0.0))
                * Mat4::rotation(Quat::from_axis_angle(Vec3::Y, core::f64::consts::FRAC_PI_2))
                * Mat4::scale(Vec3::new(self.span, wall_h, 1.0));
        self.scene.nodes[self.pool_wall_nodes[3].0].transform =
            Mat4::translation(Vec3::new(half, wall_cy, 0.0))
                * Mat4::rotation(Quat::from_axis_angle(
                    Vec3::Y,
                    -core::f64::consts::FRAC_PI_2,
                ))
                * Mat4::scale(Vec3::new(self.span, wall_h, 1.0));

        for &(node, rx, rz, sx, sy, sz, yaw, _) in &self.creek_stone_nodes {
            self.scene.nodes[node.0].transform =
                Mat4::translation(Vec3::new(rx, -depth + sy * 0.42, rz))
                    * Mat4::rotation(Quat::from_axis_angle(Vec3::Y, yaw))
                    * Mat4::scale(Vec3::new(sx, sy, sz));
        }
        self.camera.target = Vec3::new(0.0, -(depth * 0.28).min(0.42), 0.0);
    }

    /// Rebuilds sunlit outdoor daylight, `SkyIbl`, clear sky, and exposure.
    fn update_lighting(&mut self, sun_alt_deg: f64, sun_az_deg: f64) {
        self.sun_alt_deg = sun_alt_deg;
        self.sun_az_deg = sun_az_deg;
        apply_sunlit_lighting(
            &mut self.scene,
            &mut self.sky_version,
            sun_alt_deg,
            sun_az_deg,
        );
        self.lens.apply_exposure(&mut self.scene);
    }

    /// Sets the physical 35 mm-equivalent focal length and fixed `EV₁₀₀`,
    /// switching auto-exposure to manual.
    pub fn set_lens(&mut self, focal_35mm: f64, ev100: f64) {
        self.lens
            .set(focal_35mm, ev100, &mut self.camera, &mut self.scene);
    }

    /// Encodes one 3D frame into the draw-command buffer; returns word count.
    pub fn encode(&mut self, width: u32, height: u32) -> usize {
        let camera = self.lens.effective_camera(self.camera, width, height);
        encode_frame(
            &self.scene,
            &camera,
            width,
            height,
            &mut self.buf,
            &mut self.cmds,
        );
        self.cmds.words().len()
    }

    /// Encoded draw-command words from the latest [`Self::encode`] call.
    pub fn cmd_words(&self) -> &[u32] {
        self.cmds.words()
    }

    /// Number of meshes registered in the 3D scene.
    pub fn mesh_count(&self) -> usize {
        self.scene.meshes.len()
    }

    /// Mesh by index.
    pub fn mesh(&self, idx: usize) -> Option<&Mesh> {
        self.scene.meshes.get(idx)
    }

    /// Number of textures registered in the 3D scene.
    pub fn texture_count(&self) -> usize {
        self.scene.textures.len()
    }

    /// Texture by index.
    pub fn texture(&self, idx: usize) -> Option<&Texture> {
        self.scene.textures.get(idx)
    }

    /// Read-only access to the 3D pool/creek [`Scene`] (for realism scoring).
    pub fn scene(&self) -> &Scene {
        &self.scene
    }

    /// Current orbit camera overlooking the sunlit pool or creek bed.
    pub fn camera(&self) -> OrbitCamera {
        self.camera
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use simbiguity_optics::{caustic_irradiance_rgb, WATER_DISPERSION_RGB};

    /// CausticsScene constructs both basins, picks center water rays, and encodes 3D frames.
    #[test]
    fn caustics_scene_toggles_basins_picks_water_and_encodes() {
        let mut scene = CausticsScene::new(16, 16, 1.9);
        assert!(scene.mesh_count() >= 6);
        assert!(scene.texture_count() >= 6);
        assert_eq!(BasinKind::from_u32(0), Some(BasinKind::Pool));
        assert_eq!(BasinKind::from_u32(1), Some(BasinKind::Creek));
        assert_eq!(BasinKind::from_u32(2), None);

        let hit = scene.pick_water_surface(320.0, 200.0, 640.0, 400.0);
        assert!(
            hit.is_some(),
            "center pixel must intersect the water surface"
        );
        assert!(scene.pick_water_surface(0.0, 0.0, 0.0, 400.0).is_none());

        let heights = vec![0.0_f64; 16 * 16];
        let spec = caustic_irradiance_rgb(&heights, 0.12, Vec3::Y, 1.0, WATER_DISPERSION_RGB)
            .unwrap_or_else(|e| panic!("{e}"));
        scene.set_basin(BasinKind::Creek);
        scene.set_dispersion(2.0);
        scene.set_camera(0.58, 0.72, 2.68);
        scene.orbit_deg(5.0, -3.0);
        scene.zoom(1.05);
        scene.update_from_caustics(&heights, 16, 16, 0.12, &spec, 28.0, 40.0, 0.75, 2.0);
        let words = scene.encode(320, 200);
        assert!(words > 0);
        assert_eq!(scene.cmd_words().len(), words);
        assert!(!scene.scene().nodes.is_empty());
        assert!(scene.camera().distance > 0.0);
    }
}
