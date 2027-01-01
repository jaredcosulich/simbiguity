//! 3D PBR volcanic lava flow showcase composing `simbiguity-lava`,
//! `simbiguity-colour`, and `simbiguity-render`.

use std::string::String;

use simbiguity_core::{Seconds, Simulation};
use simbiguity_lava::{LavaError, LavaFlow, LavaKind};
use simbiguity_math::Mat4;
use simbiguity_render::{
    attach_layered_ground, encode_frame, ClipmapConfig, CommandBuffer, FrameBuf, Look, Maps,
    Material, MeshId, OrbitCamera, Scene, TextureId,
};

use crate::blackbody::BlackbodyLut;
use crate::geometry::{build_glow_mesh_into, GlowMeshScratch};
use crate::ground::LavaGroundHeightfield;
use crate::presets::{
    apply_volcanic_lighting, build_preset_flows, preset_camera, update_volcanic_point_light,
    SceneKind,
};
use crate::readouts::{build_rheology_curves_json, format_readouts};
use crate::textures::{bake_lava_textures, bake_lava_textures_dirty, create_surface_texture};
use crate::visual_cache::VisualInputCache;

/// Initializes the 3D scene resources (layered clipmap, dynamic textures,
/// incandescent glow mesh, and volcanic dusk lighting) for a lava preset.
fn init_lava_scene(
    primary: &LavaFlow,
    secondary: Option<&LavaFlow>,
    lut: &BlackbodyLut,
) -> (Scene, TextureId, TextureId, MeshId, GlowMeshScratch) {
    let (mut scene, terrain_tex, glow_tex, glow_mesh, glow_scratch) =
        init_lava_scene_base(primary, secondary, lut);
    let hf = LavaGroundHeightfield { primary, secondary };
    if let Some(t) = scene.terrain.as_mut() {
        t.clipmap.update_layered(0.0, 0.0, &hf);
    }
    bake_lava_textures(&mut scene, terrain_tex, glow_tex, primary, secondary, lut);
    apply_volcanic_lighting(&mut scene, primary, secondary);
    (scene, terrain_tex, glow_tex, glow_mesh, glow_scratch)
}

/// Initializes the 3D scene resources before clipmap sampling, texture baking,
/// and lighting (shared with legacy-boot parity tests).
pub(crate) fn init_lava_scene_base(
    primary: &LavaFlow,
    secondary: Option<&LavaFlow>,
    lut: &BlackbodyLut,
) -> (Scene, TextureId, TextureId, MeshId, GlowMeshScratch) {
    let mut scene = Scene::new();
    Look::realistic().apply_to_scene(&mut scene);

    // Register 4x2 terrain material atlas on texture IDs 0, 1, 2 first so
    // JS `streamTerrainScannedAtlas` can upgrade them in place.
    let clip_cfg = ClipmapConfig {
        grid_size: 32,
        levels: 5,
        base_spacing: 0.48,
        min_height: -4.0,
        max_height: 16.0,
    };
    attach_layered_ground(&mut scene, clip_cfg, 240.0, 0.88, 64, 128, 701);

    let terrain_tex = create_surface_texture(&mut scene);
    let glow_tex = create_surface_texture(&mut scene);

    let mut glow_scratch = GlowMeshScratch::new();
    let mut initial_glow = simbiguity_render::Mesh::default();
    build_glow_mesh_into(
        &mut initial_glow,
        &mut glow_scratch,
        true,
        primary,
        secondary,
        lut,
    );
    let glow_mesh = scene.add_mesh(initial_glow);
    scene.dynamic_meshes.push(glow_mesh);

    let glow_maps = Maps {
        albedo: Some(glow_tex),
        ..Maps::NONE
    };
    let glow_mat = Material::textured(glow_maps, 0.94, 0.0).with_emissive(3.8);
    scene.add_node(glow_mesh, Mat4::IDENTITY, glow_mat);

    (scene, terrain_tex, glow_tex, glow_mesh, glow_scratch)
}

/// Switches primary magma composition (`0 = basalt`, `1 = andesite`) and
/// refreshes the primary vent if currently open.
fn apply_lava_kind(
    kind: SceneKind,
    lava_code: u32,
    vent_open: bool,
    effusion_rate: f64,
    primary: &mut LavaFlow,
) -> Result<f64, LavaError> {
    let magma = match lava_code {
        0 => LavaKind::Basalt,
        1 => LavaKind::Andesite,
        _ => {
            return Err(LavaError::InvalidParameter {
                name: "lava_code",
                value: lava_code as f64,
            })
        }
    };
    primary.set_lava_kind(magma)?;
    let eruption_temp = magma.params().eruption_temp;
    if vent_open {
        let (vx, vz) = kind.primary_vent();
        primary.set_vent(vx, vz, effusion_rate, eruption_temp)?;
    }
    Ok(eruption_temp)
}

/// Applies vent parameters (or clears vents when `rate == 0`) to primary and
/// optional secondary lava flows.
fn apply_vents(
    kind: SceneKind,
    rate: f64,
    temp: f64,
    primary: &mut LavaFlow,
    secondary: Option<&mut LavaFlow>,
) -> Result<(), LavaError> {
    if rate > 0.0 {
        let (vx, vz) = kind.primary_vent();
        primary.set_vent(vx, vz, rate, temp)?;
        if let Some(sec) = secondary {
            let (vx2, vz2) = kind.secondary_vent();
            let sec_temp = (temp - 167.0).max(1150.0);
            sec.set_vent(vx2, vz2, rate, sec_temp)?;
        }
    } else {
        primary.clear_vents();
        if let Some(sec) = secondary {
            sec.clear_vents();
        }
    }
    Ok(())
}

/// Advances only the underlying lava simulation(s) by `dt_s` simulated
/// seconds in 5-second chunks. Returns `true` if time advanced.
fn step_flow_chunks(dt_s: f64, primary: &mut LavaFlow, secondary: Option<&mut LavaFlow>) -> bool {
    if !dt_s.is_finite() || dt_s <= 0.0 {
        return false;
    }
    let mut rem = dt_s;
    let mut sec = secondary;
    while rem > 1.0e-9 {
        let chunk = rem.min(5.0);
        primary.step(Seconds(chunk));
        if let Some(s) = sec.as_deref_mut() {
            s.step(Seconds(chunk));
        }
        rem -= chunk;
    }
    true
}

/// Applies a computed [`VisualDiff`] to the clipmap, glow mesh, textures, and
/// dynamic point light, returning `(mesh_changed, tex_changed)`.
#[allow(clippy::too_many_arguments)]
fn apply_visual_diff(
    scene: &mut Scene,
    terrain_tex: TextureId,
    glow_tex: TextureId,
    glow_mesh: MeshId,
    glow_scratch: &mut GlowMeshScratch,
    visual_cache: &mut VisualInputCache,
    primary: &LavaFlow,
    secondary: Option<&LavaFlow>,
    lut: &BlackbodyLut,
) -> (bool, bool) {
    let diff = visual_cache.diff_and_update(primary, secondary);

    if diff.thickness_changed {
        let (r_min_x, r_min_z, r_max_x, r_max_z) = diff.render_dirty_rect();
        let hf = LavaGroundHeightfield { primary, secondary };
        if let Some(t) = scene.terrain.as_mut() {
            t.clipmap
                .update_layered_region(r_min_x, r_min_z, r_max_x, r_max_z, &hf);
        }
    }

    let mut mesh_changed = false;
    if diff.tex_changed && diff.glow_hot_active {
        if let Some(slot) = scene.meshes.get_mut(glow_mesh.0 as usize) {
            mesh_changed = build_glow_mesh_into(
                slot,
                glow_scratch,
                diff.thickness_changed,
                primary,
                secondary,
                lut,
            );
        }
    }

    let tex_changed = if diff.tex_changed {
        bake_lava_textures_dirty(
            scene,
            terrain_tex,
            glow_tex,
            primary,
            secondary,
            lut,
            visual_cache.dirty_cells(),
            diff.t_bounds,
        )
    } else {
        false
    };

    if diff.tex_changed && diff.light_hot_active {
        update_volcanic_point_light(scene, primary, secondary);
    }

    (mesh_changed, tex_changed)
}

/// Deterministic 64-bit FNV-1a fingerprint over thickness and temperature
/// fields for bit-exact native-vs-WASM verification.
fn flow_fingerprint(primary: &LavaFlow, secondary: Option<&LavaFlow>) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    let mix = |h: &mut u64, bits: u64| {
        *h ^= bits;
        *h = h.wrapping_mul(0x0000_0100_0000_01b3);
    };
    let st = primary.state();
    mix(&mut hash, st.time().to_bits());
    for &h in st.thickness() {
        mix(&mut hash, h.to_bits());
    }
    for &t in st.temperature() {
        mix(&mut hash, t.to_bits());
    }
    if let Some(sec) = secondary {
        for &h in sec.state().thickness() {
            mix(&mut hash, h.to_bits());
        }
    }
    hash
}

/// Running 3D volcanic lava flow showcase scene.
pub struct LavaView {
    /// Active scenario preset.
    pub kind: SceneKind,
    /// Active magma preset code (`0 = basalt`, `1 = andesite`).
    pub lava_code: u32,
    /// Configured vent effusion rate in m³/s.
    pub effusion_rate: f64,
    /// Configured eruption temperature in Kelvin.
    pub eruption_temp: f64,
    /// Whether the vent is currently open.
    pub vent_open: bool,
    /// Primary lava flow simulation.
    pub primary: LavaFlow,
    /// Optional secondary (andesite) simulation for side-by-side comparison.
    pub secondary: Option<LavaFlow>,
    /// Precomputed `simbiguity-colour` black-body RGB table.
    pub(crate) lut: BlackbodyLut,
    /// 3D PBR scene.
    pub scene: Scene,
    /// Orbitable camera.
    pub camera: OrbitCamera,
    pub(crate) terrain_tex: TextureId,
    pub(crate) glow_tex: TextureId,
    pub(crate) glow_mesh: MeshId,
    pub(crate) mesh_version: u32,
    pub(crate) texture_version: u32,
    pub(crate) glow_scratch: GlowMeshScratch,
    pub(crate) visual_cache: VisualInputCache,
    rheology_curves_json: String,
    pub(crate) buf: FrameBuf,
    out: CommandBuffer,
    text: String,
}

impl LavaView {
    /// Constructs one of the three lava presets and warms it into a readable
    /// initial state.
    pub fn new(kind: SceneKind) -> Result<Self, LavaError> {
        let (primary, secondary) = build_preset_flows(kind)?;
        Ok(Self::from_flows(kind, primary, secondary))
    }

    /// Assembles a [`LavaView`] from pre-warmed primary/secondary flows.
    pub(crate) fn from_flows(
        kind: SceneKind,
        primary: LavaFlow,
        secondary: Option<LavaFlow>,
    ) -> Self {
        let lut = BlackbodyLut::new();
        let (scene, terrain_tex, glow_tex, glow_mesh, glow_scratch) =
            init_lava_scene(&primary, secondary.as_ref(), &lut);
        Self::assemble(
            kind,
            primary,
            secondary,
            lut,
            scene,
            terrain_tex,
            glow_tex,
            glow_mesh,
            glow_scratch,
        )
    }

    /// Assembles a [`LavaView`] from already-initialized scene resources.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn assemble(
        kind: SceneKind,
        primary: LavaFlow,
        secondary: Option<LavaFlow>,
        lut: BlackbodyLut,
        scene: Scene,
        terrain_tex: TextureId,
        glow_tex: TextureId,
        glow_mesh: MeshId,
        glow_scratch: GlowMeshScratch,
    ) -> Self {
        let lava_code = kind.default_lava_code();
        let effusion_rate = kind.default_effusion();
        let eruption_temp = kind.default_temp();
        let vent_open = effusion_rate > 0.0;
        let visual_cache = VisualInputCache::capture(&primary, secondary.as_ref());

        let mut view = Self {
            kind,
            lava_code,
            effusion_rate,
            eruption_temp,
            vent_open,
            primary,
            secondary,
            lut,
            scene,
            camera: preset_camera(kind),
            terrain_tex,
            glow_tex,
            glow_mesh,
            mesh_version: 1,
            texture_version: 1,
            glow_scratch,
            visual_cache,
            rheology_curves_json: build_rheology_curves_json(),
            buf: FrameBuf::new(),
            out: CommandBuffer::new(),
            text: String::new(),
        };
        view.refresh_readouts();
        view
    }

    /// Advances only the underlying lava simulation(s) by `dt_s` simulated
    /// seconds in chunks without refreshing visuals.
    pub(crate) fn step_flows(&mut self, dt_s: f64) -> bool {
        step_flow_chunks(dt_s, &mut self.primary, self.secondary.as_mut())
    }

    /// Advances the lava simulation(s) by `dt_s` simulated seconds in chunks
    /// and incrementally updates only the visual artifacts whose flow inputs
    /// changed.
    pub fn advance_seconds(&mut self, dt_s: f64) {
        if !self.step_flows(dt_s) {
            return;
        }
        self.sync_visuals();
    }

    /// Updates vent effusion rate (m³/s) and eruption temperature (K).
    pub fn set_vent_params(&mut self, effusion_rate: f64, temp_k: f64) -> Result<(), LavaError> {
        self.effusion_rate = effusion_rate.clamp(0.0, 60.0);
        self.eruption_temp = temp_k.clamp(1100.0, 1500.0);
        self.vent_open = self.effusion_rate > 0.0;
        apply_vents(
            self.kind,
            self.effusion_rate,
            self.eruption_temp,
            &mut self.primary,
            self.secondary.as_mut(),
        )?;
        self.refresh_readouts();
        Ok(())
    }

    /// Switches primary magma composition (`0 = basalt`, `1 = andesite`).
    pub fn set_lava_kind(&mut self, lava_code: u32) -> Result<(), LavaError> {
        let temp = apply_lava_kind(
            self.kind,
            lava_code,
            self.vent_open,
            self.effusion_rate,
            &mut self.primary,
        )?;
        self.lava_code = lava_code;
        self.eruption_temp = temp;
        self.refresh_readouts();
        Ok(())
    }

    fn sync_visuals(&mut self) {
        let (mesh_changed, tex_changed) = apply_visual_diff(
            &mut self.scene,
            self.terrain_tex,
            self.glow_tex,
            self.glow_mesh,
            &mut self.glow_scratch,
            &mut self.visual_cache,
            &self.primary,
            self.secondary.as_ref(),
            &self.lut,
        );
        if mesh_changed {
            self.mesh_version = self.mesh_version.wrapping_add(1);
        }
        if tex_changed {
            self.texture_version = self.texture_version.wrapping_add(1);
        }
        self.refresh_readouts();
    }

    /// Current dynamic mesh version counter.
    pub const fn mesh_version(&self) -> u32 {
        self.mesh_version
    }

    /// Current dynamic texture version counter.
    pub const fn texture_version(&self) -> u32 {
        self.texture_version
    }

    /// Encodes a 3D frame into the command buffer and returns its word count.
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

    /// Pointer to the encoded command words.
    pub fn commands_ptr(&self) -> *const u32 {
        self.out.words().as_ptr()
    }

    /// Recomputes and returns the byte length of the JSON readout payload.
    pub fn refresh_readouts(&mut self) -> usize {
        format_readouts(
            &mut self.text,
            self.kind,
            self.lava_code,
            self.effusion_rate,
            self.eruption_temp,
            self.vent_open,
            &self.primary,
            self.secondary.as_ref(),
            &self.rheology_curves_json,
        );
        self.text.len()
    }

    /// Pointer to the UTF-8 JSON readout buffer.
    pub fn text_ptr(&self) -> *const u8 {
        self.text.as_ptr()
    }

    /// Deterministic 64-bit FNV-1a fingerprint over thickness and temperature
    /// fields for bit-exact native-vs-WASM verification.
    pub fn fingerprint(&self) -> u64 {
        flow_fingerprint(&self.primary, self.secondary.as_ref())
    }
}
