//! Read-only FFI, texture, mesh, and oceanographic readout accessors for
//! [`OceanWorld`].

use simbiguity_render::{encode_frame, Mesh, OrbitCamera, Scene};

use crate::ocean_layer::FOAM_TEX_SIZE;
use crate::ocean_scene::{OceanWorld, LIVE_OCEAN_CASCADES, LIVE_OCEAN_RES};

impl OceanWorld {
    /// Encodes the draw-command buffer for `width × height` pixels.
    pub fn encode(&mut self, width: u32, height: u32) -> usize {
        encode_frame(
            &self.scene,
            &self.camera,
            width,
            height,
            &mut self.buf,
            &mut self.cmds,
        );
        self.cmds.words().len()
    }

    /// Pointer to the last encoded command buffer words.
    pub fn cmd_ptr(&self) -> *const u32 {
        self.cmds.words().as_ptr()
    }

    /// Number of meshes in the scene.
    pub fn mesh_count(&self) -> usize {
        self.scene.meshes.len()
    }

    /// Returns mesh `i` if present.
    pub fn mesh(&self, i: usize) -> Option<&Mesh> {
        self.scene.meshes.get(i)
    }

    /// Ocean cascade atlas IEEE-754 half-float (`RGBA16F`) words (`4N × 2N × 4`).
    pub fn atlas_f16(&self) -> &[u16] {
        &self.atlas_f16
    }

    /// Atlas width (`4N`).
    pub fn atlas_width(&self) -> u32 {
        (LIVE_OCEAN_RES * LIVE_OCEAN_CASCADES) as u32
    }

    /// Atlas height (`2N`).
    pub fn atlas_height(&self) -> u32 {
        (LIVE_OCEAN_RES * 2) as u32
    }

    /// Atlas texture id in the scene.
    pub fn atlas_texture_id(&self) -> u32 {
        self.atlas_tex_id.0
    }

    /// Detail normal texture id in the scene.
    pub fn normal_texture_id(&self) -> u32 {
        self.normal_tex_id.0
    }

    /// Detail metal-roughness texture id in the scene.
    pub fn mr_texture_id(&self) -> u32 {
        self.mr_tex_id.0
    }

    /// Tileable cellular foam texture id in the scene.
    pub fn foam_texture_id(&self) -> u32 {
        self.foam_tex_id.0
    }

    /// Tileable cellular foam texture RGBA8 bytes (`FOAM_TEX_SIZE² × 4`).
    pub fn foam_pixels(&self) -> &[u8] {
        self.scene
            .textures
            .get(self.foam_tex_id.0 as usize)
            .map_or(&[], |t| &t.pixels)
    }

    /// Side length of the square tileable cellular foam texture (`256`).
    pub fn foam_size(&self) -> u32 {
        FOAM_TEX_SIZE
    }

    /// Detail normal map RGBA bytes (`N × N`).
    pub fn normal_pixels(&self) -> &[u8] {
        &self.normal_pixels
    }

    /// Detail metal-roughness ORM map RGBA bytes (`N × N`).
    pub fn mr_pixels(&self) -> &[u8] {
        &self.mr_pixels
    }

    /// Detail map width/height (`N` = per-cascade resolution).
    pub fn detail_size(&self) -> u32 {
        LIVE_OCEAN_RES as u32
    }

    /// Number of active spectral cascades (`4`).
    pub fn cascade_count(&self) -> u32 {
        LIVE_OCEAN_CASCADES as u32
    }

    /// Active airborne spray droplet count.
    pub fn spray_count(&self) -> usize {
        self.spray.len()
    }

    /// Surface height at `(x, z)` (m).
    pub fn height_at(&self, x: f64, z: f64) -> f64 {
        self.ocean.height_at(x, z)
    }

    /// Vertical surface velocity at `(x, z)` (m/s).
    pub fn velocity_y_at(&self, x: f64, z: f64) -> f64 {
        self.ocean.velocity_at(x, z).y
    }

    /// Measured significant wave height `H_s` (m).
    pub fn significant_height(&self) -> f64 {
        self.ocean.significant_wave_height()
    }

    /// Dominant spectral peak wavelength (m).
    pub fn dominant_wavelength(&self) -> f64 {
        self.ocean.dominant_wavelength()
    }

    /// Dominant spectral peak phase speed (m/s).
    pub fn phase_speed(&self) -> f64 {
        self.ocean.dominant_phase_speed()
    }

    /// Current floating buoy elevation (m).
    pub fn buoy_height(&self) -> f64 {
        self.buoy.pos.y
    }

    /// Current floating buoy tilt from vertical (degrees).
    pub fn buoy_tilt_deg(&self) -> f64 {
        self.buoy.tilt_deg()
    }

    /// Fraction of ocean surface carrying persistent or breaking whitecap foam (`0..1`).
    pub fn foam_coverage(&self) -> f64 {
        let mut pers = 0.0;
        for f in &self.foam_fields {
            pers += f.coverage();
        }
        self.ocean.foam_coverage().max(pers).clamp(0.0, 1.0)
    }

    /// Active wind speed (m/s), reflecting `WeatherSim` when coupled.
    pub fn wind_speed(&self) -> f64 {
        self.wind_speed
    }

    /// Read-only access to the live 3D ocean [`Scene`] (for realism scoring).
    pub fn scene(&self) -> &Scene {
        &self.scene
    }

    /// Current orbit camera overlooking the ocean and floating buoy.
    pub fn camera(&self) -> OrbitCamera {
        self.camera
    }
}
