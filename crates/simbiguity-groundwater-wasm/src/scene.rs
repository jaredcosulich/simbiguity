//! 3D PBR scene controller for `simbiguity-groundwater-wasm`.

use std::string::String;
use std::vec::Vec;

use simbiguity_groundwater::{
    Aquifer, GroundwaterError, KarstNetwork, SpeleothemSite, SECONDS_PER_YEAR,
};
use simbiguity_math::Mat4;
use simbiguity_render::{
    encode_frame, CommandBuffer, FrameBuf, Look, LookFlags, Maps, Material, MeshId, OrbitCamera,
    Scene, TextureId,
};

use crate::geometry::build_preset_meshes;
use crate::presets::{apply_preset_lighting, build_preset_models, preset_camera, PresetKind};
use crate::readouts::format_readouts_and_section;
use crate::textures::{
    bake_cutface_texture, bake_limestone_texture, bake_water_texture, create_textures,
};

/// Interactive 3D Caves & Groundwater showcase view.
pub struct GroundwaterView {
    /// Active showcase preset (`Hillside`, `Well`, `Karst`, or `Chamber`).
    pub kind: PresetKind,
    /// 2D Darcy aquifer simulation.
    pub aquifer: Aquifer,
    /// Karst fracture network simulation.
    pub karst: KarstNetwork,
    /// Cave chamber speleothem drip sites.
    pub speleothems: Vec<SpeleothemSite>,
    /// Ground surface elevation grid (m).
    pub surface_elev: Vec<f64>,
    /// Current rainfall recharge rate (mm/yr).
    pub rain_mm_yr: f64,
    /// Current pumping well extraction rate (L/s).
    pub well_l_s: f64,
    /// Current soil $P_{\text{CO}_2}$ (atm).
    pub soil_pco2_atm: f64,
    /// Current cave air $P_{\text{CO}_2}$ (atm).
    pub cave_pco2_atm: f64,
    /// Normalized drip animation phase in `[0, 1)`.
    pub drip_phase: f64,
    /// 3D PBR scene.
    pub scene: Scene,
    /// Orbitable camera.
    pub camera: OrbitCamera,
    cut_tex: TextureId,
    body_mesh: MeshId,
    overlay_mesh: MeshId,
    water_mesh: MeshId,
    conduit_mesh: MeshId,
    mesh_version: u32,
    buf: FrameBuf,
    out: CommandBuffer,
    text: String,
    section: Vec<f32>,
}

impl GroundwaterView {
    /// Builds one of the four Caves & Groundwater showcase presets.
    pub fn new(kind: PresetKind) -> Result<Self, GroundwaterError> {
        let (aquifer, karst, speleothems, surface_elev) = build_preset_models(kind)?;
        let rain_mm_yr = kind.default_rain_mm_yr();
        let well_l_s = kind.default_well_l_s();
        let soil_pco2_atm = kind.default_soil_pco2();
        let cave_pco2_atm = kind.default_cave_pco2();

        let mut scene = Scene::new();
        Look::teaching(LookFlags::ALL.without_probes()).apply_to_scene(&mut scene);

        let (cut_tex, rock_tex, water_tex) = create_textures(&mut scene);
        bake_limestone_texture(&mut scene, rock_tex, kind);
        bake_water_texture(&mut scene, water_tex);
        bake_cutface_texture(&mut scene, cut_tex, kind, &aquifer, &karst, &surface_elev);

        let (m_body, m_overlay, m_water, m_conduit) =
            build_preset_meshes(kind, &aquifer, &karst, &speleothems, &surface_elev, 0.28);
        let body_mesh = scene.add_mesh(m_body);
        let overlay_mesh = scene.add_mesh(m_overlay);
        let water_mesh = scene.add_mesh(m_water);
        let conduit_mesh = scene.add_mesh(m_conduit);
        scene.dynamic_meshes.push(body_mesh);
        scene.dynamic_meshes.push(overlay_mesh);
        scene.dynamic_meshes.push(water_mesh);
        scene.dynamic_meshes.push(conduit_mesh);

        // Assign physically plausible materials per preset.
        let rock_maps = Maps {
            albedo: Some(rock_tex),
            ..Maps::NONE
        };
        let cut_maps = Maps {
            albedo: Some(cut_tex),
            ..Maps::NONE
        };

        let body_mat = Material::textured(rock_maps, 0.86, 0.0);
        let overlay_mat = match kind {
            PresetKind::Chamber => {
                // Wet translucent calcite speleothems gleaming under headlamp light.
                Material::textured(cut_maps, 0.28, 0.0)
                    .with_clearcoat(0.88, 0.08)
                    .with_subsurface([0.65, 0.44, 0.22], 0.55)
            }
            PresetKind::Well => Material::textured(cut_maps, 0.34, 0.0).with_clearcoat(0.65, 0.14),
            PresetKind::Hillside | PresetKind::Karst => Material::textured(cut_maps, 0.78, 0.0),
        };
        let water_maps = Maps {
            albedo: Some(water_tex),
            ..Maps::NONE
        };
        let water_mat = Material::textured(water_maps, 0.12, 0.0)
            .with_clearcoat(0.92, 0.05)
            .with_transmission(0.55);
        let conduit_mat = Material::textured(water_maps, 0.22, 0.0).with_clearcoat(0.75, 0.12);

        scene.add_node(body_mesh, Mat4::IDENTITY, body_mat);
        scene.add_node(overlay_mesh, Mat4::IDENTITY, overlay_mat);
        scene.add_node(water_mesh, Mat4::IDENTITY, water_mat);
        scene.add_node(conduit_mesh, Mat4::IDENTITY, conduit_mat);

        apply_preset_lighting(&mut scene, kind);

        let mut view = Self {
            kind,
            aquifer,
            karst,
            speleothems,
            surface_elev,
            rain_mm_yr,
            well_l_s,
            soil_pco2_atm,
            cave_pco2_atm,
            drip_phase: 0.28,
            scene,
            camera: preset_camera(kind),
            cut_tex,
            body_mesh,
            overlay_mesh,
            water_mesh,
            conduit_mesh,
            mesh_version: 1,
            buf: FrameBuf::new(),
            out: CommandBuffer::new(),
            text: String::new(),
            section: Vec::new(),
        };
        view.refresh_readouts();
        Ok(view)
    }

    /// Sets annual rainfall recharge (mm/yr) and re-solves steady-state head.
    pub fn set_rain(&mut self, rain_mm_yr: f64) -> Result<(), GroundwaterError> {
        if !(rain_mm_yr.is_finite() && (0.0..=5000.0).contains(&rain_mm_yr)) {
            return Err(GroundwaterError::InvalidParameter {
                name: "rain_mm_yr",
                value: rain_mm_yr,
            });
        }
        self.rain_mm_yr = rain_mm_yr;
        let rain_m_s = (rain_mm_yr / 1000.0) / SECONDS_PER_YEAR;
        self.aquifer.set_uniform_recharge(rain_m_s)?;
        self.aquifer.solve_steady()?;
        self.rebuild_visuals();
        Ok(())
    }

    /// Sets pumping well extraction rate (L/s) and re-solves steady-state head.
    pub fn set_well(&mut self, rate_l_s: f64) -> Result<(), GroundwaterError> {
        if !(rate_l_s.is_finite() && (0.0..=200.0).contains(&rate_l_s)) {
            return Err(GroundwaterError::InvalidParameter {
                name: "rate_l_s",
                value: rate_l_s,
            });
        }
        self.well_l_s = rate_l_s;
        if !self.aquifer.wells().is_empty() {
            self.aquifer.set_well_rate(0, rate_l_s * 1e-3)?;
            self.aquifer.solve_steady()?;
        }
        self.rebuild_visuals();
        Ok(())
    }

    /// Sets soil and cave $P_{\text{CO}_2}$ (atm) across karst and speleothem models.
    pub fn set_pco2(&mut self, soil_atm: f64, cave_atm: f64) -> Result<(), GroundwaterError> {
        self.karst.set_soil_pco2(soil_atm)?;
        for s in &mut self.speleothems {
            s.set_pco2(soil_atm, cave_atm)?;
        }
        self.soil_pco2_atm = soil_atm;
        self.cave_pco2_atm = cave_atm;
        self.rebuild_visuals();
        Ok(())
    }

    /// Advances geological time by `years` Julian years across karst dissolution
    /// and speleothem deposition, and updates the drip animation phase.
    pub fn advance_years(&mut self, years: f64) -> Result<(), GroundwaterError> {
        if !(years.is_finite() && years >= 0.0) {
            return Err(GroundwaterError::InvalidParameter {
                name: "years",
                value: years,
            });
        }
        let clamped = years.min(25_000.0);
        if clamped > 0.0 {
            match self.kind {
                PresetKind::Karst => {
                    self.karst.step_years(clamped)?;
                }
                PresetKind::Chamber => {
                    for s in &mut self.speleothems {
                        s.step_years(clamped)?;
                    }
                    self.drip_phase = (self.drip_phase + 0.17).fract();
                }
                PresetKind::Hillside | PresetKind::Well => {
                    // Refresh steady aquifer + advance background karst/speleothems gently.
                    self.aquifer.solve_steady()?;
                    self.karst.step_years(clamped.min(500.0))?;
                    for s in &mut self.speleothems {
                        s.step_years(clamped.min(500.0))?;
                    }
                }
            }
        }
        self.rebuild_visuals();
        Ok(())
    }

    fn rebuild_visuals(&mut self) {
        bake_cutface_texture(
            &mut self.scene,
            self.cut_tex,
            self.kind,
            &self.aquifer,
            &self.karst,
            &self.surface_elev,
        );
        let (m_body, m_overlay, m_water, m_conduit) = build_preset_meshes(
            self.kind,
            &self.aquifer,
            &self.karst,
            &self.speleothems,
            &self.surface_elev,
            self.drip_phase,
        );
        if let Some(slot) = self.scene.meshes.get_mut(self.body_mesh.0 as usize) {
            *slot = m_body;
        }
        if let Some(slot) = self.scene.meshes.get_mut(self.overlay_mesh.0 as usize) {
            *slot = m_overlay;
        }
        if let Some(slot) = self.scene.meshes.get_mut(self.water_mesh.0 as usize) {
            *slot = m_water;
        }
        if let Some(slot) = self.scene.meshes.get_mut(self.conduit_mesh.0 as usize) {
            *slot = m_conduit;
        }
        self.mesh_version = self.mesh_version.wrapping_add(1).max(1);
        self.refresh_readouts();
    }

    fn refresh_readouts(&mut self) {
        format_readouts_and_section(
            self.kind,
            &self.aquifer,
            &self.karst,
            &self.speleothems,
            &self.surface_elev,
            self.rain_mm_yr,
            self.well_l_s,
            self.soil_pco2_atm,
            self.cave_pco2_atm,
            &mut self.text,
            &mut self.section,
        );
    }

    /// Encodes one WebGL2 command-buffer frame for viewport `width × height`.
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

    /// Pointer to the encoded frame command buffer words.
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

    /// Pointer to the packed `f32` cut-face section array.
    pub fn section_ptr(&self) -> *const f32 {
        self.section.as_ptr()
    }

    /// Element count of the packed `f32` cut-face section array.
    pub fn section_len(&self) -> usize {
        self.section.len()
    }

    /// Monotonically increasing mesh/texture revision counter.
    pub fn mesh_version(&self) -> u32 {
        self.mesh_version
    }

    /// Bit-exact FNV-1a 64-bit fingerprint over aquifer heads, karst fracture
    /// apertures, and speleothem dimensions for native-vs-WASM determinism checks.
    pub fn fingerprint(&self) -> u64 {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        let mix = |acc: &mut u64, v: f64| {
            let bits = if v == 0.0 { 0u64 } else { v.to_bits() };
            *acc ^= bits;
            *acc = acc.wrapping_mul(0x0000_0100_0000_01b3);
        };
        for &v in self.aquifer.heads() {
            mix(&mut h, v);
        }
        for e in self.karst.edges() {
            mix(&mut h, e.aperture_m);
            mix(&mut h, e.discharge_m3_s);
        }
        for s in &self.speleothems {
            mix(&mut h, s.stalactite_length_m());
            mix(&mut h, s.stalagmite_height_m());
            mix(&mut h, s.stalagmite_radius_m());
        }
        h
    }
}
