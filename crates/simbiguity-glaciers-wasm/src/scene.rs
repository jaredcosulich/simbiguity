//! 3D PBR alpine glacier showcase composing `simbiguity-glaciers`,
//! `simbiguity-terrain::Heightfield`, and `simbiguity-render`.

use std::string::String;
use std::vec::Vec;

use simbiguity_glaciers::{Glacier, GlacierError};
use simbiguity_math::float::{abs, clamp_f64, cos, sin, sqrt};
use simbiguity_math::Vec3;
use simbiguity_render::{
    attach_layered_ground, encode_frame, eval_ground_layers, ClipmapConfig, CommandBuffer,
    FrameBuf, GroundFieldSample, GroundLayerWeights, Heightfield as RenderHeightfield, Look,
    OrbitCamera, Scene, TextureId,
};
use simbiguity_terrain::Heightfield;

use crate::presets::{
    apply_alpine_lighting, build_preset_glacier, preset_camera, SceneKind, TerminusRecord,
    BASE_ELEV_M, GRID_N, HORIZ_SCALE, VERT_SCALE, WORLD_SPAN_M,
};
use crate::readouts::format_readouts;
use crate::textures::{bake_glacier_texture, create_surface_texture};
use crate::valley::apply_carving_step;

struct GlacierGroundHeightfield<'a> {
    glacier: &'a Glacier,
    initial_bed: &'a [f64],
    history: &'a [TerminusRecord],
    kind: SceneKind,
    hide_ice: bool,
}

impl GlacierGroundHeightfield<'_> {
    fn sample_grid(field: &[f64], u: f64, v: f64) -> f64 {
        let gx = clamp_f64(u * (GRID_N - 1) as f64, 0.0, (GRID_N - 1) as f64);
        let gz = clamp_f64(v * (GRID_N - 1) as f64, 0.0, (GRID_N - 1) as f64);
        let x0 = (gx as usize).min(GRID_N - 1);
        let z0 = (gz as usize).min(GRID_N - 1);
        let x1 = (x0 + 1).min(GRID_N - 1);
        let z1 = (z0 + 1).min(GRID_N - 1);
        let tx = gx - x0 as f64;
        let tz = gz - z0 as f64;
        let a = field[z0 * GRID_N + x0];
        let b = field[z0 * GRID_N + x1];
        let c = field[z1 * GRID_N + x0];
        let d = field[z1 * GRID_N + x1];
        (a + (b - a) * tx) * (1.0 - tz) + (c + (d - c) * tx) * tz
    }

    fn sample_state(&self, rx: f64, rz: f64) -> (f64, f64, f64, f64, f64, bool) {
        let half = 0.5 * WORLD_SPAN_M;
        let wx = rx / HORIZ_SCALE + half;
        let wz = rz / HORIZ_SCALE + half;
        let inside = (0.0..=WORLD_SPAN_M).contains(&wx) && (0.0..=WORLD_SPAN_M).contains(&wz);
        let u = clamp_f64(wx / WORLD_SPAN_M, 0.0, 1.0);
        let v = clamp_f64(wz / WORLD_SPAN_M, 0.0, 1.0);
        let bed = Self::sample_grid(self.glacier.bed(), u, v);
        let thick = if self.hide_ice || !inside {
            0.0
        } else {
            Self::sample_grid(self.glacier.thickness(), u, v)
        };
        let init_bed = Self::sample_grid(self.initial_bed, u, v);
        let carved = (init_bed - bed).max(0.0);
        let surf_m = bed + thick * 1.15;
        let base_y = (surf_m - BASE_ELEV_M) * VERT_SCALE;
        if !inside {
            let cx = clamp_f64(wx, 0.0, WORLD_SPAN_M);
            let cz = clamp_f64(wz, 0.0, WORLD_SPAN_M);
            let ox = (wx - cx) * HORIZ_SCALE;
            let oz = (wz - cz) * HORIZ_SCALE;
            let dist = sqrt(ox * ox + oz * oz);
            let fade = clamp_f64(dist / 6.0, 0.0, 1.0);
            let peaks =
                (2.1 * sin(rx * 0.065 + rz * 0.052) + 1.4 * cos(rx * 0.11 - rz * 0.088)) * fade;
            let y = (base_y + peaks).clamp(-1.5, 14.0);
            return (y, bed + peaks / VERT_SCALE, 0.0, 0.0, wx, false);
        }
        (base_y, surf_m, thick, carved, wx, true)
    }
}

impl RenderHeightfield for GlacierGroundHeightfield<'_> {
    fn height_at(&self, x: f64, z: f64) -> f64 {
        self.sample_state(x, z).0
    }

    fn ground_layers_at(&self, x: f64, z: f64, spacing: f64) -> Option<GroundLayerWeights> {
        let s = spacing.max(0.05);
        let (_y, surf_m, thick, carved, wx, inside) = self.sample_state(x, z);
        let hx = (self.height_at(x + s, z) - self.height_at(x - s, z)) / (2.0 * s);
        let hz = (self.height_at(x, z + s) - self.height_at(x, z - s)) / (2.0 * s);
        let n = Vec3::new(-hx, 1.0, -hz).normalize().unwrap_or(Vec3::Y);
        let slope = sqrt((1.0 - n.y * n.y).max(0.0)) as f32;

        let ela = self.glacier.effective_ela();
        let firn = clamp_f64((surf_m - (ela - 90.0)) / 240.0, 0.0, 1.0) as f32;
        let alpine_elev = clamp_f64((surf_m - 1700.0) * 0.14, 20.0, 260.0) as f32;
        let high_snow = if thick < 0.5 && surf_m > ela + 180.0 {
            clamp_f64((surf_m - (ela + 180.0)) / 420.0, 0.0, 1.4) as f32
        } else {
            0.0
        };

        let mut custom_tint = None;
        if inside && thick < 1.2 {
            // Historical retreat moraine arcs in Retreat mode.
            if self.kind == SceneKind::Retreat && !self.history.is_empty() {
                let half = 0.5 * WORLD_SPAN_M;
                let wz = z / HORIZ_SCALE + half;
                for rec in self.history {
                    let dx_m = wx - rec.x_m;
                    let dz_m = wz - rec.z_m;
                    let dist = abs(dx_m + 0.00024 * dz_m * dz_m);
                    if dist < 110.0 && abs(dz_m) < 1250.0 {
                        let band = (1.0 - dist / 110.0) as f32;
                        custom_tint = Some(([0.46, 0.24, 0.11], band * 0.78));
                        break;
                    }
                }
            }
            // Scoured pale bedrock U-trough polish in Carve mode.
            if custom_tint.is_none() && carved > 4.0 {
                let polish = clamp_f64((carved - 4.0) / 55.0, 0.0, 1.0) as f32;
                custom_tint = Some(([0.44, 0.47, 0.52], polish * 0.65));
            }
        }

        Some(eval_ground_layers(&GroundFieldSample {
            elevation: alpine_elev,
            slope: (slope * 1.45).clamp(0.0, 1.0),
            moisture: if surf_m < 2150.0 { 0.48 } else { 0.24 },
            snow_depth_m: high_snow,
            ice_thickness_m: thick as f32,
            firn_fraction: firn,
            sediment: if surf_m < 2500.0 { 0.45 } else { 0.20 },
            custom_tint,
            ..GroundFieldSample::default()
        }))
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
    buf: FrameBuf,
    out: CommandBuffer,
    text: String,
}

impl GlacierView {
    /// Constructs one of the three glacier presets and warms it into a readable
    /// showcase state.
    pub fn new(kind: SceneKind) -> Result<Self, GlacierError> {
        let (glacier, heightfield, initial_bed, history) = build_preset_glacier(kind)?;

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
        {
            let hf = GlacierGroundHeightfield {
                glacier: &glacier,
                initial_bed: &initial_bed,
                history: &history,
                kind,
                hide_ice: false,
            };
            if let Some(t) = scene.terrain.as_mut() {
                t.clipmap.update_layered(0.0, 0.0, &hf);
            }
        }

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
            buf: FrameBuf::new(),
            out: CommandBuffer::new(),
            text: String::new(),
        };
        view.refresh_readouts();
        Ok(view)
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

        if let Some(term) = self.glacier.terminus() {
            let yr = self.glacier.elapsed_years();
            let last_yr = self.history.last().map(|r| r.year).unwrap_or(-100.0);
            if self.kind == SceneKind::Retreat && yr - last_yr >= 19.5 {
                let rel_yr = (yr - 140.0).max(0.0);
                self.history.push(TerminusRecord {
                    year: rel_yr,
                    x_m: term.x,
                    z_m: term.z,
                    bed_elevation_m: term.bed_elevation,
                    ela_m: self.glacier.effective_ela(),
                });
            }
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
        {
            let hf = GlacierGroundHeightfield {
                glacier: &self.glacier,
                initial_bed: &self.initial_bed,
                history: &self.history,
                kind: self.kind,
                hide_ice: self.hide_ice,
            };
            if let Some(t) = self.scene.terrain.as_mut() {
                t.clipmap.invalidate();
                t.clipmap.update_layered(0.0, 0.0, &hf);
            }
            self.buf.terrain_sent = None;
        }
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

    /// Pointer to the encoded command buffer words.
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
