//! Photorealistic 3D forest stand scene builder for [`crate::forest::ForestView`].
//!
//! Renders living trees from [`simbiguity_plants::Forest`] as instanced woody
//! branch skeletons paired with alpha-tested leaf-card crowns (LOD + octahedral
//! impostors, dappled cutout sun shadows, backlit glow, seasonal mosaic), trunks,
//! fallen logs, shadowed understory grass, hillside terrain, haze shafts, and motes.

use std::string::String;
use std::vec;
use std::vec::Vec;

use simbiguity_math::{Mat4, Vec3};
use simbiguity_plants::{
    forest::{species_index, SPECIES_COUNT},
    model_leaf_optics, seasonal_pigments, Forest, LeafOptics, PlantError, SeasonState, SpeciesKind,
};
use simbiguity_render::{
    catalog_material::format_texture_bindings_json, encode_frame, CommandBuffer, FrameBuf,
    Impostor, LodLevel, Maps, Material, Mesh, MeshId, Motes, NodeId, OrbitCamera, Scene, Texture,
    TextureId,
};

use crate::forest::ForestPreset;
use crate::forest_assets::{
    bark_material, default_forest_camera, foliage_material, register_crown_assets,
    register_instance_sets,
};
use crate::forest_grass::{build_forest_grass_layer, init_grass_wind_bend};
use crate::forest_sync::{
    apply_forest_sun, forest_outdoor_sky_ibl, pick_forest_floor, sync_stand_instances,
};
use crate::forest_terrain::{build_forest_floor_grid, build_surround_grid, hillside_height};
use crate::forest_textures::bake_floor_textures;
use crate::meshes::build_sun_marker_mesh;

/// Default summer day of year (`185` = early July).
pub const DEFAULT_FOREST_DOY: f64 = 185.0;
/// Default warm summer air temperature (°C).
pub const DEFAULT_FOREST_TEMP_C: f64 = 22.0;
/// Default afternoon golden-hour UTC sun hour (`16.3`).
pub const DEFAULT_FOREST_SUN_HOUR: f64 = 16.3;
/// Minimum `leaf_fraction` below which deciduous species switch to bare winter branches.
pub const BARE_BRANCH_THRESHOLD: f64 = 0.05;

/// Complete 3D forest stand scene, camera, seasonal phenology state, understory
/// grass field, and reusable frame/command buffers.
pub struct ForestScene {
    /// Underlying `simbiguity-render` scene graph.
    pub scene: Scene,
    /// Interactive orbit camera framing the stand.
    pub camera: OrbitCamera,
    extent: [f64; 2],
    hillside: bool,
    day_of_year: f64,
    temperature_c: f64,
    sun_hour: f64,
    season_states: [SeasonState; SPECIES_COUNT],
    leaf_optics: [LeafOptics; SPECIES_COUNT],
    crown_sets: [usize; SPECIES_COUNT],
    branch_sets: [usize; SPECIES_COUNT],
    trunk_set: usize,
    fallen_set: usize,
    species_lod0: [MeshId; SPECIES_COUNT],
    species_lod1: [MeshId; SPECIES_COUNT],
    species_impostors: [Option<Impostor>; SPECIES_COUNT],
    bare_branch_lod0: MeshId,
    bare_branch_lod1: MeshId,
    broadleaf_maps: Maps,
    conifer_maps: Maps,
    bark_maps: Maps,
    floor_mesh: MeshId,
    surround_mesh: MeshId,
    grass_mesh: MeshId,
    floor_albedo_tex: TextureId,
    floor_light_tex: TextureId,
    surround_node: NodeId,
    sun_node: NodeId,
    grass_grid: (u32, u32),
    grass_bend_texels: Vec<u32>,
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
        scene.sky_ibl = Some(forest_outdoor_sky_ibl(10_000.0));
        simbiguity_render::Look::realistic().apply_to_scene(&mut scene);
        scene.ev100 = 13.4;

        let floor_mesh = scene.add_mesh(build_forest_floor_grid(extent[0], extent[1], 32, false));
        let surround_mesh = scene.add_mesh(build_surround_grid(extent[0], extent[1], 260.0, false));
        let grass_mesh = scene.add_mesh(simbiguity_render::meadow::build_blade_clump_mesh(5, 3));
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
        let surround_node = scene.add_node(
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
        let (crown_sets, branch_sets, trunk_set, fallen_set) =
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

        let grass_grid = (16u32, 16u32);
        let grass_bend_texels = init_grass_wind_bend(extent, grass_grid);

        let mut fs = Self {
            scene,
            camera: default_forest_camera(extent, preset),
            extent,
            hillside: false,
            day_of_year: DEFAULT_FOREST_DOY,
            temperature_c: DEFAULT_FOREST_TEMP_C,
            sun_hour: DEFAULT_FOREST_SUN_HOUR,
            season_states: [default_season; SPECIES_COUNT],
            leaf_optics: [default_optics; SPECIES_COUNT],
            crown_sets,
            branch_sets,
            trunk_set,
            fallen_set,
            species_lod0: assets.species_lod0,
            species_lod1: assets.species_lod1,
            species_impostors: assets.species_impostors,
            bare_branch_lod0: assets.bare_branch_lod0,
            bare_branch_lod1: assets.bare_branch_lod1,
            broadleaf_maps: assets.broadleaf_maps,
            conifer_maps: assets.conifer_maps,
            bark_maps: assets.bark_maps,
            floor_mesh,
            surround_mesh,
            grass_mesh,
            floor_albedo_tex,
            floor_light_tex,
            surround_node,
            sun_node,
            grass_grid,
            grass_bend_texels,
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
        fs.sync_grass(forest);
        fs.instances_dirty = false;
        fs
    }

    /// Marks the instanced stand, grass, and floor light texture dirty so the
    /// next `encode` refreshes them from `Forest`.
    pub fn mark_dirty(&mut self) {
        self.instances_dirty = true;
    }

    /// Toggles rolling hillside terrain elevation for the forest floor, trees,
    /// fallen logs, and understory grass.
    pub fn set_hillside(&mut self, enabled: bool) {
        if self.hillside == enabled {
            return;
        }
        self.hillside = enabled;
        self.scene.meshes[self.floor_mesh.0 as usize] =
            build_forest_floor_grid(self.extent[0], self.extent[1], 32, enabled);
        self.scene.meshes[self.surround_mesh.0 as usize] =
            build_surround_grid(self.extent[0], self.extent[1], 260.0, enabled);
        self.mesh_version = self.mesh_version.wrapping_add(1);
        self.instances_dirty = true;
    }

    /// Returns whether hillside topography is active.
    pub fn hillside(&self) -> bool {
        self.hillside
    }

    /// Ground elevation (metres) at world `(x, z)`.
    pub fn terrain_y(&self, x: f64, z: f64) -> f64 {
        if self.hillside {
            hillside_height(x, z, self.extent)
        } else {
            0.0
        }
    }

    /// Serialises progressive CC0 `.sbtex` texture bindings as compact JSON.
    pub fn texture_bindings_json(&self) -> String {
        format_texture_bindings_json(&self.scene.texture_bindings)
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
            let is_conifer = kind == SpeciesKind::Pine;
            let set = &mut self.scene.instance_sets[self.crown_sets[idx]];
            if !sp.evergreen && st.leaf_fraction < BARE_BRANCH_THRESHOLD {
                set.mesh = self.bare_branch_lod0;
                set.lods = vec![LodLevel {
                    mesh: self.bare_branch_lod1,
                    below_pixels: 24.0,
                }];
                set.impostor = None;
                set.material = bark_material(self.bark_maps);
            } else {
                set.mesh = self.species_lod0[idx];
                set.lods = vec![LodLevel {
                    mesh: self.species_lod1[idx],
                    below_pixels: 36.0,
                }];
                set.impostor = self.species_impostors[idx];
                let maps = if is_conifer {
                    self.conifer_maps
                } else {
                    self.broadleaf_maps
                };
                set.material = foliage_material(maps, op, is_conifer);
            }
        }
        let surround_tint = if !(75.0..=330.0).contains(&day_of_year) {
            [0.28, 0.27, 0.23]
        } else if (245.0..=330.0).contains(&day_of_year) {
            [0.24, 0.19, 0.09]
        } else {
            [0.14, 0.20, 0.09]
        };
        self.scene.node_mut(self.surround_node).material =
            Material::textured(Maps::NONE, 0.94, 0.0).with_tint(surround_tint);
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
    /// and [`simbiguity_render::Look::realistic`] on the forest scene.
    pub fn apply_sun(&mut self) {
        apply_forest_sun(
            &mut self.scene,
            self.sun_node,
            self.extent,
            self.hillside,
            self.day_of_year,
            self.sun_hour,
        );
    }

    /// Decodes [`Forest::pack_instances`] and [`Forest::fallen_trees`] into
    /// per-species leaf-card crown instances, woody crown branch skeletons,
    /// shared trunk instances, and fallen logs.
    pub fn sync_instances(&mut self, forest: &Forest) {
        sync_stand_instances(
            &mut self.scene,
            forest,
            &mut self.pack_scratch,
            &self.crown_sets,
            &self.branch_sets,
            self.trunk_set,
            self.fallen_set,
            &self.season_states,
            self.extent,
            self.hillside,
            self.day_of_year,
        );
    }

    /// Populates instanced wind-bent forest-floor & sunlit-meadow grass on
    /// `self.scene.grass`, shaded and shadowed by the same sky, clouds, and
    /// cascaded sun shadow maps as the trees.
    pub fn sync_grass(&mut self, forest: &Forest) {
        self.scene.grass = Some(build_forest_grass_layer(
            forest,
            self.grass_mesh,
            self.extent,
            self.hillside,
            self.day_of_year,
            self.grass_grid,
            &self.grass_bend_texels,
        ));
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

    /// Ray-picks the forest floor (`y = 0` or hillside elevation) through
    /// normalised device coordinates `(ndc_x, ndc_y) ∈ [-1, 1]²`.
    pub fn pick(&self, ndc_x: f64, ndc_y: f64) -> Option<[f64; 2]> {
        pick_forest_floor(
            &self.camera,
            self.last_viewport,
            self.extent,
            self.hillside,
            ndc_x,
            ndc_y,
        )
    }

    /// Synchronises dirty forest data and encodes one 3D frame into the command
    /// buffer, returning the number of `u32` words encoded.
    pub fn encode(&mut self, forest: &Forest, width: u32, height: u32) -> usize {
        if self.instances_dirty {
            self.sync_instances(forest);
            self.sync_floor(forest);
            self.sync_grass(forest);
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
