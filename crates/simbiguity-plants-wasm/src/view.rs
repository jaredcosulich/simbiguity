//! 3D botanical garden view composing [`simbiguity_plants`] with
//! [`simbiguity_sky`] solar positions, [`simbiguity_geometry`] meshes,
//! [`simbiguity_render`] instanced PBR + diffuse leaf transmission, and
//! [`simbiguity_plot`] spectral curves.

use std::string::String;
use std::vec::Vec;

use simbiguity_math::{Mat4, Vec3};
use simbiguity_plants::{NeighbourCanopy, Plant, PlantError, SpeciesKind};
use simbiguity_render::{
    encode_frame, CommandBuffer, Daylight, FrameBuf, InstanceSet, InstanceTransform, LightSource,
    Material, Mesh, MeshId, OrbitCamera, Post, Scene,
};

use crate::hud::{build_spectrum_chart, write_readouts_json};
use crate::meshes::{
    build_ground_mesh, build_leaf_blade_mesh, build_sun_marker_mesh, build_tree_wood_mesh,
};
use crate::presets::{compute_sun, default_camera, growing_light_dir, neighbour_canopies};

pub use crate::presets::{species_from_code, CompetitionMode, SceneKind};

/// Complete browser view for the botanical garden demo.
pub struct GardenView {
    kind: SceneKind,
    species_kind: SpeciesKind,
    competition: CompetitionMode,
    seed: u64,
    age_years: u32,
    day_of_year: f64,
    temperature_c: f64,
    sun_hour_utc: f64,
    sun_dir: Vec3,
    sun_elevation_deg: f64,
    sun_azimuth_deg: f64,
    /// Focal simulated tree.
    pub plant: Plant,
    /// Rendered competitor trees in Pair / Stand modes.
    competitors: Vec<(Vec3, Plant)>,
    /// 3D render scene containing ground, trunks/branches, and instanced leaves.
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

        let plant = Plant::new(species_kind.species(), seed)?;
        let camera = default_camera(kind, species_kind);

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
            plant,
            competitors: Vec::new(),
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

        // Grow one representative competitor tree and place rotated copies at
        // each neighbour position in Pair / Stand modes so stand transitions
        // stay instant (<150 ms) in WASM while preserving full 4-neighbour
        // shadow-voxel competition on the focal tree.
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
        self.regrow_all()
    }

    /// Changes the active species and regrows to the current age.
    pub fn set_species(&mut self, species_kind: SpeciesKind) -> Result<(), PlantError> {
        if species_kind == self.species_kind {
            return Ok(());
        }
        self.species_kind = species_kind;
        self.camera = default_camera(self.kind, species_kind);
        self.regrow_all()
    }

    /// Changes competition layout (`Alone`, `Pair`, or `Stand`) and regrows.
    pub fn set_competition(&mut self, mode: CompetitionMode) -> Result<(), PlantError> {
        if mode == self.competition {
            return Ok(());
        }
        self.competition = mode;
        self.regrow_all()
    }

    /// Scrubs day of year (`1..=365`) and temperature (°C) without changing
    /// branch geometry; updates leaf pigments, sky/sun position, and instances.
    pub fn set_season(&mut self, day_of_year: f64, temperature_c: f64) -> Result<(), PlantError> {
        self.plant.set_season(day_of_year, temperature_c)?;
        for (_, comp) in &mut self.competitors {
            comp.set_season(day_of_year, temperature_c)?;
        }
        self.day_of_year = day_of_year;
        self.temperature_c = temperature_c;
        let (dir, elev, az) = compute_sun(day_of_year, self.sun_hour_utc);
        self.sun_dir = dir;
        self.sun_elevation_deg = elev;
        self.sun_azimuth_deg = az;
        self.rebuild_scene(false);
        Ok(())
    }

    /// Changes the time of day (hours UTC, `6..=19`) via `simbiguity-sky::solar_position`.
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

    fn rebuild_scene(&mut self, rebuild_meshes: bool) {
        if rebuild_meshes || self.scene.meshes.is_empty() {
            let mut scene = Scene::new();
            scene.post = Post::filmic();
            scene.ev100 = 13.6;

            let ground_mesh = scene.add_mesh(build_ground_mesh(70.0));
            let leaf_mesh = scene.add_mesh(build_leaf_blade_mesh());
            let sun_mesh = scene.add_mesh(build_sun_marker_mesh());
            let focal_wood = scene.add_mesh(build_tree_wood_mesh(self.plant.branches()));

            // Node 0: Meadow ground.
            scene.add_node(ground_mesh, Mat4::IDENTITY, self.ground_material());
            // Node 1: Focal tree woody skeleton.
            let bark = Material::pbr(self.plant.species().bark_color, 0.88, 0.0);
            scene.add_node(focal_wood, Mat4::IDENTITY, bark);
            // Node 2: Sun disc marker in the sky for clear lighting orientation.
            scene.add_node(
                sun_mesh,
                Mat4::translation(self.sun_dir * 34.0),
                Material::unlit([1.0, 0.94, 0.78]).with_emissive(3.0),
            );

            // Competitor woody trunks/branches (reuse one mesh rotated per stand slot).
            if let Some((_, first_comp)) = self.competitors.first() {
                let comp_bark = Material::pbr(
                    self.plant
                        .species()
                        .bark_color
                        .map(|c| (c * 0.82).clamp(0.0, 1.0)),
                    0.90,
                    0.0,
                );
                let comp_mesh = scene.add_mesh(build_tree_wood_mesh(first_comp.branches()));
                for (idx, (pos, _)) in self.competitors.iter().enumerate() {
                    let yaw = (idx as f64) * core::f64::consts::FRAC_PI_2;
                    let q_yaw = simbiguity_math::Quat::from_axis_angle(Vec3::Y, yaw);
                    let xform = Mat4::translation(*pos) * Mat4::rotation(q_yaw);
                    scene.add_node(comp_mesh, xform, comp_bark);
                }
            }

            // Instanced leaf set for focal + competitor canopies.
            let leaf_mat = self.leaf_material();
            scene.add_instance_set(InstanceSet {
                mesh: leaf_mesh,
                material: leaf_mat,
                transforms: self.collect_leaf_instances(),
                lods: Vec::new(),
                impostor: None,
            });

            self.scene = scene;
            self.mesh_version = self.mesh_version.wrapping_add(1);
        } else {
            // Fast path: update ground tint, sun marker, lighting, and leaf instances without
            // re-uploading woody meshes.
            let ground_mat = self.ground_material();
            let leaf_mat = self.leaf_material();
            let leaf_transforms = self.collect_leaf_instances();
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
        }
        self.apply_lighting_and_sky();
    }

    fn ground_material(&self) -> Material {
        // Meadow grass shifts subtly from lush summer green to warm dry autumn
        // olive and frost-muted winter earth.
        let doy = self.day_of_year;
        let grass = if doy > 265.0 && doy < 335.0 {
            [0.24, 0.25, 0.11]
        } else if doy >= 335.0 || doy < 80.0 {
            [0.22, 0.21, 0.17]
        } else {
            [0.14, 0.27, 0.10]
        };
        Material::pbr(grass, 0.92, 0.0)
    }

    fn leaf_material(&self) -> Material {
        let td = self
            .plant
            .leaf_optics()
            .transmission_diffuse
            .clamp(0.28, 0.68);
        Material::pbr([1.0, 1.0, 1.0], 0.56, 0.0).with_transmission_diffuse(td)
    }

    fn collect_leaf_instances(&self) -> Vec<InstanceTransform> {
        let total = self.plant.leaves().len()
            + self
                .competitors
                .iter()
                .map(|(_, c)| c.leaves().len())
                .sum::<usize>();
        let mut out = Vec::with_capacity(total);
        for leaf in self.plant.leaves() {
            out.push(InstanceTransform {
                translation: leaf.position,
                rotation: leaf.rotation,
                scale: leaf.scale,
                tint: [leaf.color[0], leaf.color[1], leaf.color[2], 1.0],
            });
        }
        for (idx, (offset, comp)) in self.competitors.iter().enumerate() {
            let yaw = (idx as f64) * core::f64::consts::FRAC_PI_2;
            let q_yaw = simbiguity_math::Quat::from_axis_angle(Vec3::Y, yaw);
            for leaf in comp.leaves() {
                out.push(InstanceTransform {
                    translation: q_yaw.rotate(leaf.position) + *offset,
                    rotation: (q_yaw * leaf.rotation).normalize(),
                    scale: leaf.scale,
                    tint: [
                        leaf.color[0] * 0.85,
                        leaf.color[1] * 0.85,
                        leaf.color[2] * 0.85,
                        1.0,
                    ],
                });
            }
        }
        out
    }

    fn apply_lighting_and_sky(&mut self) {
        let elev = self.sun_elevation_deg.clamp(5.0, 85.0);
        // Low sun becomes warm golden; high sun is crisp white-warm daylight.
        let low = ((28.0 - elev) / 22.0).clamp(0.0, 1.0) as f32;
        let sun_color = [1.0, 0.96 - 0.22 * low, 0.90 - 0.44 * low];
        let sun_lux = 52_000.0 + 38_000.0 * ((elev - 8.0) / 55.0).clamp(0.0, 1.0);
        let sky_rgb = [0.46 + 0.18 * low, 0.66 - 0.14 * low, 0.90 - 0.30 * low];
        let ambient_lux = 12_500.0 - 3_500.0 * f64::from(low);

        self.scene.clear = [sky_rgb[0], sky_rgb[1], sky_rgb[2], 1.0];
        self.scene.set_daylight(&Daylight {
            sun_toward: self.sun_dir,
            sun_lux,
            sun_color,
            ambient_lux,
        });
        // Subtle sky-fill bounce light from opposite hemisphere so shaded bark stays readable.
        let fill_dir = Vec3::new(-self.sun_dir.x, 0.75, -self.sun_dir.z)
            .normalize()
            .unwrap_or(Vec3::Y);
        self.scene.lights.push(LightSource::Sun {
            direction: fill_dir,
            lux: 7_500.0,
            color: [0.68, 0.80, 1.0],
        });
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

    /// Writes live botanical and optical measurements into `self.text` and returns its byte length.
    pub fn write_readouts(&mut self) -> usize {
        write_readouts_json(
            &mut self.text,
            &self.plant,
            self.kind.slug(),
            self.competition.slug(),
            self.competitors.len(),
            self.sun_elevation_deg,
            self.sun_azimuth_deg,
            self.sun_hour_utc,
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
