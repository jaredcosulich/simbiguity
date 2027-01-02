//! 3D PBR alpine glacier showcase composing `simbiguity-glaciers`,
//! `simbiguity-terrain::Heightfield`, and `simbiguity-render`.

use std::string::String;
use std::vec::Vec;

use simbiguity_glaciers::{Glacier, GlacierError};
use simbiguity_render::{
    attach_layered_ground, ClipmapConfig, Look, OrbitCamera, Scene, SceneWriter, TextureId,
    WireCamera, WireError,
};
use simbiguity_terrain::Heightfield;

use crate::ground::GlacierGroundHeightfield;
use crate::lighting::{apply_alpine_lighting, preset_camera};
use crate::presets::{
    build_preset_glacier, has_bed_carving, record_terminus, PresetGlacier, SceneKind,
    TerminusRecord,
};
#[cfg(test)]
use crate::presets::{spin_up_preset_glacier, spin_up_preset_glacier_legacy};
use crate::readouts::format_readouts;
use crate::textures::{bake_glacier_texture, create_surface_texture};
use crate::valley::apply_carving_step;

/// Updates the layered clipmap terrain in `scene` from the glacier heightfield.
fn update_ground_clipmap(
    scene: &mut Scene,
    kind: SceneKind,
    glacier: &Glacier,
    initial_bed: &[f64],
    history: &[TerminusRecord],
    hide_ice: bool,
    invalidate: bool,
) {
    let hf = GlacierGroundHeightfield {
        glacier,
        initial_bed,
        history,
        kind,
        hide_ice,
        has_carving: has_bed_carving(glacier.bed(), initial_bed),
    };
    if let Some(t) = scene.terrain.as_mut() {
        if invalidate {
            t.clipmap.invalidate();
        }
        t.clipmap.update_layered(0.0, 0.0, &hf);
    }
}

/// Running 3D alpine glacier showcase scene.
pub struct GlacierView {
    /// Active scenario preset (`Grow`, `Retreat`, or `Carve`).
    pub kind: SceneKind,
    /// Shallow-ice glacier simulation.
    pub glacier: Glacier,
    /// Underlying mountain valley heightfield (`simbiguity-terrain`).
    pub heightfield: Heightfield,
    /// Uncarved initial bedrock elevation snapshot (for V-vs-U comparison).
    pub initial_bed: Vec<f64>,
    /// Historical terminus snapshots (for warming-century retreat markers).
    pub history: Vec<TerminusRecord>,
    /// When `true`, hides the ice sheet to expose the freshly carved U-valley bed.
    pub hide_ice: bool,
    /// 3D PBR scene.
    pub scene: Scene,
    /// Orbitable camera.
    pub camera: OrbitCamera,
    surface_tex: TextureId,
    mesh_version: u32,
    last_wire_version: Option<u32>,
    writer: SceneWriter,
    wire: Vec<u8>,
    text: String,
}

impl GlacierView {
    fn from_preset(kind: SceneKind, preset: PresetGlacier) -> Self {
        let (glacier, heightfield, initial_bed, history) = preset;

        let mut scene = Scene::new();
        Look::realistic().apply_to_scene(&mut scene);

        // Register 4x2 terrain material atlas on texture IDs 0, 1, 2 first.
        let clip_cfg = ClipmapConfig {
            grid_size: 36,
            levels: 5,
            base_spacing: 0.46,
            min_height: -2.0,
            max_height: 16.0,
        };
        attach_layered_ground(&mut scene, clip_cfg, 260.0, 0.50, 64, 128, 706);

        let surface_tex = create_surface_texture(&mut scene);
        update_ground_clipmap(
            &mut scene,
            kind,
            &glacier,
            &initial_bed,
            &history,
            false,
            false,
        );

        bake_glacier_texture(
            &mut scene,
            surface_tex,
            kind,
            &glacier,
            &initial_bed,
            &history,
            false,
        );
        apply_alpine_lighting(&mut scene);

        let mut view = Self {
            kind,
            glacier,
            heightfield,
            initial_bed,
            history,
            hide_ice: false,
            scene,
            camera: preset_camera(kind),
            surface_tex,
            mesh_version: 1,
            last_wire_version: None,
            writer: SceneWriter::new(),
            wire: Vec::new(),
            text: String::new(),
        };
        view.refresh_readouts();
        view
    }

    /// Constructs one of the three glacier presets and warms it into a readable
    /// showcase state.
    pub fn new(kind: SceneKind) -> Result<Self, GlacierError> {
        Ok(Self::from_preset(kind, build_preset_glacier(kind)?))
    }

    /// Uncached constructor bypassing the `cfg(test)` preset memoisation so
    /// boot-cost benchmarks time a real production spin-up.
    #[cfg(test)]
    pub(crate) fn new_uncached(kind: SceneKind) -> Result<Self, GlacierError> {
        Ok(Self::from_preset(kind, spin_up_preset_glacier(kind)?))
    }

    /// Pre-optimization reference constructor using `spin_up_preset_glacier_legacy`
    /// for bit-exactness and same-run boot-cost ratio tests.
    #[cfg(test)]
    pub(crate) fn legacy_new(kind: SceneKind) -> Result<Self, GlacierError> {
        Ok(Self::from_preset(
            kind,
            spin_up_preset_glacier_legacy(kind)?,
        ))
    }

    /// Advances the glacier by `years` simulated Julian years (also carving the
    /// bedrock `Heightfield` in `Carve` mode and recording retreat milestones in
    /// `Retreat` mode).
    pub fn advance_years(&mut self, years: f64) {
        if !(years.is_finite() && years > 0.0) {
            return;
        }
        let step_chunk = 5.0_f64;
        let mut remaining = years.min(500.0);
        while remaining > 1e-6 {
            let chunk = remaining.min(step_chunk);
            self.glacier.step_years(chunk);
            if self.kind == SceneKind::Carve {
                apply_carving_step(&mut self.glacier, &mut self.heightfield, chunk, 280.0);
            }
            remaining -= chunk;
        }

        let yr = self.glacier.elapsed_years();
        let last_yr = self.history.last().map(|r| r.year).unwrap_or(-100.0);
        if self.kind == SceneKind::Retreat && yr - last_yr >= 19.5 {
            record_terminus(&mut self.history, &self.glacier, (yr - 140.0).max(0.0));
        }

        self.rebuild_visuals();
    }

    /// Updates baseline ELA (m), linear balance gradient (`yr⁻¹`), and climate
    /// warming offset (`°C`).
    pub fn set_climate_params(
        &mut self,
        ela_m: f64,
        gradient_per_year: f64,
        warming_c: f64,
    ) -> Result<(), GlacierError> {
        self.glacier.set_ela(ela_m)?;
        self.glacier.set_balance_gradient(gradient_per_year)?;
        self.glacier.set_climate(warming_c, 1.0)?;
        self.rebuild_visuals();
        Ok(())
    }

    /// Toggles visibility of the ice sheet (helpful to inspect the carved
    /// U-shaped bedrock trough).
    pub fn set_hide_ice(&mut self, hide: bool) {
        if self.hide_ice != hide {
            self.hide_ice = hide;
            self.rebuild_visuals();
        }
    }

    fn rebuild_visuals(&mut self) {
        update_ground_clipmap(
            &mut self.scene,
            self.kind,
            &self.glacier,
            &self.initial_bed,
            &self.history,
            self.hide_ice,
            true,
        );
        bake_glacier_texture(
            &mut self.scene,
            self.surface_tex,
            self.kind,
            &self.glacier,
            &self.initial_bed,
            &self.history,
            self.hide_ice,
        );
        self.mesh_version = self.mesh_version.wrapping_add(1).max(1);
        self.refresh_readouts();
    }

    fn refresh_readouts(&mut self) {
        format_readouts(
            self.kind,
            &self.glacier,
            &self.initial_bed,
            &self.history,
            self.hide_ice,
            &mut self.text,
        );
    }

    /// Serializes the current scene and camera into the internal scene-wire
    /// buffer, returning the byte length written for the shared frame module.
    pub fn write_wire(&mut self) -> Result<usize, WireError> {
        let unchanged = self.last_wire_version == Some(self.mesh_version);
        let len = self.writer.write_if_scene_unchanged(
            &self.scene,
            &WireCamera::Orbit(self.camera),
            unchanged,
            &mut self.wire,
        )?;
        self.last_wire_version = Some(self.mesh_version);
        Ok(len)
    }

    /// Pointer to the most recently written scene-wire bytes.
    pub fn wire_ptr(&self) -> *const u8 {
        self.wire.as_ptr()
    }

    /// Byte slice of the most recently written scene-wire frame.
    pub fn wire_bytes(&self) -> &[u8] {
        &self.wire
    }

    /// Pointer to the UTF-8 JSON readout buffer.
    pub fn text_ptr(&self) -> *const u8 {
        self.text.as_ptr()
    }

    /// Byte length of the UTF-8 JSON readout buffer.
    pub fn text_len(&self) -> usize {
        self.text.len()
    }

    /// Monotonically increasing revision counter bumped whenever mesh or texture changes.
    pub fn mesh_version(&self) -> u32 {
        self.mesh_version
    }

    /// Bit-exact FNV-1a 64-bit fingerprint over thickness, bed, and abrasion
    /// fields for native-vs-WASM determinism checks.
    pub fn fingerprint(&self) -> u64 {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        let mix = |acc: &mut u64, v: f64| {
            let bits = if v == 0.0 { 0u64 } else { v.to_bits() };
            *acc ^= bits;
            *acc = acc.wrapping_mul(0x0000_0100_0000_01b3);
        };
        for &v in self.glacier.thickness() {
            mix(&mut h, v);
        }
        for &v in self.glacier.bed() {
            mix(&mut h, v);
        }
        for &v in self.glacier.abrasion_rate() {
            mix(&mut h, v);
        }
        h
    }
}
