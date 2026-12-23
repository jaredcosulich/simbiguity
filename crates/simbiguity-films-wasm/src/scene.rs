//! Stateful 3D studio scene (`FilmsView`) connecting `simbiguity-films`,
//! `simbiguity-texture`, and `simbiguity-render`.
//!
//! Only the active [`SceneKind`]'s physics model and assets are constructed so
//! scene switches and initial page loads stay well under the interactive frame
//! budget.

use std::string::String;
use std::vec::Vec;

use simbiguity_core::{Seconds, Simulation};
use simbiguity_films::{DrainageInput, DrainageParams, DrainingFilm, FilmsError, Foam2d, SoapMesh};
use simbiguity_math::{Mat4, Vec3};
use simbiguity_render::camera::FULL_FRAME_SENSOR_MM;
use simbiguity_render::{
    encode_frame, CommandBuffer, ExposureMode, FrameBuf, MeshId, NodeId, OrbitCamera,
    PhysicalCamera, Scene, TextureId,
};
use simbiguity_texture::noise::Noise;

use crate::geometry::{
    build_catenoid_apparatus_mesh, build_droplet_offsets, build_plateau_borders_mesh,
    build_soap_mesh_render,
};
use crate::presets::{
    preset_camera, SceneKind, BUBBLE_CENTER_Y, BUBBLE_RADIUS_M, BUBBLE_VISUAL_RADIUS,
    CATENOID_CENTER_Y, CATENOID_RING_RADIUS, TETRA_CENTER_Y, TETRA_EDGE_LEN,
};
use crate::readouts::format_readouts;
use crate::scene_builders::{build_studio_base, init_scene_assets};
use crate::textures::{bake_bubble_thickness_map, bake_foam_texture};

/// Running 3D Soap Films & Bubbles studio showcase.
pub struct FilmsView {
    /// Active scene (`Bubble`, `Catenoid`, `Plateau`, or `Foam`).
    pub kind: SceneKind,
    /// Seed used for deterministic drainage rupture, convection noise, and foam.
    pub seed: u64,
    /// Draining bubble film simulation (populated in `SceneKind::Bubble`).
    pub film: Option<DrainingFilm>,
    /// Minimal surface catenoid mesh (populated in `SceneKind::Catenoid`).
    pub catenoid: Option<SoapMesh>,
    /// Tetrahedral Plateau soap-film mesh (populated in `SceneKind::Plateau`).
    pub plateau: Option<SoapMesh>,
    /// 2D periodic foam simulation (populated in `SceneKind::Foam`).
    pub foam: Option<Foam2d>,
    /// Sampled `(time_s, mean_area)` points for the live `⟨A⟩(t)` foam plot.
    pub foam_history: Vec<(f64, f64)>,
    /// Cached JSON array literal for the 0..=1500 nm Newton colour strip.
    pub(crate) newton_strip_json: String,
    /// 3D PBR scene graph.
    pub scene: Scene,
    /// Orbitable studio camera.
    pub camera: OrbitCamera,
    lens_focal_35mm: Option<f64>,
    noise: Noise,
    thickness_tex: Option<TextureId>,
    foam_tex: Option<TextureId>,
    bubble_node: Option<NodeId>,
    droplet_inst_idx: Option<usize>,
    pop_age_s: f64,
    catenoid_film_mesh: Option<MeshId>,
    catenoid_rings_mesh: Option<MeshId>,
    plateau_film_mesh: Option<MeshId>,
    plateau_borders_mesh: Option<MeshId>,
    mesh_version: u32,
    texture_version: u32,
    buf: FrameBuf,
    out: CommandBuffer,
    text: String,
}

impl FilmsView {
    /// Builds a new studio view for `kind` with deterministic `seed`,
    /// initialising only the simulation required by `kind`.
    pub fn new(kind: SceneKind, seed: u64) -> Result<Self, FilmsError> {
        let noise = Noise::new(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15).wrapping_add(17));
        let mut scene = match kind {
            SceneKind::Foam => build_studio_base(3.4, 70.0),
            _ => build_studio_base(3.2, 58.0),
        };
        let assets = init_scene_assets(kind, seed, &noise, &mut scene)?;

        let mut view = Self {
            kind,
            seed,
            film: assets.film,
            catenoid: assets.catenoid,
            plateau: assets.plateau,
            foam: assets.foam,
            foam_history: assets.foam_history,
            newton_strip_json: assets.newton_strip_json,
            scene,
            camera: preset_camera(kind),
            lens_focal_35mm: None,
            noise,
            thickness_tex: assets.thickness_tex,
            foam_tex: assets.foam_tex,
            bubble_node: assets.bubble_node,
            droplet_inst_idx: assets.droplet_inst_idx,
            pop_age_s: 0.0,
            catenoid_film_mesh: assets.catenoid_film_mesh,
            catenoid_rings_mesh: assets.catenoid_rings_mesh,
            plateau_film_mesh: assets.plateau_film_mesh,
            plateau_borders_mesh: assets.plateau_borders_mesh,
            mesh_version: 1,
            texture_version: 1,
            buf: FrameBuf::new(),
            out: CommandBuffer::new(),
            text: String::new(),
        };
        view.refresh_readouts();
        Ok(view)
    }

    /// Elapsed simulation time (s) for the active scene.
    pub fn sim_time_s(&self) -> f64 {
        match self.kind {
            SceneKind::Bubble => self.film.as_ref().map_or(0.0, |f| f.state().time_s),
            SceneKind::Catenoid => self.catenoid.as_ref().map_or(0.0, |c| c.state().time_s),
            SceneKind::Plateau => self.plateau.as_ref().map_or(0.0, |p| p.state().time_s),
            SceneKind::Foam => self.foam.as_ref().map_or(0.0, |f| f.state().time_s),
        }
    }

    /// Advances the active scene by `dt` seconds and updates dynamic meshes /
    /// textures.
    pub fn step(&mut self, dt: f64) {
        if !dt.is_finite() || dt <= 0.0 {
            return;
        }
        match self.kind {
            SceneKind::Bubble => self.step_bubble(dt),
            SceneKind::Catenoid => {
                if let Some(cat) = &mut self.catenoid {
                    cat.step(Seconds(dt));
                }
                self.sync_catenoid_meshes();
            }
            SceneKind::Plateau => {
                if let Some(plat) = &mut self.plateau {
                    plat.step(Seconds(dt));
                }
                self.sync_plateau_meshes();
            }
            SceneKind::Foam => self.step_foam(dt),
        }
        self.refresh_readouts();
    }

    fn step_bubble(&mut self, dt: f64) {
        let Some(film) = &mut self.film else {
            return;
        };
        let was_ruptured = film.ruptured();
        film.step(Seconds(dt));
        if film.ruptured() {
            self.pop_age_s = if was_ruptured {
                self.pop_age_s + dt
            } else {
                0.02
            };
            if let Some(node) = self.bubble_node {
                self.scene.node_mut(node).transform = Mat4::translation(Vec3::new(0.0, -10.0, 0.0))
                    * Mat4::scale(Vec3::new(0.001, 0.001, 0.001));
            }
            if let Some(inst_idx) = self.droplet_inst_idx {
                self.scene.instances[inst_idx].offsets =
                    build_droplet_offsets(BUBBLE_CENTER_Y, BUBBLE_VISUAL_RADIUS, self.pop_age_s);
            }
        } else if let Some(tid) = self.thickness_tex {
            if let Some(tex) = self.scene.textures.get_mut(tid.0 as usize) {
                bake_bubble_thickness_map(film, &self.noise, film.state().time_s, tex);
                self.texture_version = self.texture_version.wrapping_add(1);
            }
        }
    }

    fn step_foam(&mut self, dt: f64) {
        let Some(foam) = &mut self.foam else {
            return;
        };
        let mut rem = dt;
        while rem > 1e-6 {
            let chunk = rem.min(0.4);
            foam.step(Seconds(chunk));
            rem -= chunk;
            let t = foam.state().time_s;
            let ma = foam.mean_area();
            if self
                .foam_history
                .last()
                .map_or(true, |&(pt, _)| t - pt >= 0.15)
            {
                self.foam_history.push((t, ma));
                if self.foam_history.len() > 160 {
                    self.foam_history.remove(0);
                }
            }
        }
        if let Some(tid) = self.foam_tex {
            if let Some(tex) = self.scene.textures.get_mut(tid.0 as usize) {
                bake_foam_texture(foam, tex);
                self.texture_version = self.texture_version.wrapping_add(1);
            }
        }
    }

    /// Sets the catenoid ring separation ratio `h / R` (clamped `0.2..=1.6`)
    /// and relaxes the minimal surface so the snap past `1.3255` is immediate.
    pub fn set_ratio(&mut self, ratio: f64) -> Result<(), FilmsError> {
        if !ratio.is_finite() || !(0.2..=1.6).contains(&ratio) {
            return Err(FilmsError::InvalidParameter {
                name: "ratio",
                value: ratio,
            });
        }
        if let Some(cat) = &mut self.catenoid {
            let sep = CATENOID_RING_RADIUS * ratio;
            cat.set_separation(sep)?;
            cat.relax(750);
            if self.kind == SceneKind::Catenoid {
                self.sync_catenoid_meshes();
            }
        }
        self.refresh_readouts();
        Ok(())
    }

    /// Updates bubble evaporation rate (`nm/s`, `0..=60`).
    pub fn set_evaporation(&mut self, evap_nm_s: f64) -> Result<(), FilmsError> {
        if !evap_nm_s.is_finite() || !(0.0..=60.0).contains(&evap_nm_s) {
            return Err(FilmsError::InvalidParameter {
                name: "evaporation_nm_s",
                value: evap_nm_s,
            });
        }
        if let Some(film) = &mut self.film {
            film.apply(DrainageInput::SetEvaporationNmS(evap_nm_s));
        }
        self.refresh_readouts();
        Ok(())
    }

    /// Pops the soap bubble immediately into bursting micro-droplets.
    pub fn pop_bubble(&mut self) {
        if let Some(film) = &mut self.film {
            film.apply(DrainageInput::Pop);
        }
        self.pop_age_s = 0.05;
        if let Some(node) = self.bubble_node {
            self.scene.node_mut(node).transform = Mat4::translation(Vec3::new(0.0, -10.0, 0.0))
                * Mat4::scale(Vec3::new(0.001, 0.001, 0.001));
        }
        if let Some(inst_idx) = self.droplet_inst_idx {
            self.scene.instances[inst_idx].offsets =
                build_droplet_offsets(BUBBLE_CENTER_Y, BUBBLE_VISUAL_RADIUS, self.pop_age_s);
        }
        self.refresh_readouts();
    }

    /// Blows a fresh iridescent bubble (resets `DrainingFilm` and restores the
    /// sphere node).
    pub fn blow_fresh(&mut self) -> Result<(), FilmsError> {
        let evap = self
            .film
            .as_ref()
            .map_or(3.5, |f| f.params().evaporation_nm_s);
        let mut params = DrainageParams::studio_bubble(BUBBLE_RADIUS_M);
        params.evaporation_nm_s = evap;
        let fresh = DrainingFilm::new(params, self.seed)?;
        self.pop_age_s = 0.0;
        if let Some(node) = self.bubble_node {
            self.scene.node_mut(node).transform =
                Mat4::translation(Vec3::new(0.0, BUBBLE_CENTER_Y, 0.0));
        }
        if let Some(inst_idx) = self.droplet_inst_idx {
            self.scene.instances[inst_idx].offsets.clear();
        }
        if let Some(tid) = self.thickness_tex {
            if let Some(tex) = self.scene.textures.get_mut(tid.0 as usize) {
                bake_bubble_thickness_map(&fresh, &self.noise, 0.0, tex);
                self.texture_version = self.texture_version.wrapping_add(1);
            }
        }
        self.film = Some(fresh);
        self.refresh_readouts();
        Ok(())
    }

    /// Updates orbit camera spherical coordinates (pass `NaN` to keep a field).
    pub fn set_camera(&mut self, yaw: f64, pitch: f64, distance: f64) {
        if yaw.is_finite() {
            self.camera.yaw = yaw;
        }
        if pitch.is_finite() {
            self.camera.pitch = pitch;
        }
        if distance.is_finite() && distance > 0.1 {
            self.camera.distance = distance;
        }
    }

    /// Sets the physical 35 mm-equivalent focal length and fixed `EV₁₀₀`,
    /// switching auto-exposure to manual.
    pub fn set_lens(&mut self, focal_35mm: f64, ev100: f64) {
        if !focal_35mm.is_finite() || focal_35mm <= 0.0 || !ev100.is_finite() {
            return;
        }
        let phys = PhysicalCamera {
            focal_length_mm: focal_35mm,
            sensor_mm: FULL_FRAME_SENSOR_MM,
            exposure_mode: ExposureMode::Manual,
            ..PhysicalCamera::default()
        };
        self.lens_focal_35mm = Some(focal_35mm);
        self.camera.fov_y = phys.fov_y(16.0 / 9.0);
        self.scene.ev100 = ev100;
        self.scene.post.camera.lens.focal_length_mm = focal_35mm;
        self.scene.post.camera.lens.sensor_mm = FULL_FRAME_SENSOR_MM;
        self.scene.post.camera.lens.exposure_mode = ExposureMode::Manual;
    }

    fn sync_catenoid_meshes(&mut self) {
        let Some(cat) = &self.catenoid else {
            return;
        };
        if let Some(mid) = self.catenoid_film_mesh {
            if let Some(slot) = self.scene.meshes.get_mut(mid.0 as usize) {
                *slot = build_soap_mesh_render(
                    cat,
                    CATENOID_CENTER_Y,
                    true,
                    CATENOID_RING_RADIUS * 1.4,
                );
            }
        }
        if let Some(mid) = self.catenoid_rings_mesh {
            let (_, sep) = cat
                .ring_dimensions()
                .unwrap_or((CATENOID_RING_RADIUS, CATENOID_RING_RADIUS));
            if let Some(slot) = self.scene.meshes.get_mut(mid.0 as usize) {
                *slot = build_catenoid_apparatus_mesh(CATENOID_RING_RADIUS, sep, CATENOID_CENTER_Y);
            }
        }
        self.mesh_version = self.mesh_version.wrapping_add(1);
    }

    fn sync_plateau_meshes(&mut self) {
        let Some(plat) = &self.plateau else {
            return;
        };
        if let Some(mid) = self.plateau_film_mesh {
            if let Some(slot) = self.scene.meshes.get_mut(mid.0 as usize) {
                *slot = build_soap_mesh_render(plat, TETRA_CENTER_Y, false, TETRA_EDGE_LEN);
            }
        }
        if let (Some(mid), Some((_, _, lines))) =
            (self.plateau_borders_mesh, plat.tetrahedral_frame_geometry())
        {
            if let Some(slot) = self.scene.meshes.get_mut(mid.0 as usize) {
                *slot = build_plateau_borders_mesh(&lines, TETRA_CENTER_Y, 0.0055);
            }
        }
        self.mesh_version = self.mesh_version.wrapping_add(1);
    }

    /// Current mesh revision counter (increments whenever dynamic geometry changes).
    pub fn mesh_version(&self) -> u32 {
        self.mesh_version
    }

    /// Current texture revision counter (increments when live textures re-bake).
    pub fn texture_version(&self) -> u32 {
        self.texture_version
    }

    /// Deterministic 64-bit state fingerprint of the active simulation.
    pub fn fingerprint(&self) -> u64 {
        match self.kind {
            SceneKind::Bubble => self.film.as_ref().map_or(0, DrainingFilm::fingerprint),
            SceneKind::Catenoid => self.catenoid.as_ref().map_or(0, SoapMesh::fingerprint),
            SceneKind::Plateau => self.plateau.as_ref().map_or(0, SoapMesh::fingerprint),
            SceneKind::Foam => self.foam.as_ref().map_or(0, Foam2d::fingerprint),
        }
    }

    /// Encodes one WebGL2 draw-command buffer frame for viewport `width × height`.
    pub fn encode(&mut self, width: u32, height: u32) -> usize {
        self.out.clear();
        let mut camera = self.camera;
        if let Some(focal) = self.lens_focal_35mm {
            let aspect = f64::from(width.max(1)) / f64::from(height.max(1));
            let phys = PhysicalCamera {
                focal_length_mm: focal,
                sensor_mm: FULL_FRAME_SENSOR_MM,
                ..PhysicalCamera::default()
            };
            camera.fov_y = phys.fov_y(aspect);
        }
        encode_frame(
            &self.scene,
            &camera,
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

    fn refresh_readouts(&mut self) {
        self.text = format_readouts(self);
    }

    /// Byte length of the formatted UTF-8 JSON readouts.
    pub fn text_len(&self) -> usize {
        self.text.len()
    }

    /// Pointer to the formatted UTF-8 JSON readouts.
    pub fn text_ptr(&self) -> *const u8 {
        self.text.as_ptr()
    }
}
