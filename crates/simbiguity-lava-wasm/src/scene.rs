//! 3D PBR volcanic lava flow showcase composing `simbiguity-lava`,
//! `simbiguity-colour`, and `simbiguity-render`.

use std::string::String;

use simbiguity_core::{Seconds, Simulation};
use simbiguity_lava::{LavaError, LavaFlow, LavaKind};
use simbiguity_math::float::{clamp_f64, cos, sin, sqrt};
use simbiguity_math::{Mat4, Vec3};
use simbiguity_render::{
    attach_layered_ground, encode_frame, eval_ground_layers, ClipmapConfig, CommandBuffer,
    FrameBuf, GroundFieldSample, GroundLayerWeights, Heightfield, Look, Maps, Material, MeshId,
    OrbitCamera, Scene, TextureId,
};

use crate::geometry::build_glow_mesh;
use crate::presets::{
    apply_volcanic_lighting, build_preset_flows, preset_camera, SceneKind, CELL_SIZE_M, GRID_N,
    HORIZ_SCALE, VERT_SCALE,
};
use crate::readouts::format_readouts;
use crate::textures::{bake_lava_textures, create_surface_texture, BlackbodyLut};

struct LavaGroundHeightfield<'a> {
    primary: &'a LavaFlow,
    secondary: Option<&'a LavaFlow>,
}

impl LavaGroundHeightfield<'_> {
    fn sample_sim(&self, rx: f64, rz: f64) -> (f64, f64, f64, bool) {
        let domain = (GRID_N as f64) * CELL_SIZE_M;
        let half = 0.5 * domain;
        let wx = rx / HORIZ_SCALE + half;
        let wz = rz / HORIZ_SCALE + half;
        let inside = (0.0..=domain).contains(&wx) && (0.0..=domain).contains(&wz);
        let cx = clamp_f64(wx, 0.0, domain);
        let cz = clamp_f64(wz, 0.0, domain);
        let bed = self.primary.bed_at(cx, cz);
        let (h, temp) = if inside {
            let h1 = self.primary.thickness_at(cx, cz);
            if let Some(sec) = self.secondary {
                let h2 = sec.thickness_at(cx, cz);
                if h2 > h1 {
                    (h2, sec.temperature_at(cx, cz))
                } else {
                    (h1, self.primary.temperature_at(cx, cz))
                }
            } else {
                (h1, self.primary.temperature_at(cx, cz))
            }
        } else {
            (0.0, 295.0)
        };
        if inside {
            return ((bed + h * 1.65) * VERT_SCALE, h, temp, true);
        }
        // Smooth volcanic flank continuation beyond the 264 m simulation window.
        let ox = (wx - cx) * HORIZ_SCALE;
        let oz = (wz - cz) * HORIZ_SCALE;
        let dist = sqrt(ox * ox + oz * oz);
        let flank_slope = -ox * 0.08;
        let ridges = (0.75 * sin(rx * 0.07 + rz * 0.05) + 0.45 * cos(rx * 0.13 - rz * 0.09))
            * clamp_f64(dist / 6.0, 0.0, 1.0);
        let y = (bed * VERT_SCALE + flank_slope + ridges).clamp(-2.8, 12.0);
        (y, 0.0, 295.0, false)
    }
}

impl Heightfield for LavaGroundHeightfield<'_> {
    fn height_at(&self, x: f64, z: f64) -> f64 {
        self.sample_sim(x, z).0
    }

    fn ground_layers_at(&self, x: f64, z: f64, spacing: f64) -> Option<GroundLayerWeights> {
        let s = spacing.max(0.05);
        let (y, h, temp, inside) = self.sample_sim(x, z);
        let hx = (self.height_at(x + s, z) - self.height_at(x - s, z)) / (2.0 * s);
        let hz = (self.height_at(x, z + s) - self.height_at(x, z - s)) / (2.0 * s);
        let n = Vec3::new(-hx, 1.0, -hz).normalize().unwrap_or(Vec3::Y);
        let slope = sqrt((1.0 - n.y * n.y).max(0.0)) as f32;
        let basalt_cover = if inside && h > 0.008 {
            0.98
        } else {
            (0.76 + 0.18 * slope).clamp(0.72, 0.94)
        };
        Some(eval_ground_layers(&GroundFieldSample {
            elevation: (y as f32) * 35.0 + 90.0,
            slope,
            moisture: 0.12,
            lava_temperature_k: temp as f32,
            lava_thickness_m: h as f32,
            basalt_cover,
            sediment: 0.45,
            ..GroundFieldSample::default()
        }))
    }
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
    lut: BlackbodyLut,
    /// 3D PBR scene.
    pub scene: Scene,
    /// Orbitable camera.
    pub camera: OrbitCamera,
    terrain_tex: TextureId,
    glow_tex: TextureId,
    glow_mesh: MeshId,
    mesh_version: u32,
    buf: FrameBuf,
    out: CommandBuffer,
    text: String,
}

impl LavaView {
    /// Constructs one of the three lava presets and warms it into a readable
    /// initial state.
    pub fn new(kind: SceneKind) -> Result<Self, LavaError> {
        let lava_code = kind.default_lava_code();
        let effusion_rate = kind.default_effusion();
        let eruption_temp = kind.default_temp();
        let vent_open = effusion_rate > 0.0;

        let (primary, secondary) = build_preset_flows(kind)?;
        let lut = BlackbodyLut::new();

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

        let glow_mesh = scene.add_mesh(build_glow_mesh(&primary, secondary.as_ref(), &lut));
        scene.dynamic_meshes.push(glow_mesh);

        let glow_maps = Maps {
            albedo: Some(glow_tex),
            ..Maps::NONE
        };
        let glow_mat = Material::textured(glow_maps, 0.94, 0.0).with_emissive(3.8);
        scene.add_node(glow_mesh, Mat4::IDENTITY, glow_mat);

        {
            let hf = LavaGroundHeightfield {
                primary: &primary,
                secondary: secondary.as_ref(),
            };
            if let Some(t) = scene.terrain.as_mut() {
                t.clipmap.update_layered(0.0, 0.0, &hf);
            }
        }

        bake_lava_textures(
            &mut scene,
            terrain_tex,
            glow_tex,
            &primary,
            secondary.as_ref(),
            &lut,
        );
        apply_volcanic_lighting(&mut scene, &primary, secondary.as_ref());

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
            buf: FrameBuf::new(),
            out: CommandBuffer::new(),
            text: String::new(),
        };
        view.refresh_readouts();
        Ok(view)
    }

    /// Advances the lava simulation(s) by `dt_s` simulated seconds in chunks
    /// and updates 3D meshes, black-body textures, lighting, and readouts.
    pub fn advance_seconds(&mut self, dt_s: f64) {
        if !dt_s.is_finite() || dt_s <= 0.0 {
            return;
        }
        let mut rem = dt_s;
        while rem > 1.0e-9 {
            let chunk = rem.min(5.0);
            self.primary.step(Seconds(chunk));
            if let Some(sec) = self.secondary.as_mut() {
                sec.step(Seconds(chunk));
            }
            rem -= chunk;
        }
        self.sync_visuals();
    }

    /// Updates vent effusion rate (m³/s) and eruption temperature (K).
    pub fn set_vent_params(&mut self, effusion_rate: f64, temp_k: f64) -> Result<(), LavaError> {
        let rate = effusion_rate.clamp(0.0, 60.0);
        let temp = temp_k.clamp(1100.0, 1500.0);
        self.effusion_rate = rate;
        self.eruption_temp = temp;
        self.vent_open = rate > 0.0;
        let (vx, vz) = self.kind.primary_vent();
        if self.vent_open {
            self.primary.set_vent(vx, vz, rate, temp)?;
            if let Some(sec) = self.secondary.as_mut() {
                let (vx2, vz2) = self.kind.secondary_vent();
                // Keep andesite eruption temperature offset slightly cooler for realism.
                let sec_temp = (temp - 167.0).max(1150.0);
                sec.set_vent(vx2, vz2, rate, sec_temp)?;
            }
        } else {
            self.primary.clear_vents();
            if let Some(sec) = self.secondary.as_mut() {
                sec.clear_vents();
            }
        }
        self.refresh_readouts();
        Ok(())
    }

    /// Switches primary magma composition (`0 = basalt`, `1 = andesite`).
    pub fn set_lava_kind(&mut self, lava_code: u32) -> Result<(), LavaError> {
        let kind = match lava_code {
            0 => LavaKind::Basalt,
            1 => LavaKind::Andesite,
            _ => {
                return Err(LavaError::InvalidParameter {
                    name: "lava_code",
                    value: lava_code as f64,
                })
            }
        };
        self.lava_code = lava_code;
        self.primary.set_lava_kind(kind)?;
        let default_t = kind.params().eruption_temp;
        self.eruption_temp = default_t;
        if self.vent_open {
            let (vx, vz) = self.kind.primary_vent();
            self.primary
                .set_vent(vx, vz, self.effusion_rate, self.eruption_temp)?;
        }
        self.refresh_readouts();
        Ok(())
    }

    fn sync_visuals(&mut self) {
        if let Some(slot) = self.scene.meshes.get_mut(self.glow_mesh.0 as usize) {
            *slot = build_glow_mesh(&self.primary, self.secondary.as_ref(), &self.lut);
        }
        {
            let hf = LavaGroundHeightfield {
                primary: &self.primary,
                secondary: self.secondary.as_ref(),
            };
            if let Some(t) = self.scene.terrain.as_mut() {
                t.clipmap.invalidate();
                t.clipmap.update_layered(0.0, 0.0, &hf);
            }
            self.buf.terrain_sent = None;
        }
        bake_lava_textures(
            &mut self.scene,
            self.terrain_tex,
            self.glow_tex,
            &self.primary,
            self.secondary.as_ref(),
            &self.lut,
        );
        apply_volcanic_lighting(&mut self.scene, &self.primary, self.secondary.as_ref());
        self.mesh_version = self.mesh_version.wrapping_add(1);
        self.refresh_readouts();
    }

    /// Current dynamic mesh version counter.
    pub const fn mesh_version(&self) -> u32 {
        self.mesh_version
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
        let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
        let mix = |h: &mut u64, bits: u64| {
            *h ^= bits;
            *h = h.wrapping_mul(0x0000_0100_0000_01b3);
        };
        let st = self.primary.state();
        mix(&mut hash, st.time().to_bits());
        for &h in st.thickness() {
            mix(&mut hash, h.to_bits());
        }
        for &t in st.temperature() {
            mix(&mut hash, t.to_bits());
        }
        if let Some(sec) = &self.secondary {
            for &h in sec.state().thickness() {
                mix(&mut hash, h.to_bits());
            }
        }
        hash
    }
}
