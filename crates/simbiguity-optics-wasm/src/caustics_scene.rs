//! 3D sunlit swimming pool and pebble creek scene orchestration for
//! `simbiguity-optics-wasm`.
//!
//! Coordinates procedural textures ([`crate::caustics_textures`]), 3D basin and
//! animated water meshes ([`crate::caustics_geometry`]), and live dispersive RGB
//! caustic lightmap + outdoor `SkyIbl` updates ([`crate::caustics_lighting`]).

use alloc::vec::Vec;
use simbiguity_math::float;
use simbiguity_optics::SpectralCausticMap;
use simbiguity_render::{
    encode_frame, CommandBuffer, FrameBuf, Mesh, MeshId, NodeId, OrbitCamera, Scene, Texture,
    TextureId,
};

use crate::caustics_geometry::{update_water_volume_mesh, CreekStoneRecord, WATER_RES};
use crate::caustics_lens::CausticsLens;
use crate::caustics_lighting::{
    apply_sunlit_lighting, bake_floor_caustics_texture, bake_wall_caustics_texture,
    beer_lambert_rgb, update_creek_cobble_caustics,
};
use crate::caustics_textures::{sun_rgb_for_altitude, SrgbLut};

#[path = "caustics_scene_setup.rs"]
mod setup;
use setup::set_nodes_visible;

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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct BakeCacheKey {
    surface_generation: u64,
    basin: BasinKind,
    sun_alt_bits: u64,
    sun_az_bits: u64,
    depth_bits: u64,
    dispersion_bits: u64,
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
    srgb_lut: alloc::boxed::Box<SrgbLut>,
    last_baked_key: Option<BakeCacheKey>,
    texture_bake_count: u64,
}

impl CausticsScene {
    /// Switches between the tiled ceramic swimming pool and pebble creek bed.
    pub fn set_basin(&mut self, basin: BasinKind) {
        if self.basin == basin {
            return;
        }
        self.basin = basin;
        let is_pool = basin == BasinKind::Pool;
        set_nodes_visible(&mut self.scene, &self.pool_coping_nodes, is_pool);
        set_nodes_visible(&mut self.scene, &self.pool_ladder_nodes, is_pool);
        for &(n, ..) in &self.creek_stone_nodes {
            self.scene.nodes[n.0].visible = !is_pool;
        }
        set_nodes_visible(&mut self.scene, &self.creek_bank_nodes, !is_pool);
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
        self.update_from_caustics_inner(
            heights,
            nx,
            ny,
            cell_size,
            spectral,
            sun_alt_deg,
            sun_az_deg,
            depth,
            dispersion_scale,
            None,
        );
    }

    /// Updates the scene like [`Self::update_from_caustics`], but skips the
    /// water-mesh rebuild and floor/wall caustic texture bakes when
    /// `surface_generation`, basin, sun angles, depth, and dispersion all match
    /// the last baked state. Returns `true` if textures were re-baked.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn update_from_caustics_cached(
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
        surface_generation: u64,
    ) -> bool {
        self.update_from_caustics_inner(
            heights,
            nx,
            ny,
            cell_size,
            spectral,
            sun_alt_deg,
            sun_az_deg,
            depth,
            dispersion_scale,
            Some(surface_generation),
        )
    }

    #[inline(never)]
    #[allow(clippy::too_many_arguments)]
    fn update_from_caustics_inner(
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
        surface_generation: Option<u64>,
    ) -> bool {
        if let Some(gen) = surface_generation {
            let key = BakeCacheKey {
                surface_generation: gen,
                basin: self.basin,
                sun_alt_bits: sun_alt_deg.to_bits(),
                sun_az_bits: sun_az_deg.to_bits(),
                depth_bits: depth.to_bits(),
                dispersion_bits: dispersion_scale.to_bits(),
            };
            if self.last_baked_key == Some(key) {
                return false;
            }
            self.last_baked_key = Some(key);
        } else {
            self.last_baked_key = None;
        }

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

        self.update_water_mesh_stage(heights, nx, ny, cell_size);
        self.bake_caustics_textures_stage(nx, ny, spectral, sun_alt_deg, depth);
        true
    }

    /// Rebuilds the 3D water surface mesh vertices and normals from `heights`.
    #[cfg_attr(target_arch = "wasm32", inline(always))]
    pub fn update_water_mesh_stage(
        &mut self,
        heights: &[f64],
        nx: usize,
        ny: usize,
        cell_size: f64,
    ) {
        if let Some(mesh) = self.scene.meshes.get_mut(self.water_mesh_id.0 as usize) {
            update_water_volume_mesh(mesh, WATER_RES, heights, nx, ny, cell_size);
        }
    }

    /// Bakes floor and wall caustic textures (plus creek cobbles when active)
    /// from `spectral` and increments the texture-bake counter.
    #[cfg_attr(target_arch = "wasm32", inline(always))]
    #[allow(clippy::too_many_arguments)]
    pub fn bake_caustics_textures_stage(
        &mut self,
        nx: usize,
        ny: usize,
        spectral: &SpectralCausticMap,
        sun_alt_deg: f64,
        depth: f64,
    ) {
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
                &self.srgb_lut,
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
            bake_wall_caustics_texture(
                wtex,
                is_pool,
                nx,
                ny,
                depth,
                spectral,
                sun_tint,
                &self.srgb_lut,
            );
        }
        self.texture_bake_count = self.texture_bake_count.wrapping_add(1);
    }

    /// Number of floor/wall caustic texture bakes performed so far.
    pub fn texture_bake_count(&self) -> u64 {
        self.texture_bake_count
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
    use alloc::vec;
    use simbiguity_math::Vec3;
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
        assert_eq!(scene.texture_bake_count(), 0);
        scene.update_from_caustics(&heights, 16, 16, 0.12, &spec, 28.0, 40.0, 0.75, 2.0);
        assert_eq!(scene.texture_bake_count(), 1);
        assert!(scene
            .update_from_caustics_cached(&heights, 16, 16, 0.12, &spec, 28.0, 40.0, 0.75, 2.0, 1));
        assert_eq!(scene.texture_bake_count(), 2);
        assert!(!scene
            .update_from_caustics_cached(&heights, 16, 16, 0.12, &spec, 28.0, 40.0, 0.75, 2.0, 1));
        assert_eq!(scene.texture_bake_count(), 2);
        let words = scene.encode(320, 200);
        assert!(words > 0);
        assert_eq!(scene.cmd_words().len(), words);
        assert!(!scene.scene().nodes.is_empty());
        assert!(scene.camera().distance > 0.0);
    }
}
