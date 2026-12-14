//! 3D botanical garden view composing [`simbiguity_plants`] (growth, modal
//! branch sway, grass field) with [`simbiguity_weather`] wind gusts,
//! [`simbiguity_sky`] solar positions, [`simbiguity_geometry`] meshes,
//! [`simbiguity_render`] instanced PBR + GPU grass + diffuse leaf transmission,
//! and [`simbiguity_plot`] spectral curves.

use std::string::String;
use std::vec::Vec;

use simbiguity_math::{Mat4, Vec3};
use simbiguity_plants::{
    BranchModes, NeighbourCanopy, Plant, PlantError, SpeciesKind, WoodProperties,
};
use simbiguity_render::{
    encode_frame, CommandBuffer, FrameBuf, Look, LookFlags, Mesh, MeshId, OrbitCamera, Scene,
};

use crate::fall::FallSubsystem;
use crate::hud::{build_spectrum_chart, write_readouts_json, SwayReadouts};
use crate::meshes::{build_tree_wood_rig, WoodRig};
use crate::presets::{compute_sun, default_camera, growing_light_dir, neighbour_canopies};
use crate::scene_build::{
    apply_lighting_and_sky, build_full_scene, collect_leaf_instances, ground_material,
    leaf_material,
};
use crate::wind::{build_storm_sapling, focal_offset_for, SaplingState, WindSubsystem};

pub use crate::presets::{species_from_code, CompetitionMode, SceneKind};

/// Complete browser view for the botanical garden demo.
pub struct GardenView {
    kind: SceneKind,
    species_kind: SpeciesKind,
    competition: CompetitionMode,
    pub(crate) seed: u64,
    age_years: u32,
    day_of_year: f64,
    temperature_c: f64,
    sun_hour_utc: f64,
    sun_dir: Vec3,
    sun_elevation_deg: f64,
    sun_azimuth_deg: f64,
    pub(crate) focal_offset: Vec3,
    /// Focal simulated tree.
    pub plant: Plant,
    /// Modal sway solver for the focal tree.
    pub(crate) focal_sway: BranchModes,
    /// Vertex deformation rig for the focal tree's woody mesh.
    focal_rig: WoodRig,
    /// MeshId of the focal tree's dynamic woody skeleton.
    focal_wood_mesh: MeshId,
    /// Optional 5-year sapling placed beside the old oak in `StormSapling`.
    pub(crate) sapling: Option<SaplingState>,
    /// Rendered competitor trees in Pair / Stand modes.
    competitors: Vec<(Vec3, Plant)>,
    /// Weather gusts, scrolling wind field, and grass oscillator grid.
    pub(crate) wind: WindSubsystem,
    /// Falling leaves, autorotating maple samaras, and single-drop trajectory probe.
    pub(crate) fall: FallSubsystem,
    /// 3D render scene containing ground, trunks/branches, instanced leaves, and grass.
    pub scene: Scene,
    /// Orbit camera around the focal tree.
    pub camera: OrbitCamera,
    /// Monotonically incremented whenever static meshes change.
    pub mesh_version: u32,
    buf: FrameBuf,
    cmds: CommandBuffer,
    /// Latest `simbiguity-plot` spectrum chart meshes.
    pub chart_meshes: Vec<Mesh>,
    /// Latest `simbiguity-plot` spectrum chart command words.
    pub chart_commands: Vec<u32>,
    /// Latest `simbiguity-plot` spectrum chart tick labels JSON.
    pub chart_labels: String,
    text: String,
}

impl GardenView {
    /// Creates a new garden view for preset `kind`. Passing `species_code == u32::MAX`
    /// or `age == 0` uses the scene's defaults.
    pub fn new(
        kind: SceneKind,
        species_code: u32,
        age: u32,
        seed: u64,
    ) -> Result<GardenView, PlantError> {
        let species_kind =
            species_from_code(species_code).unwrap_or_else(|| kind.default_species());
        let age_years = if age == 0 {
            kind.default_age()
        } else {
            age.clamp(1, 60)
        };
        let competition = kind.default_competition();
        let (day_of_year, temperature_c, sun_hour_utc) = kind.default_season();
        let (sun_dir, sun_elevation_deg, sun_azimuth_deg) = compute_sun(day_of_year, sun_hour_utc);
        let wind_speed_m_s = kind.default_wind_speed();
        let focal_offset = focal_offset_for(kind);

        let plant = Plant::new(species_kind.species(), seed)?;
        let focal_sway =
            BranchModes::from_plant(&plant, WoodProperties::for_species(species_kind))?;
        let (_, focal_rig) = build_tree_wood_rig(plant.branches());
        let camera = default_camera(kind, species_kind);
        let wind = WindSubsystem::new(kind, seed, wind_speed_m_s)?;
        let fall = FallSubsystem::new(kind, seed);

        let mut view = GardenView {
            kind,
            species_kind,
            competition,
            seed,
            age_years,
            day_of_year,
            temperature_c,
            sun_hour_utc,
            sun_dir,
            sun_elevation_deg,
            sun_azimuth_deg,
            focal_offset,
            plant,
            focal_sway,
            focal_rig,
            focal_wood_mesh: MeshId(0),
            sapling: None,
            competitors: Vec::new(),
            wind,
            fall,
            scene: Scene::new(),
            camera,
            mesh_version: 0,
            buf: FrameBuf::new(),
            cmds: CommandBuffer::new(),
            chart_meshes: Vec::new(),
            chart_commands: Vec::new(),
            chart_labels: String::new(),
            text: String::new(),
        };
        view.regrow_all()?;
        if wind_speed_m_s > 0.0 {
            view.advance_wind_deterministic(2.4);
        }
        Ok(view)
    }

    fn regrow_all(&mut self) -> Result<(), PlantError> {
        let sp = self.species_kind.species();
        let growth_light = growing_light_dir();
        let neighbours = neighbour_canopies(self.species_kind, self.age_years, self.competition);

        let mut focal = Plant::new(sp, self.seed)?;
        focal.grow_years(self.age_years, growth_light, &neighbours)?;
        focal.set_season(self.day_of_year, self.temperature_c)?;
        self.plant = focal;
        self.focal_sway =
            BranchModes::from_plant(&self.plant, WoodProperties::for_species(self.species_kind))?;

        self.sapling = if self.kind.has_storm_sapling() {
            Some(build_storm_sapling(
                self.seed,
                self.day_of_year,
                self.temperature_c,
                growth_light,
            )?)
        } else {
            None
        };

        self.competitors.clear();
        if let Some(first_nb) = neighbours.first() {
            let mut template = Plant::new(sp, self.seed.wrapping_add(101))?;
            let focal_nb = NeighbourCanopy::new(
                -first_nb.position,
                self.plant.height().max(2.0),
                (self.plant.crown_width() * 0.5).max(1.2),
            );
            template.grow_years(self.age_years, growth_light, &[focal_nb])?;
            template.set_season(self.day_of_year, self.temperature_c)?;
            for nb in &neighbours {
                self.competitors.push((nb.position, template.clone()));
            }
        }

        self.rebuild_grass_blades();
        self.repopulate_fall();
        self.rebuild_scene(true);
        Ok(())
    }

    /// Advances the garden by one growing year.
    pub fn grow_year(&mut self) -> Result<(), PlantError> {
        if self.age_years >= 60 {
            return Ok(());
        }
        self.age_years += 1;
        let growth_light = growing_light_dir();
        let neighbours = neighbour_canopies(self.species_kind, self.age_years, self.competition);
        self.plant.grow_year(growth_light, &neighbours)?;
        self.plant
            .set_season(self.day_of_year, self.temperature_c)?;
        self.focal_sway =
            BranchModes::from_plant(&self.plant, WoodProperties::for_species(self.species_kind))?;

        if let Some((first_pos, first_comp)) = self.competitors.first_mut() {
            let focal_nb = NeighbourCanopy::new(
                -*first_pos,
                self.plant.height().max(2.0),
                (self.plant.crown_width() * 0.5).max(1.2),
            );
            first_comp.grow_year(growth_light, &[focal_nb])?;
            first_comp.set_season(self.day_of_year, self.temperature_c)?;
            let updated = first_comp.clone();
            for (_, comp) in self.competitors.iter_mut().skip(1) {
                *comp = updated.clone();
            }
        }
        self.rebuild_grass_blades();
        self.repopulate_fall();
        self.rebuild_scene(true);
        Ok(())
    }

    /// Sets target age (`1..=60` years), regrowing deterministically from the seed.
    pub fn set_age(&mut self, age: u32) -> Result<(), PlantError> {
        let clamped = age.clamp(1, 60);
        if clamped == self.age_years {
            return Ok(());
        }
        self.age_years = clamped;
        self.regrow_all()?;
        if self.wind.wind_speed_m_s > 0.0 {
            self.advance_wind_deterministic(1.8);
        }
        Ok(())
    }

    /// Changes the active species and regrows to the current age.
    pub fn set_species(&mut self, species_kind: SpeciesKind) -> Result<(), PlantError> {
        if species_kind == self.species_kind {
            return Ok(());
        }
        self.species_kind = species_kind;
        self.camera = default_camera(self.kind, species_kind);
        self.regrow_all()?;
        if self.wind.wind_speed_m_s > 0.0 {
            self.advance_wind_deterministic(1.8);
        }
        Ok(())
    }

    /// Changes competition layout (`Alone`, `Pair`, or `Stand`) and regrows.
    pub fn set_competition(&mut self, mode: CompetitionMode) -> Result<(), PlantError> {
        if mode == self.competition {
            return Ok(());
        }
        self.competition = mode;
        self.regrow_all()?;
        if self.wind.wind_speed_m_s > 0.0 {
            self.advance_wind_deterministic(1.8);
        }
        Ok(())
    }

    /// Scrubs day of year (`1..=365`) and temperature (°C) without changing
    /// branch geometry; updates leaf pigments, sky/sun position, and instances.
    pub fn set_season(&mut self, day_of_year: f64, temperature_c: f64) -> Result<(), PlantError> {
        self.plant.set_season(day_of_year, temperature_c)?;
        if let Some(sap) = &mut self.sapling {
            sap.plant.set_season(day_of_year, temperature_c)?;
        }
        for (_, comp) in &mut self.competitors {
            comp.set_season(day_of_year, temperature_c)?;
        }
        self.day_of_year = day_of_year;
        self.temperature_c = temperature_c;
        let (dir, elev, az) = compute_sun(day_of_year, self.sun_hour_utc);
        self.sun_dir = dir;
        self.sun_elevation_deg = elev;
        self.sun_azimuth_deg = az;
        self.rebuild_grass_blades();
        self.rebuild_scene(false);
        Ok(())
    }

    /// Changes the time of day (hours UTC, `5..=21`) via `simbiguity-sky::solar_position`.
    pub fn set_sun_hour(&mut self, hour_utc: f64) -> Result<(), PlantError> {
        if !(hour_utc.is_finite() && (5.0..=21.0).contains(&hour_utc)) {
            return Err(PlantError::InvalidParameter("sun_hour must be in 5..=21"));
        }
        self.sun_hour_utc = hour_utc;
        let (dir, elev, az) = compute_sun(self.day_of_year, self.sun_hour_utc);
        self.sun_dir = dir;
        self.sun_elevation_deg = elev;
        self.sun_azimuth_deg = az;
        self.rebuild_scene(false);
        Ok(())
    }

    /// Sets mean wind speed (`0..=35` m/s). Setting `0.0` restores still air
    /// immediately (zero deflection on every branch and grass tile).
    pub fn set_wind_speed(&mut self, speed_m_s: f64) -> Result<(), PlantError> {
        let reset_geometry = self.wind.set_wind_speed(
            self.seed,
            speed_m_s,
            &mut self.focal_sway,
            self.sapling.as_mut(),
        )?;
        if reset_geometry {
            self.sync_deformed_geometry();
        }
        if self.fall.active {
            self.fall.recompute_probe(self.wind.wind_speed_m_s);
        }
        apply_lighting_and_sky(
            &mut self.scene,
            self.sun_dir,
            self.sun_elevation_deg,
            self.wind.wind_speed_m_s,
        );
        Ok(())
    }

    /// Advances weather gusts, branch modal oscillators, and the grass tile
    /// grid by `dt` seconds (`0..=2.0`), updating dynamic wood meshes, instanced
    /// leaves, and the GPU grass bend texture.
    pub fn step_wind(&mut self, dt: f64) -> Result<(), PlantError> {
        if !(dt.is_finite() && (0.0..=2.0).contains(&dt)) {
            return Err(PlantError::InvalidParameter(
                "dt must be finite and in 0..=2 s",
            ));
        }
        if dt <= 0.0 || self.wind.wind_speed_m_s <= 1e-9 {
            return Ok(());
        }
        self.advance_wind_deterministic(dt);
        Ok(())
    }

    pub(crate) fn sync_deformed_geometry(&mut self) {
        if let Some(mesh) = self.scene.meshes.get_mut(self.focal_wood_mesh.0 as usize) {
            self.focal_rig
                .deform_into(self.focal_sway.transforms(), &mut mesh.vertices);
        }
        if let Some(sap) = &self.sapling {
            if let Some(mesh) = self.scene.meshes.get_mut(sap.wood_mesh.0 as usize) {
                sap.rig
                    .deform_into(sap.sway.transforms(), &mut mesh.vertices);
            }
        }
        let leaf_transforms = collect_leaf_instances(
            &self.plant,
            &self.focal_sway,
            self.focal_offset,
            self.sapling.as_ref(),
            &self.competitors,
            self.wind.wind_time_s,
        );
        if let Some(set) = self.scene.instance_sets.first_mut() {
            set.transforms = leaf_transforms;
        }
        self.wind.pack_bend_texels();
        if let Some(grass) = self.scene.grass.as_mut() {
            grass.bend_texels.clear();
            grass
                .bend_texels
                .extend_from_slice(&self.wind.grass_bend_texels);
        }
        self.sync_fall_instances();
    }

    fn rebuild_grass_blades(&mut self) {
        self.wind.rebuild_grass_blades(
            self.kind,
            self.seed,
            self.day_of_year,
            self.focal_offset,
            self.plant.trunk_radius(),
            self.sapling.as_ref(),
            &self.competitors,
        );
    }

    fn rebuild_scene(&mut self, rebuild_meshes: bool) {
        if rebuild_meshes || self.scene.meshes.is_empty() {
            let built = build_full_scene(
                self.kind,
                self.day_of_year,
                self.sun_dir,
                self.focal_offset,
                &self.plant,
                &self.focal_sway,
                self.sapling.as_mut(),
                &self.competitors,
                &mut self.wind,
                &self.fall,
            );
            self.scene = built.scene;
            self.focal_rig = built.focal_rig;
            self.focal_wood_mesh = built.focal_wood_mesh;
            self.mesh_version = self.mesh_version.wrapping_add(1);
            self.sync_deformed_geometry();
        } else {
            let ground_mat = ground_material(self.day_of_year);
            let leaf_mat = leaf_material(&self.plant);
            let leaf_transforms = collect_leaf_instances(
                &self.plant,
                &self.focal_sway,
                self.focal_offset,
                self.sapling.as_ref(),
                &self.competitors,
                self.wind.wind_time_s,
            );
            let grass_transforms = self.wind.collect_grass_instances(self.kind);
            let sun_pos = Mat4::translation(self.sun_dir * 34.0);
            if let Some(ground) = self.scene.nodes.first_mut() {
                ground.material = ground_mat;
            }
            if let Some(sun_node) = self.scene.nodes.get_mut(2) {
                sun_node.transform = sun_pos;
            }
            if let Some(set) = self.scene.instance_sets.first_mut() {
                set.material = leaf_mat;
                set.transforms = leaf_transforms;
            }
            if let Some(grass) = self.scene.grass.as_mut() {
                grass.transforms = grass_transforms;
            }
        }
        apply_lighting_and_sky(
            &mut self.scene,
            self.sun_dir,
            self.sun_elevation_deg,
            self.wind.wind_speed_m_s,
        );
        Look::teaching(LookFlags::ALL.without_probes()).apply_to_scene(&mut self.scene);
    }

    /// Encodes one WebGL2 draw-command buffer frame at `width × height`.
    pub fn encode(&mut self, width: u32, height: u32) -> usize {
        self.cmds.clear();
        encode_frame(
            &self.scene,
            &self.camera,
            width.max(1),
            height.max(1),
            &mut self.buf,
            &mut self.cmds,
        );
        self.cmds.words().len()
    }

    /// Pointer to the encoded draw-command buffer words.
    pub fn commands_ptr(&self) -> *const u32 {
        self.cmds.words().as_ptr()
    }

    /// Rebuilds the 380–780 nm leaf reflectance/transmittance `simbiguity-plot` chart.
    pub fn draw_chart(&mut self, width: f64, height: f64) {
        let out = build_spectrum_chart(&self.plant, width.max(16.0), height.max(16.0));
        self.chart_meshes = out.meshes;
        self.chart_commands = out.commands;
        self.chart_labels = out.labels;
    }

    /// Writes live botanical, optical, and wind-sway measurements into `self.text`
    /// and returns its byte length.
    pub fn write_readouts(&mut self) -> usize {
        let sway = SwayReadouts {
            wind_speed_m_s: self.wind.wind_speed_m_s,
            gust_speed_m_s: self.wind.gust_speed_m_s,
            trunk_freq_hz: self.focal_sway.trunk_frequency_hz(),
            twig_freq_hz: self.focal_sway.twig_frequency_hz(),
            max_bend_deg: if self.sapling.is_some() {
                self.focal_sway.trunk_bend_deg()
            } else {
                self.focal_sway.max_bend_deg()
            },
            sapling_bend_deg: self.sapling.as_ref().map(|s| s.sway.trunk_bend_deg()),
            grass_mean_bend: self.wind.grass_field.mean_bend(),
            grass_wave_speed_m_s: self.wind.wind_field.wave_speed(),
        };
        let fall = self
            .fall
            .readouts(self.focal_offset, self.wind.wind_speed_m_s);
        write_readouts_json(
            &mut self.text,
            &self.plant,
            self.kind.slug(),
            self.competition.slug(),
            self.competitors.len(),
            self.sun_elevation_deg,
            self.sun_azimuth_deg,
            self.sun_hour_utc,
            &sway,
            &fall,
        );
        self.text.len()
    }

    /// Pointer to the latest JSON readout bytes.
    pub fn text_ptr(&self) -> *const u8 {
        self.text.as_ptr()
    }

    /// Accesses mesh `id` by index if in range.
    pub fn mesh(&self, id: u32) -> Option<&Mesh> {
        let _ = MeshId(id);
        self.scene.meshes.get(id as usize)
    }
}
