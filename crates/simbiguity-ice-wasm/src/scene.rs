//! Stateful 3D frozen lake & polar sea showcase (`IceView`) connecting
//! `simbiguity-ice`, `simbiguity-snow`, `simbiguity-texture`, and
//! `simbiguity-render`.

use std::string::String;
use std::vec::Vec;

use simbiguity_core::{Seconds, Simulation};
use simbiguity_ice::{
    ColumnConfig, ColumnForcing, ColumnInput, IceColumn, IceError, IcePack, PackForcing,
    SECONDS_PER_DAY,
};
use simbiguity_locomotion::Animal;
use simbiguity_math::Mat4;
use simbiguity_render::catalog_material::{catalog_material, Finish};
use simbiguity_render::{
    encode_frame, invert_affine_mat4, BonePalette, BonePaletteId, CommandBuffer, FrameBuf, Look,
    LookFlags, Maps, Material, Mesh, MeshId, OrbitCamera, Scene,
};
use simbiguity_texture::Noise;

use crate::cutaway_texture::bake_cutaway_texture;
use crate::geometry::{
    build_cutaway_wall_mesh, build_dark_water_mesh, build_ice_cover_mesh, build_shore_basin_mesh,
    build_snow_drift_mesh,
};
use crate::presets::{
    apply_winter_lighting, build_preset_sim, preset_camera, snow_props_for_temp, PresetKind,
};
use crate::readouts::{format_readouts, pack_profile_floats};
use crate::scene_visuals::{
    add_ice_load_nodes, build_ice_material, update_lead_steam_medium, update_safe_load_nodes,
    LoadNodes,
};
use crate::textures::{bake_ice_albedo, bake_ice_normal, create_ice_textures, IceTextures};
use crate::visual_cache::{
    compute_cutaway_key, compute_ice_material_key, compute_ice_mesh_key, compute_ice_texture_keys,
    compute_snow_mesh_key, VisualCache,
};

/// Running 3D frozen-lake and polar-sea showcase scene.
pub struct IceView {
    /// Active showcase preset.
    pub kind: PresetKind,
    /// 1D vertical lake/ocean water column + ice + snow solver.
    pub column: IceColumn,
    /// 2D wind-driven sea-ice pack solver (ridges & open leads).
    pub pack: IcePack,
    /// Active air temperature (°C).
    pub air_temp_c: f64,
    /// Signed wind speed (`+` onshore/converging, `−` offshore/diverging), m/s.
    pub wind_m_s: f64,
    /// Snowfall rate (m/day).
    pub snowfall_m_per_day: f64,
    /// Configured water salinity (psu).
    pub salinity_psu: f64,
    /// Selected load highlight (`0..=4`).
    pub active_load: u32,
    /// 3D PBR scene graph.
    pub scene: Scene,
    /// Orbitable camera.
    pub camera: OrbitCamera,
    textures: IceTextures,
    noise: Noise,
    ice_mesh: MeshId,
    snow_mesh: MeshId,
    ice_node: usize,
    load_nodes: LoadNodes,
    walker_animal: Animal,
    walker_inv_bind: Vec<Mat4>,
    walker_palette: BonePaletteId,
    visual_cache: VisualCache,
    mesh_version: u32,
    texture_version: u32,
    profile_floats: Vec<f32>,
    buf: FrameBuf,
    out: CommandBuffer,
    text: String,
}

impl IceView {
    /// Builds one of the five showcase presets and warms it into an immediately
    /// legible physical state.
    #[cold]
    #[inline(never)]
    pub fn new(kind: PresetKind) -> Result<Self, IceError> {
        let d = kind.defaults();
        let (column, pack) = build_preset_sim(kind)?;
        let is_polar = kind.is_polar_sea() || d.salinity_psu >= 20.0;

        let mut scene = Scene::new();
        Look::teaching(LookFlags::ALL.without_probes().without_taa()).apply_to_scene(&mut scene);
        apply_winter_lighting(&mut scene, is_polar);

        let textures = create_ice_textures(&mut scene);
        let noise = Noise::new(4041);
        let visual_cache = VisualCache::new(&noise);

        let shore_mesh = scene.add_mesh(build_shore_basin_mesh());
        let cutaway_mesh = scene.add_mesh(build_cutaway_wall_mesh());
        let water_mesh = scene.add_mesh(build_dark_water_mesh());

        let ice_mesh = scene.add_mesh(Mesh::default());
        let snow_mesh = scene.add_mesh(Mesh::default());
        scene.dynamic_meshes.push(ice_mesh);
        scene.dynamic_meshes.push(snow_mesh);

        let mut walker_animal = Animal::human(77);
        walker_animal.set_target_speed(1.15);
        for _ in 0..45 {
            walker_animal.step(Seconds(1.0 / 60.0), |_, _| 0.0);
        }
        let walker_bind = walker_animal.bind_pose_transforms();
        let walker_inv_bind: Vec<Mat4> = walker_bind.iter().map(invert_affine_mat4).collect();
        let walker_palette = scene.add_bone_palette(BonePalette::identity(walker_bind.len()));

        let shore_mat = Material::textured(
            Maps {
                albedo: Some(textures.shore_albedo),
                ..Maps::NONE
            },
            0.85,
            0.0,
        )
        .with_snow(0.55, 0.88, 0.35, false);
        scene.add_node(shore_mesh, Mat4::IDENTITY, shore_mat);

        let cutaway_mat = Material::textured(
            Maps {
                albedo: Some(textures.cutaway_albedo),
                ..Maps::NONE
            },
            0.48,
            0.0,
        );
        scene.add_node(cutaway_mesh, Mat4::IDENTITY, cutaway_mat);

        let mut water_mat = catalog_material("water", Finish::Polished, 0.0, 0);
        water_mat.color = [0.015, 0.055, 0.115];
        water_mat.roughness = 0.08;
        water_mat.transmission = 0.0;
        scene.add_node(water_mesh, Mat4::IDENTITY, water_mat);

        let ice_node = scene.nodes.len();
        scene.add_node(
            ice_mesh,
            Mat4::IDENTITY,
            Material::textured(Maps::NONE, 0.5, 0.0),
        );

        let snow_mat = catalog_material("fresh-snow", Finish::Raw, 0.0, 0)
            .with_snow(0.95, 0.90, 0.50, false)
            .with_subsurface([0.04, 0.06, 0.10], 1.0);
        scene.add_node(snow_mesh, Mat4::IDENTITY, snow_mat);

        let load_nodes = add_ice_load_nodes(&mut scene, &walker_animal, walker_palette);

        let mut view = Self {
            kind,
            column,
            pack,
            air_temp_c: d.air_temp_c,
            wind_m_s: d.wind_m_s,
            snowfall_m_per_day: d.snowfall_m_per_day,
            salinity_psu: d.salinity_psu,
            active_load: d.active_load,
            scene,
            camera: preset_camera(kind),
            textures,
            noise,
            ice_mesh,
            snow_mesh,
            ice_node,
            load_nodes,
            walker_animal,
            walker_inv_bind,
            walker_palette,
            visual_cache,
            mesh_version: 0,
            texture_version: 0,
            profile_floats: Vec::new(),
            buf: FrameBuf::new(),
            out: CommandBuffer::new(),
            text: String::new(),
        };
        view.rebuild_visuals();
        Ok(view)
    }

    /// True when the scene is currently rendering polar sea-ice pack dynamics.
    #[inline]
    pub fn is_polar_mode(&self) -> bool {
        self.kind.is_polar_sea() || self.salinity_psu >= 20.0
    }

    /// Updates air temperature (`°C`), signed wind (`m/s`), and snowfall (`m/day`).
    pub fn set_weather(&mut self, air_temp_c: f64, wind_m_s: f64, snowfall_m_per_day: f64) {
        if air_temp_c.is_finite() {
            self.air_temp_c = air_temp_c.clamp(-40.0, 12.0);
        }
        if wind_m_s.is_finite() {
            self.wind_m_s = wind_m_s.clamp(-25.0, 25.0);
        }
        if snowfall_m_per_day.is_finite() {
            self.snowfall_m_per_day = snowfall_m_per_day.clamp(0.0, 0.30);
        }
        let (snow_rho, snow_k) = snow_props_for_temp(self.air_temp_c);
        self.column.apply(ColumnInput::Forcing(ColumnForcing {
            air_temp_c: self.air_temp_c,
            wind_speed_m_s: self.wind_m_s.abs(),
            snowfall_m_per_day: self.snowfall_m_per_day,
            snow_density_kg_m3: snow_rho,
            snow_conductivity_w_m_k: snow_k,
        }));
        self.rebuild_visuals();
    }

    /// Updates water salinity (`0..=40 psu`) and re-initializes the column's
    /// salinity profile while preserving current weather.
    pub fn set_salinity(&mut self, salinity_psu: f64) -> Result<(), IceError> {
        let s = salinity_psu.clamp(0.0, 40.0);
        if (s - self.salinity_psu).abs() < 0.05 {
            return Ok(());
        }
        self.salinity_psu = s;
        let (snow_rho, snow_k) = snow_props_for_temp(self.air_temp_c);
        let init_t = if s >= 20.0 { -1.5 } else { 3.98 };
        let mut col = IceColumn::new(ColumnConfig {
            depth_m: 12.0,
            n_layers: 24,
            initial_temp_c: init_t,
            initial_salinity_psu: s,
            initial_black_ice_m: self.column.state().black_ice_m.max(0.08),
            initial_snow_ice_m: self.column.state().snow_ice_m,
            initial_snow_depth_m: self.column.state().snow_depth_m,
            snow_density_kg_m3: snow_rho,
            snow_conductivity_w_m_k: snow_k,
            seed: 101 + (self.kind as u64),
            ..ColumnConfig::default()
        })?;
        col.apply(ColumnInput::Forcing(ColumnForcing {
            air_temp_c: self.air_temp_c,
            wind_speed_m_s: self.wind_m_s.abs(),
            snowfall_m_per_day: self.snowfall_m_per_day,
            snow_density_kg_m3: snow_rho,
            snow_conductivity_w_m_k: snow_k,
        }));
        col.step(Seconds(SECONDS_PER_DAY * 2.0));
        self.column = col;
        let is_polar = self.is_polar_mode();
        apply_winter_lighting(&mut self.scene, is_polar);
        self.rebuild_visuals();
        Ok(())
    }

    /// Sets the highlighted safe-load category (`0 = all`, `1 = walker`,
    /// `2 = snowmobile`, `3 = car`, `4 = truck`).
    pub fn set_load(&mut self, load_code: u32) {
        self.active_load = load_code.min(4);
        self.rebuild_visuals();
    }

    /// Sets clear black-ice thickness directly (centimetres) for interactive
    /// Gold safe-load exploration.
    pub fn set_thickness_cm(&mut self, cm: f64) {
        if cm.is_finite() {
            let m = (cm.clamp(0.0, 120.0)) / 100.0;
            self.column.apply(ColumnInput::SetBlackIceThickness(m));
            self.rebuild_visuals();
        }
    }

    /// Sets snow depth directly (centimetres) for exploring insulation and
    /// snow-load flooding.
    pub fn set_snow_depth_cm(&mut self, cm: f64) {
        if cm.is_finite() {
            let m = (cm.clamp(0.0, 80.0)) / 100.0;
            self.column.apply(ColumnInput::SetSnowDepth(m));
            self.rebuild_visuals();
        }
    }

    fn step_polar_pack(&mut self, capped: f64) {
        let div = if self.wind_m_s < 0.0 {
            -self.wind_m_s * 0.45
        } else {
            self.wind_m_s * 0.22
        };
        let pf = PackForcing {
            wind_u: self.wind_m_s,
            wind_v: self.wind_m_s * 0.18,
            wind_divergence_x: div,
            air_temp_c: self.air_temp_c,
            refreeze_leads: true,
        };
        let n_steps = ((capped * 4.0) as usize).clamp(1, 16);
        for _ in 0..n_steps {
            self.pack.step_with_forcing(7_200.0, pf);
        }
    }

    /// Advances both the 1D water/ice column and (in polar mode) the 2D pack
    /// by `days` simulated days.
    pub fn advance_days(&mut self, days: f64) {
        if !(days.is_finite() && days > 0.0) {
            return;
        }
        let capped = days.min(60.0);
        let dt_s = capped * SECONDS_PER_DAY;
        self.column.step(Seconds(dt_s));

        // Step the skinned human walker smoothly across the ice alongside the lake timeline.
        let walk_steps = ((capped * 12.0).round() as usize).clamp(4, 24);
        for _ in 0..walk_steps {
            self.walker_animal.step(Seconds(1.0 / 60.0), |_, _| 0.0);
        }

        if self.is_polar_mode() {
            self.step_polar_pack(capped);
        }

        self.rebuild_visuals();
    }

    fn rebuild_dynamic_meshes(&mut self, pack_fp: u64, is_polar: bool) -> bool {
        let mut mesh_changed = false;

        let ice_mesh_key = compute_ice_mesh_key(&self.column, pack_fp, is_polar);
        if self.visual_cache.check_and_update(0, ice_mesh_key) {
            let new_ice = build_ice_cover_mesh(&self.column, &self.pack, is_polar);
            if let Some(slot) = self.scene.meshes.get_mut(self.ice_mesh.0 as usize) {
                *slot = new_ice;
            }
            mesh_changed = true;
        }

        let snow_mesh_key = compute_snow_mesh_key(&self.column, is_polar);
        if self.visual_cache.check_and_update(1, snow_mesh_key) {
            let new_snow = build_snow_drift_mesh(&self.column, is_polar);
            if let Some(slot) = self.scene.meshes.get_mut(self.snow_mesh.0 as usize) {
                *slot = new_snow;
            }
            mesh_changed = true;
        }

        let ice_mat_key = compute_ice_material_key(&self.column, is_polar);
        if self.visual_cache.check_and_update(2, ice_mat_key) {
            if let Some(node) = self.scene.nodes.get_mut(self.ice_node) {
                node.material = build_ice_material(self.textures, &self.column, is_polar);
            }
        }

        mesh_changed
    }

    fn rebuild_dynamic_textures(&mut self, pack_fp: u64, is_polar: bool) -> bool {
        let mut tex_changed = false;

        let (albedo_key, normal_key, crack_intensity) =
            compute_ice_texture_keys(&self.column, pack_fp, is_polar);
        if self.visual_cache.check_and_update(3, albedo_key) {
            bake_ice_albedo(
                &mut self.scene,
                self.textures,
                &self.column,
                &self.pack,
                is_polar,
                &self.visual_cache.ice_surface_noise,
            );
            tex_changed = true;
        }

        if self.visual_cache.check_and_update(4, [normal_key, 0]) {
            bake_ice_normal(
                &mut self.scene,
                self.textures,
                crack_intensity,
                &mut self.visual_cache.ice_surface_noise,
            );
            tex_changed = true;
        }

        let cutaway_key = compute_cutaway_key(&self.column);
        if self.visual_cache.check_and_update(5, cutaway_key) {
            bake_cutaway_texture(
                &mut self.scene,
                self.textures,
                &self.column,
                &self.noise,
                &mut self.visual_cache.cutaway_noise,
            );
            tex_changed = true;
        }

        tex_changed
    }

    #[cold]
    #[inline(never)]
    fn rebuild_visuals(&mut self) {
        let is_polar = self.is_polar_mode();
        let pack_fp = if is_polar { self.pack.fingerprint() } else { 0 };
        let mesh_changed = self.rebuild_dynamic_meshes(pack_fp, is_polar);
        let tex_changed = self.rebuild_dynamic_textures(pack_fp, is_polar);

        update_safe_load_nodes(
            &mut self.scene,
            self.load_nodes,
            &self.column,
            is_polar,
            &self.walker_animal,
            &self.walker_inv_bind,
            self.walker_palette,
        );
        update_lead_steam_medium(&mut self.scene, &self.pack, self.air_temp_c, is_polar);

        if mesh_changed {
            self.mesh_version = self.mesh_version.wrapping_add(1).max(1);
        }
        if tex_changed {
            self.texture_version = self.texture_version.wrapping_add(1).max(1);
        }
        pack_profile_floats(&self.column, &mut self.profile_floats);
        format_readouts(
            self.kind,
            &self.column,
            &self.pack,
            self.air_temp_c,
            self.wind_m_s,
            self.snowfall_m_per_day,
            self.salinity_psu,
            self.active_load,
            is_polar,
            &mut self.text,
        );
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

    /// Pointer to encoded draw-command words.
    pub fn commands_ptr(&self) -> *const u32 {
        self.out.words().as_ptr()
    }

    /// Pointer to JSON readout bytes.
    pub fn text_ptr(&self) -> *const u8 {
        self.text.as_ptr()
    }

    /// Byte length of JSON readouts.
    pub fn text_len(&self) -> usize {
        self.text.len()
    }

    /// Pointer to packed cutaway profile floats (`[depth, temp, sal, rho] * N`).
    pub fn profile_ptr(&self) -> *const f32 {
        self.profile_floats.as_ptr()
    }

    /// Float count of the packed cutaway profile buffer.
    pub fn profile_len(&self) -> usize {
        self.profile_floats.len()
    }

    /// Mesh revision counter (advances only when a dynamic mesh changes).
    pub fn mesh_version(&self) -> u32 {
        self.mesh_version
    }

    /// Texture revision counter (advances only when a dynamic texture changes).
    pub fn texture_version(&self) -> u32 {
        self.texture_version
    }

    /// Bit-exact 64-bit fingerprint combining column and pack state.
    pub fn fingerprint(&self) -> u64 {
        let mut fp = simbiguity_core::determinism::Fingerprint::new();
        fp.u64(self.column.fingerprint())
            .u64(self.pack.fingerprint());
        fp.finish()
    }
}

/// Per-phase durations (in milliseconds) of a single `advance_days` tick.
#[cfg(test)]
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct TickPhaseTimings {
    pub column_ms: f64,
    pub walker_ms: f64,
    pub pack_ms: f64,
    pub rebuild_visuals_ms: f64,
    pub total_ms: f64,
}

#[cfg(test)]
impl IceView {
    /// Unconditionally rebuilds every mesh, material, and texture using the
    /// original uncached full-rebuild path (for byte-identity and speedup tests).
    pub(crate) fn rebuild_visuals_uncached_full(&mut self) {
        let is_polar = self.is_polar_mode();

        let new_ice = build_ice_cover_mesh(&self.column, &self.pack, is_polar);
        if let Some(slot) = self.scene.meshes.get_mut(self.ice_mesh.0 as usize) {
            *slot = new_ice;
        }
        let new_snow = build_snow_drift_mesh(&self.column, is_polar);
        if let Some(slot) = self.scene.meshes.get_mut(self.snow_mesh.0 as usize) {
            *slot = new_snow;
        }
        if let Some(node) = self.scene.nodes.get_mut(self.ice_node) {
            node.material = build_ice_material(self.textures, &self.column, is_polar);
        }

        crate::test_reference::bake_ice_surface_textures_uncached(
            &mut self.scene,
            self.textures,
            &self.column,
            &self.pack,
            &self.noise,
            is_polar,
        );
        crate::test_reference::bake_cutaway_texture_uncached(
            &mut self.scene,
            self.textures,
            &self.column,
            &self.noise,
        );

        update_safe_load_nodes(
            &mut self.scene,
            self.load_nodes,
            &self.column,
            is_polar,
            &self.walker_animal,
            &self.walker_inv_bind,
            self.walker_palette,
        );
        update_lead_steam_medium(&mut self.scene, &self.pack, self.air_temp_c, is_polar);

        self.mesh_version = self.mesh_version.wrapping_add(1).max(1);
        self.texture_version = self.texture_version.wrapping_add(1).max(1);
        pack_profile_floats(&self.column, &mut self.profile_floats);
        format_readouts(
            self.kind,
            &self.column,
            &self.pack,
            self.air_temp_c,
            self.wind_m_s,
            self.snowfall_m_per_day,
            self.salinity_psu,
            self.active_load,
            is_polar,
            &mut self.text,
        );
    }

    /// Runs one tick like [`Self::advance_days`] and records per-phase timings
    /// using either the incremental visual rebuild (`uncached_full == false`)
    /// or the uncached full-rebuild baseline (`uncached_full == true`).
    pub(crate) fn advance_days_timed(
        &mut self,
        days: f64,
        uncached_full: bool,
    ) -> TickPhaseTimings {
        if !(days.is_finite() && days > 0.0) {
            return TickPhaseTimings::default();
        }
        let capped = days.min(60.0);
        let t_total = std::time::Instant::now();

        let t_col = std::time::Instant::now();
        self.column.step(Seconds(capped * SECONDS_PER_DAY));
        let column_ms = t_col.elapsed().as_secs_f64() * 1_000.0;

        let t_walk = std::time::Instant::now();
        let walk_steps = ((capped * 12.0).round() as usize).clamp(4, 24);
        for _ in 0..walk_steps {
            self.walker_animal.step(Seconds(1.0 / 60.0), |_, _| 0.0);
        }
        let walker_ms = t_walk.elapsed().as_secs_f64() * 1_000.0;

        let t_pack = std::time::Instant::now();
        if self.is_polar_mode() {
            self.step_polar_pack(capped);
        }
        let pack_ms = t_pack.elapsed().as_secs_f64() * 1_000.0;

        let t_vis = std::time::Instant::now();
        if uncached_full {
            self.rebuild_visuals_uncached_full();
        } else {
            self.rebuild_visuals();
        }
        let rebuild_visuals_ms = t_vis.elapsed().as_secs_f64() * 1_000.0;
        let total_ms = t_total.elapsed().as_secs_f64() * 1_000.0;

        TickPhaseTimings {
            column_ms,
            walker_ms,
            pack_ms,
            rebuild_visuals_ms,
            total_ms,
        }
    }
}
