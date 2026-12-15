//! Photorealistic 3D forest stand scene builder for [`crate::forest::ForestView`].
//!
//! Renders every living tree from [`simbiguity_plants::Forest`] as a per-species
//! instanced crown (`InstanceSet` with 2-level LOD, octahedral billboard
//! impostor, and sun shadow casting for canopy sunflecks and volumetric shafts)
//! paired with instanced trunks, mossy fallen logs, a Beer–Lambert-driven forest
//! floor texture, PROSPECT seasonal leaf optics, froxel haze shafts, and motes.

use std::vec;
use std::vec::Vec;

use simbiguity_math::{float, Mat4, Quat, Vec3};
use simbiguity_plants::{
    forest::{species_index, SPECIES_COUNT},
    model_leaf_optics, seasonal_pigments, Forest, LeafOptics, PlantError, SeasonState, SpeciesKind,
    FOREST_INSTANCE_STRIDE,
};
use simbiguity_render::{
    encode_frame, shadow::SUN_ANGULAR_RADIUS, CommandBuffer, FrameBuf, Impostor, InstanceTransform,
    LodLevel, Look, Maps, Material, Medium, Mesh, MeshId, Motes, NodeId, OrbitCamera, Scene,
    Shadow, Texture, TextureId,
};

use crate::forest::ForestPreset;
use crate::forest_assets::{
    default_forest_camera, register_crown_assets, register_instance_sets, sync_fallen_logs,
};
use crate::forest_meshes::{build_forest_floor_mesh, build_surround_mesh};
use crate::forest_textures::{bake_floor_textures, hash_unit};
use crate::meshes::build_sun_marker_mesh;
use crate::presets::compute_sun;
use crate::scene_build::apply_lighting_and_sky;

/// Default summer day of year (`185` = early July).
pub const DEFAULT_FOREST_DOY: f64 = 185.0;
/// Default warm summer air temperature (°C).
pub const DEFAULT_FOREST_TEMP_C: f64 = 22.0;
/// Default afternoon golden-hour UTC sun hour (`16.3`).
pub const DEFAULT_FOREST_SUN_HOUR: f64 = 16.3;
/// Minimum `leaf_fraction` below which deciduous species switch to bare winter branches.
pub const BARE_BRANCH_THRESHOLD: f64 = 0.05;

/// Complete 3D forest stand scene, camera, seasonal phenology state, and
/// reusable frame/command buffers.
pub struct ForestScene {
    /// Underlying `simbiguity-render` scene graph.
    pub scene: Scene,
    /// Interactive orbit camera framing the stand.
    pub camera: OrbitCamera,
    extent: [f64; 2],
    day_of_year: f64,
    temperature_c: f64,
    sun_hour: f64,
    season_states: [SeasonState; SPECIES_COUNT],
    leaf_optics: [LeafOptics; SPECIES_COUNT],
    crown_sets: [usize; SPECIES_COUNT],
    trunk_set: usize,
    fallen_set: usize,
    species_lod0: [MeshId; SPECIES_COUNT],
    species_lod1: [MeshId; SPECIES_COUNT],
    species_impostors: [Option<Impostor>; SPECIES_COUNT],
    bare_branch_lod0: MeshId,
    bare_branch_lod1: MeshId,
    foliage_maps: Maps,
    floor_albedo_tex: TextureId,
    floor_light_tex: TextureId,
    sun_node: NodeId,
    mesh_version: u32,
    texture_version: u32,
    instances_dirty: bool,
    pack_scratch: Vec<f32>,
    frame_buf: FrameBuf,
    cmd_buf: CommandBuffer,
    last_viewport: (u32, u32),
}

impl ForestScene {
    /// Builds a new 3D forest stand scene matching `forest` and `preset`.
    pub fn new(forest: &Forest, preset: ForestPreset) -> Self {
        let extent = forest.extent();
        let mut scene = Scene::new();
        scene.ev100 = 13.4;

        let floor_mesh = scene.add_mesh(build_forest_floor_mesh(extent[0], extent[1]));
        let surround_mesh = scene.add_mesh(build_surround_mesh(extent[0], extent[1], 260.0));
        let sun_mesh = scene.add_mesh(build_sun_marker_mesh());
        let assets = register_crown_assets(&mut scene);

        let (nx, nz) = forest.grid_dims();
        let grid_w = (nx as u32).max(1);
        let grid_h = (nz as u32).max(1);
        let px_len = (grid_w as usize) * (grid_h as usize) * 4;
        let floor_albedo_tex = scene.add_texture(Texture {
            width: grid_w,
            height: grid_h,
            pixels: vec![128; px_len],
            srgb: true,
        });
        let floor_light_tex = scene.add_texture(Texture {
            width: grid_w,
            height: grid_h,
            pixels: vec![255; px_len],
            srgb: false,
        });

        let floor_maps = Maps {
            albedo: Some(floor_albedo_tex),
            metal_rough: Some(floor_light_tex),
            ..Maps::NONE
        };
        scene.add_node(
            floor_mesh,
            Mat4::IDENTITY,
            Material::textured(floor_maps, 0.94, 0.0),
        );
        scene.add_node(
            surround_mesh,
            Mat4::translation(Vec3::new(0.0, -0.04, 0.0)),
            Material::textured(Maps::NONE, 0.94, 0.0).with_tint([0.14, 0.19, 0.09]),
        );
        let sun_node = scene.add_node(
            sun_mesh,
            Mat4::translation(Vec3::new(extent[0] * 0.5, 65.0, extent[1] * 0.5)),
            Material::unlit([1.0, 0.94, 0.78]).with_emissive(3.0),
        );

        let default_season = seasonal_pigments(
            &SpeciesKind::Beech.species(),
            DEFAULT_FOREST_DOY,
            DEFAULT_FOREST_TEMP_C,
        )
        .unwrap_or_else(|_| SeasonState {
            day_of_year: DEFAULT_FOREST_DOY,
            temperature_c: DEFAULT_FOREST_TEMP_C,
            leaf_fraction: 1.0,
            leaf_scale_factor: 1.0,
            pigments: simbiguity_plants::LeafPigments::summer_broadleaf(),
        });
        let default_optics = model_leaf_optics(&default_season.pigments);
        let (crown_sets, trunk_set, fallen_set) =
            register_instance_sets(&mut scene, &assets, default_optics);

        let mote_mesh = scene.add_mesh(Mesh::sphere(1.0, 4, 6));
        scene.motes = Some(Motes::new(
            mote_mesh,
            640,
            Vec3::new(3.0, 1.2, 3.0),
            Vec3::new((extent[0] - 3.0).max(5.0), 22.0, (extent[1] - 3.0).max(5.0)),
            0.032,
            0xF02E_5711,
        ));

        let mut fs = Self {
            scene,
            camera: default_forest_camera(extent, preset),
            extent,
            day_of_year: DEFAULT_FOREST_DOY,
            temperature_c: DEFAULT_FOREST_TEMP_C,
            sun_hour: DEFAULT_FOREST_SUN_HOUR,
            season_states: [default_season; SPECIES_COUNT],
            leaf_optics: [default_optics; SPECIES_COUNT],
            crown_sets,
            trunk_set,
            fallen_set,
            species_lod0: assets.species_lod0,
            species_lod1: assets.species_lod1,
            species_impostors: assets.species_impostors,
            bare_branch_lod0: assets.bare_branch_lod0,
            bare_branch_lod1: assets.bare_branch_lod1,
            foliage_maps: assets.foliage_maps,
            floor_albedo_tex,
            floor_light_tex,
            sun_node,
            mesh_version: 1,
            texture_version: 1,
            instances_dirty: true,
            pack_scratch: Vec::new(),
            frame_buf: FrameBuf::new(),
            cmd_buf: CommandBuffer::new(),
            last_viewport: (960, 600),
        };
        let _ = fs.apply_season(DEFAULT_FOREST_DOY, DEFAULT_FOREST_TEMP_C);
        fs.sync_instances(forest);
        fs.sync_floor(forest);
        fs.instances_dirty = false;
        fs
    }

    /// Marks the instanced stand and floor light texture dirty so the next
    /// `encode` refreshes them from `Forest`.
    pub fn mark_dirty(&mut self) {
        self.instances_dirty = true;
    }

    /// Current seasonal day of year (`1..=366`).
    pub fn day_of_year(&self) -> f64 {
        self.day_of_year
    }

    /// Current ambient temperature (°C) driving seasonal pigments.
    pub fn temperature_c(&self) -> f64 {
        self.temperature_c
    }

    /// Current sun hour UTC.
    pub fn sun_hour(&self) -> f64 {
        self.sun_hour
    }

    /// Returns the cached [`SeasonState`] for `kind`.
    pub fn season_state(&self, kind: SpeciesKind) -> SeasonState {
        self.season_states[species_index(kind)]
    }

    /// Returns the cached [`LeafOptics`] for `kind`.
    pub fn species_leaf_optics(&self, kind: SpeciesKind) -> LeafOptics {
        self.leaf_optics[species_index(kind)]
    }

    /// Returns the `InstanceSet` index for `kind`'s crowns.
    pub fn crown_set_index(&self, kind: SpeciesKind) -> usize {
        self.crown_sets[species_index(kind)]
    }

    /// Returns the `MeshId` used for bare deciduous winter branches.
    pub fn bare_branch_mesh(&self) -> MeshId {
        self.bare_branch_lod0
    }

    /// Returns the `TextureId` of the linear Beer–Lambert forest-floor light map.
    pub fn floor_light_texture(&self) -> TextureId {
        self.floor_light_tex
    }

    /// Current mesh upload version counter.
    pub fn mesh_version(&self) -> u32 {
        self.mesh_version
    }

    /// Current texture upload version counter.
    pub fn texture_version(&self) -> u32 {
        self.texture_version
    }

    /// Pointer to the encoded `u32` draw command buffer.
    pub fn commands_ptr(&self) -> *const u32 {
        self.cmd_buf.words().as_ptr()
    }

    /// Length in `u32` words of the last encoded draw command buffer.
    pub fn commands_len(&self) -> usize {
        self.cmd_buf.words().len()
    }

    /// Updates seasonal pigments, leaf optics, crown materials, bare-branch mesh
    /// selection, and sun/sky mood for `(day_of_year, temperature_c)`.
    pub fn apply_season(&mut self, day_of_year: f64, temp_c: f64) -> Result<(), PlantError> {
        let mut next_states = self.season_states;
        let mut next_optics = self.leaf_optics;
        for kind in SpeciesKind::ALL {
            let idx = species_index(kind);
            let sp = kind.species();
            let st = seasonal_pigments(&sp, day_of_year, temp_c)?;
            let op = model_leaf_optics(&st.pigments);
            next_states[idx] = st;
            next_optics[idx] = op;
        }
        self.day_of_year = day_of_year;
        self.temperature_c = temp_c;
        self.season_states = next_states;
        self.leaf_optics = next_optics;

        for kind in SpeciesKind::ALL {
            let idx = species_index(kind);
            let sp = kind.species();
            let st = self.season_states[idx];
            let op = self.leaf_optics[idx];
            let set = &mut self.scene.instance_sets[self.crown_sets[idx]];
            if !sp.evergreen && st.leaf_fraction < BARE_BRANCH_THRESHOLD {
                set.mesh = self.bare_branch_lod0;
                set.lods = vec![LodLevel {
                    mesh: self.bare_branch_lod1,
                    below_pixels: 24.0,
                }];
                set.impostor = None;
                set.material = Material::textured(Maps::NONE, 0.88, 0.0).with_tint(sp.bark_color);
            } else {
                set.mesh = self.species_lod0[idx];
                set.lods = vec![LodLevel {
                    mesh: self.species_lod1[idx],
                    below_pixels: 34.0,
                }];
                set.impostor = self.species_impostors[idx];
                set.material = Material::textured(self.foliage_maps, 0.86, 0.0)
                    .with_tint(op.reflectance_rgb)
                    .with_transmission_diffuse(op.transmission_diffuse.clamp(0.18, 0.65));
            }
        }
        self.apply_sun();
        self.instances_dirty = true;
        Ok(())
    }

    /// Updates sun hour UTC (`5.0..=21.0`) and refreshes lighting and sky.
    pub fn set_sun_hour(&mut self, hour_utc: f64) -> Result<(), PlantError> {
        if !(hour_utc.is_finite() && (5.0..=21.0).contains(&hour_utc)) {
            return Err(PlantError::InvalidParameter(
                "sun hour must be in 5.0..=21.0",
            ));
        }
        self.sun_hour = hour_utc;
        self.apply_sun();
        Ok(())
    }

    /// Configures sun direction, sky IBL, cascaded sun shadows, froxel haze,
    /// and [`Look::realistic`] on the forest scene.
    pub fn apply_sun(&mut self) {
        let (raw_dir, raw_elev, _) = compute_sun(self.day_of_year, self.sun_hour);
        let elev_deg = raw_elev.clamp(16.0, 62.0);
        let elev_rad = elev_deg.to_radians();
        let horiz = Vec3::new(raw_dir.x, 0.0, raw_dir.z)
            .normalize()
            .unwrap_or(Vec3::new(-0.75, 0.0, 0.66));
        let (se, ce) = float::sin_cos(elev_rad);
        let sun_dir = Vec3::new(horiz.x * ce, se, horiz.z * ce)
            .normalize()
            .unwrap_or(Vec3::new(-0.6, 0.5, 0.6));

        apply_lighting_and_sky(&mut self.scene, sun_dir, elev_deg, 3.0);

        if self.day_of_year >= 330.0 || self.day_of_year <= 75.0 {
            self.scene.clear = [0.66, 0.73, 0.80, 1.0];
        }

        let mut fog = Medium::fog(0.012);
        fog.density = 0.18;
        fog.g = 0.66;
        fog.far = 115.0;
        fog.volumes.push(simbiguity_render::media::DensityVolume {
            min: Vec3::new(0.0, 0.0, 0.0),
            max: Vec3::new(self.extent[0], 30.0, self.extent[1]),
            density: 0.82,
        });
        self.scene.medium = fog;

        Look::realistic().apply_to_scene(&mut self.scene);
        // Only the primary sun casts cascaded shadows so sunflecks and froxel
        // shafts stay crisp and within real-time frame pacing.
        self.scene.shadows = vec![Shadow {
            light: 0,
            size: SUN_ANGULAR_RADIUS,
        }];
        self.scene.ev100 = 13.7;

        let cx = self.extent[0] * 0.5;
        let cz = self.extent[1] * 0.5;
        let sun_pos = Vec3::new(cx, 0.0, cz) + sun_dir * 145.0;
        self.scene.node_mut(self.sun_node).transform = Mat4::translation(sun_pos);
    }

    /// Decodes [`Forest::pack_instances`] and [`Forest::fallen_trees`] into
    /// per-species crown instances, shared trunk instances, and fallen logs.
    pub fn sync_instances(&mut self, forest: &Forest) {
        forest.pack_instances(&mut self.pack_scratch);
        for &set_idx in &self.crown_sets {
            self.scene.instance_sets[set_idx].transforms.clear();
        }
        self.scene.instance_sets[self.trunk_set].transforms.clear();

        let trees = forest.trees();
        let count = (self.pack_scratch.len() / FOREST_INSTANCE_STRIDE).min(trees.len());
        self.scene.instance_sets[self.trunk_set]
            .transforms
            .reserve(count);

        for (ti, tree) in trees.iter().enumerate().take(count) {
            let base = ti * FOREST_INSTANCE_STRIDE;
            let x = f64::from(self.pack_scratch[base]);
            let z = f64::from(self.pack_scratch[base + 1]);
            let height_m = f64::from(self.pack_scratch[base + 3]).max(0.2);
            let crown_base_m = f64::from(self.pack_scratch[base + 5]).clamp(0.0, height_m - 0.05);
            let sp_idx = ((self.pack_scratch[base + 6] + 0.5) as usize).min(SPECIES_COUNT - 1);
            let light = f64::from(self.pack_scratch[base + 7]).clamp(0.0, 1.0);
            let id = (self.pack_scratch[base + 9] + 0.5) as u32;

            let sp = SpeciesKind::ALL[sp_idx].species();
            let st = self.season_states[sp_idx];
            let is_bare = !sp.evergreen && st.leaf_fraction < BARE_BRANCH_THRESHOLD;

            let crown_h = (height_m - crown_base_m).max(0.05);
            let seasonal_scale = if sp.evergreen || is_bare || st.leaf_fraction >= 0.99 {
                1.0
            } else {
                0.58 + 0.42 * st.leaf_fraction
            };
            let yaw = hash_unit(id.wrapping_mul(2654435761)) * core::f64::consts::TAU;
            let rot = Quat::from_axis_angle(Vec3::Y, yaw);

            // Suppressed trees under deep shade / stress tint sparser & yellower.
            let stress = (f64::from(tree.stress_years) / 6.0).clamp(0.0, 1.0);
            let shade = (1.0 - light).clamp(0.0, 1.0);
            let jitter = (hash_unit(id.wrapping_mul(2246822519) ^ 0x517C_C1B7) - 0.5) * 0.14;
            let crown_tint = if is_bare {
                let v = (0.94 + jitter * 0.5) as f32;
                [v, v, v, 1.0]
            } else {
                let r = (1.0 + jitter + 0.12 * stress).clamp(0.70, 1.25) as f32;
                let g = (1.0 + jitter - 0.10 * stress - 0.06 * shade).clamp(0.65, 1.20) as f32;
                let b = (1.0 + jitter * 0.6 - 0.18 * stress).clamp(0.60, 1.15) as f32;
                [r, g, b, 1.0]
            };

            self.scene.instance_sets[self.crown_sets[sp_idx]]
                .transforms
                .push(InstanceTransform {
                    translation: Vec3::new(x, crown_base_m, z),
                    rotation: rot,
                    scale: crown_h * seasonal_scale,
                    tint: crown_tint,
                });

            let trunk_h = if is_bare {
                (height_m * 0.72).max(0.4)
            } else {
                (crown_base_m + crown_h * 0.35).max(0.4)
            };
            let bark = sp.bark_color;
            self.scene.instance_sets[self.trunk_set]
                .transforms
                .push(InstanceTransform {
                    translation: Vec3::new(x, 0.0, z),
                    rotation: rot,
                    scale: trunk_h,
                    tint: [bark[0], bark[1], bark[2], 1.0],
                });
        }

        sync_fallen_logs(&mut self.scene, self.fallen_set, forest);
    }

    /// Uploads [`Forest::floor_light_grid`] into the forest floor's linear AO/light
    /// texture (`floor_light_tex`, exact Beer–Lambert `I / I₀` in the R channel)
    /// and seasonally tinted moss/litter albedo texture (`floor_albedo_tex`).
    pub fn sync_floor(&mut self, forest: &Forest) {
        let (w, h, light_px, albedo_px) = bake_floor_textures(forest, self.day_of_year);
        if let Some(tex) = self.scene.textures.get_mut(self.floor_light_tex.0 as usize) {
            tex.width = w;
            tex.height = h;
            tex.pixels = light_px;
            tex.srgb = false;
        }
        if let Some(tex) = self
            .scene
            .textures
            .get_mut(self.floor_albedo_tex.0 as usize)
        {
            tex.width = w;
            tex.height = h;
            tex.pixels = albedo_px;
            tex.srgb = true;
        }
        self.texture_version = self.texture_version.wrapping_add(1);
    }

    /// Ray-picks the forest floor plane (`y = 0`) through normalised device
    /// coordinates `(ndc_x, ndc_y) ∈ [-1, 1]²`. Returns `Some([x, z])` inside
    /// the stand footprint or `None` on miss.
    pub fn pick(&self, ndc_x: f64, ndc_y: f64) -> Option<[f64; 2]> {
        if !ndc_x.is_finite() || !ndc_y.is_finite() {
            return None;
        }
        let w = f64::from(self.last_viewport.0.max(1));
        let h = f64::from(self.last_viewport.1.max(1));
        let px = (ndc_x + 1.0) * 0.5 * w;
        let py = (1.0 - ndc_y) * 0.5 * h;
        let ray = self.camera.ray(px, py, w, h);
        if ray.dir.y.abs() <= 1e-6 {
            return None;
        }
        let t = -ray.origin.y / ray.dir.y;
        if t <= 0.0 || !t.is_finite() {
            return None;
        }
        let hit = ray.origin + ray.dir * t;
        if hit.x >= -2.0
            && hit.x <= self.extent[0] + 2.0
            && hit.z >= -2.0
            && hit.z <= self.extent[1] + 2.0
        {
            Some([
                hit.x.clamp(0.0, self.extent[0]),
                hit.z.clamp(0.0, self.extent[1]),
            ])
        } else {
            None
        }
    }

    /// Synchronises dirty forest data and encodes one 3D frame into the command
    /// buffer, returning the number of `u32` words encoded.
    pub fn encode(&mut self, forest: &Forest, width: u32, height: u32) -> usize {
        if self.instances_dirty {
            self.sync_instances(forest);
            self.sync_floor(forest);
            self.instances_dirty = false;
        }
        let w = width.max(1);
        let h = height.max(1);
        self.last_viewport = (w, h);
        encode_frame(
            &self.scene,
            &self.camera,
            w,
            h,
            &mut self.frame_buf,
            &mut self.cmd_buf,
        );
        self.cmd_buf.words().len()
    }
}
