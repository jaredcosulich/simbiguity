//! 3D PBR moisture scenes and dynamic wetness/stain texture baking.
//!
//! Each scene pairs one or two [`simbiguity_moisture::Sheet`] simulations with
//! a [`simbiguity_render::Scene`] lit by a warm overhead desk lamp. Every
//! moisture or stain change updates two RGBA8 textures per sheet:
//!
//! - an sRGB albedo texture darkened by [`simbiguity_render::rain::wet_material`]
//!   and tinted by dissolved/deposited solute (tea, coffee, ink) plus surface
//!   beads on non-porous glass;
//! - a linear `metal_rough` texture whose G channel carries the glossier wet
//!   roughness from [`simbiguity_render::rain::wet_material`].

use std::string::String;
use std::vec::Vec;

use simbiguity_math::{float, Mat4, Vec2, Vec3};
use simbiguity_moisture::{
    saturation_vapour_pressure_kpa, vapour_pressure_deficit_kpa, AmbientAir, MoistureError,
};
use simbiguity_render::{
    encode_frame, CommandBuffer, FrameBuf, LightSource, Look, Mesh, OrbitCamera, Scene,
};

use crate::bake::{rebake_panels, Panel};
use crate::diagnostics::sheet_diagnostics;
use crate::presets::{build_preset, unit_top_quad};

pub use crate::presets::{LiquidKind, SceneKind, GRID_SIZE, SUBSTEP_S};

/// Running moisture scene, camera, textures and frame command buffer.
#[derive(Debug, Clone)]
pub struct MoistureView {
    /// Active scene preset.
    pub kind: SceneKind,
    /// The 3D PBR scene.
    pub scene: Scene,
    /// Orbitable camera overlooking the sheet(s).
    pub camera: OrbitCamera,
    panels: Vec<Panel>,
    buf: FrameBuf,
    out: CommandBuffer,
    text: String,
}

impl MoistureView {
    /// Builds one of the four showcase moisture scenes with realistic initial
    /// drips or dampness ready to watch evolve.
    pub fn new(kind: SceneKind) -> Result<Self, MoistureError> {
        let mut scene = Scene::new();
        scene.ev100 = 4.6;
        scene.ambient_lux = 18.0;
        scene.clear = [0.06, 0.055, 0.05, 1.0];

        let desk_mesh = scene.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0)));
        let sheet_mesh = scene.add_mesh(unit_top_quad());

        scene.add_node(
            desk_mesh,
            Mat4::translation(Vec3::new(0.0, -0.025, 0.0)) * Mat4::scale(Vec3::new(1.6, 0.04, 1.2)),
            simbiguity_render::catalog_material("walnut", simbiguity_render::Finish::Raw, 0.0, 0)
                .with_roughness(0.65),
        );

        let (panels, camera) = build_preset(kind, &mut scene, sheet_mesh)?;

        scene.lights.push(LightSource::Point {
            position: Vec3::new(0.28, 0.48, 0.32),
            lumens: 340.0,
            range: f64::INFINITY,
            color: [1.0, 0.94, 0.84],
        });
        scene.lights.push(LightSource::Point {
            position: Vec3::new(-0.36, 0.42, -0.22),
            lumens: 120.0,
            range: f64::INFINITY,
            color: [0.85, 0.91, 1.0],
        });
        Look::realistic().apply_to_scene(&mut scene);

        let mut view = MoistureView {
            kind,
            scene,
            camera,
            panels,
            buf: FrameBuf::new(),
            out: CommandBuffer::new(),
            text: String::new(),
        };
        view.rebake_textures();
        Ok(view)
    }

    /// Advances all sheets in the scene by `seconds` of simulated time using
    /// fixed substeps, then refreshes the albedo and roughness textures.
    pub fn advance(&mut self, seconds: f64) -> Result<u32, MoistureError> {
        if !seconds.is_finite() || seconds < 0.0 {
            return Err(MoistureError::InvalidParameter("seconds"));
        }
        if seconds == 0.0 {
            return Ok(0);
        }
        let max_step = if self.kind == SceneKind::Plaster {
            15.0
        } else {
            5.0
        };
        let steps = ((seconds / max_step) as u32).clamp(1, 400);
        let dt = seconds / f64::from(steps);
        for panel in &mut self.panels {
            for _ in 0..steps {
                panel.sheet.step_seconds(dt);
            }
        }
        self.rebake_textures();
        Ok(steps)
    }

    /// Drips `liquid` onto normalized coordinates `(u, v)` (`0..=1`) of the
    /// primary sheet (or left/right panel for plaster when `u < 0.5` / `>= 0.5`).
    pub fn drip_uv(&mut self, u: f64, v: f64, liquid: LiquidKind) -> Result<(), MoistureError> {
        if !u.is_finite()
            || !v.is_finite()
            || !(0.0..=1.0).contains(&u)
            || !(0.0..=1.0).contains(&v)
        {
            return Err(MoistureError::OutOfBounds);
        }
        let panel_idx = if self.panels.len() > 1 && u >= 0.5 {
            1
        } else {
            0
        };
        let local_u = if self.panels.len() > 1 {
            if panel_idx == 0 {
                (u * 2.0).clamp(0.0, 1.0)
            } else {
                ((u - 0.5) * 2.0).clamp(0.0, 1.0)
            }
        } else {
            u
        };
        self.drip_on_panel(panel_idx, local_u, v, liquid)
    }

    /// Casts a camera ray through pixel `(px, py)` in a `width × height`
    /// viewport, intersects the `y = 0` sheet plane, and drips `liquid` if it
    /// hits a panel. Returns `true` when a panel was hit.
    pub fn drip_screen(
        &mut self,
        px: f64,
        py: f64,
        width: f64,
        height: f64,
        liquid: LiquidKind,
    ) -> Result<bool, MoistureError> {
        if !px.is_finite()
            || !py.is_finite()
            || !width.is_finite()
            || !height.is_finite()
            || width <= 0.0
            || height <= 0.0
        {
            return Err(MoistureError::InvalidParameter("viewport"));
        }
        let ray = self.camera.ray(px, py, width, height);
        if float::abs(ray.dir.y) < 1e-9 {
            return Ok(false);
        }
        let t = -ray.origin.y / ray.dir.y;
        if t <= 0.0 {
            return Ok(false);
        }
        let hit = ray.origin + ray.dir * t;
        for idx in 0..self.panels.len() {
            let p = &self.panels[idx];
            let half_x = p.size_xz[0] * 0.5;
            let half_z = p.size_xz[1] * 0.5;
            let lx = hit.x - p.center_xz[0];
            let lz = hit.z - p.center_xz[1];
            if lx >= -half_x && lx <= half_x && lz >= -half_z && lz <= half_z {
                let u = (lx + half_x) / p.size_xz[0];
                let v = (lz + half_z) / p.size_xz[1];
                self.drip_on_panel(idx, u, v, liquid)?;
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn drip_on_panel(
        &mut self,
        panel_idx: usize,
        u: f64,
        v: f64,
        liquid: LiquidKind,
    ) -> Result<(), MoistureError> {
        let Some(panel) = self.panels.get_mut(panel_idx) else {
            return Err(MoistureError::OutOfBounds);
        };
        let (pw, ph) = panel.sheet.physical_size();
        let point = Vec2::new(u * pw, v * ph);
        let volume = match self.kind {
            SceneKind::Paper => 3.0e-9,
            SceneKind::Cloth => 1.4e-8,
            SceneKind::Glass => 1.2e-8,
            SceneKind::Plaster => 3.5e-8,
        };
        let radius = match self.kind {
            SceneKind::Paper => 6.0e-3,
            SceneKind::Cloth => 7.0e-3,
            SceneKind::Glass => 6.0e-3,
            SceneKind::Plaster => 10.0e-3,
        };
        if liquid != LiquidKind::Water {
            panel.tint_rgb = liquid.tint_rgb();
        }
        panel
            .sheet
            .drip_solute(point, volume, liquid.concentration(), radius)?;
        self.rebake_textures();
        Ok(())
    }

    /// Updates the room air temperature (°C) and relative humidity (`0..=1`)
    /// on the primary sheet (in the plaster comparison scene, adjusts the left
    /// warm-room panel so users can explore the Magnus VPD effect live).
    pub fn set_air(&mut self, temp_c: f64, relative_humidity: f64) -> Result<(), MoistureError> {
        let k_m = self
            .panels
            .first()
            .map_or(simbiguity_moisture::DEFAULT_MASS_TRANSFER_COEFF, |p| {
                p.sheet.air().mass_transfer_coeff
            });
        let air = AmbientAir::new(temp_c, relative_humidity)?.with_mass_transfer_coeff(k_m)?;
        if let Some(panel) = self.panels.first_mut() {
            panel.sheet.set_air(air)?;
        }
        Ok(())
    }

    /// Encodes one 3D frame and returns the flat draw-command words.
    pub fn encode(&mut self, width: u32, height: u32) -> &[u32] {
        encode_frame(
            &self.scene,
            &self.camera,
            width,
            height,
            &mut self.buf,
            &mut self.out,
        );
        self.out.words()
    }

    /// Pointer to the latest encoded draw-command words.
    pub fn commands_ptr(&self) -> *const u32 {
        self.out.words().as_ptr()
    }

    /// Writes a JSON summary of the current physical readouts into the
    /// internal text buffer and returns its UTF-8 bytes.
    pub fn format_readouts(&mut self) -> &[u8] {
        self.text.clear();
        let p0 = &self.panels[0];
        let s0 = &p0.sheet;
        let air = s0.air();
        let es_kpa = saturation_vapour_pressure_kpa(air.temp_c);
        let vpd_kpa = vapour_pressure_deficit_kpa(air);
        let absorbed_ul = s0.absorbed_water_volume() * 1.0e9;
        let surface_ul = s0.surface_water_volume() * 1.0e9;
        let mean_sat_pct = if s0.material().is_porous() {
            (s0.mean_moisture() / s0.material().saturated_moisture) * 100.0
        } else {
            0.0
        };
        let (ring_ratio, aspect_ratio) = sheet_diagnostics(s0);
        let cold_sat_pct = self.panels.get(1).map_or(0.0, |p| {
            if p.sheet.material().is_porous() {
                (p.sheet.mean_moisture() / p.sheet.material().saturated_moisture) * 100.0
            } else {
                0.0
            }
        });
        let cold_vpd_kpa = self
            .panels
            .get(1)
            .map_or(0.0, |p| vapour_pressure_deficit_kpa(p.sheet.air()));

        self.text.push_str("{\"scene\":\"");
        self.text.push_str(self.kind.slug());
        self.text.push_str("\",\"material\":\"");
        self.text.push_str(self.kind.material_id());
        self.text.push('"');
        push_kv_fixed(&mut self.text, "time_s", s0.time_s(), 2);
        push_kv_fixed(&mut self.text, "temp_c", air.temp_c, 1);
        push_kv_fixed(&mut self.text, "rh_pct", air.relative_humidity * 100.0, 0);
        push_kv_fixed(&mut self.text, "es_kpa", es_kpa, 3);
        push_kv_fixed(&mut self.text, "vpd_kpa", vpd_kpa, 3);
        push_kv_fixed(&mut self.text, "absorbed_ul", absorbed_ul, 3);
        push_kv_fixed(&mut self.text, "surface_ul", surface_ul, 3);
        push_kv_fixed(&mut self.text, "mean_sat_pct", mean_sat_pct, 1);
        push_kv_fixed(&mut self.text, "ring_ratio", ring_ratio, 2);
        push_kv_fixed(&mut self.text, "grain_aspect", aspect_ratio, 2);
        push_kv_fixed(
            &mut self.text,
            "sorptivity_mm_sqrt_s",
            s0.material().sorptivity * 1.0e3,
            2,
        );
        push_kv_fixed(
            &mut self.text,
            "porosity_pct",
            s0.material().porosity * 100.0,
            0,
        );
        push_kv_fixed(&mut self.text, "cold_sat_pct", cold_sat_pct, 1);
        push_kv_fixed(&mut self.text, "cold_vpd_kpa", cold_vpd_kpa, 3);
        self.text.push('}');
        self.text.as_bytes()
    }

    /// Pointer to the latest readout JSON bytes.
    pub fn text_ptr(&self) -> *const u8 {
        self.text.as_ptr()
    }

    /// Computes a deterministic FNV-1a 64-bit fingerprint across all sheets
    /// in this moisture scene.
    pub(crate) fn fingerprint(&self) -> u64 {
        let mut fp = simbiguity_core::Fingerprint::new();
        fp.u32(self.kind as u32).usize(self.panels.len());
        for panel in &self.panels {
            crate::determinism::mix_sheet(&mut fp, &panel.sheet);
        }
        fp.finish()
    }

    fn rebake_textures(&mut self) {
        rebake_panels(&mut self.scene, &self.panels, self.kind == SceneKind::Glass);
    }
}

fn push_u64(out: &mut String, mut n: u64) {
    if n == 0 {
        out.push('0');
        return;
    }
    let mut buf = [0u8; 20];
    let mut i = buf.len();
    while n > 0 {
        i -= 1;
        buf[i] = b'0' + (n % 10) as u8;
        n /= 10;
    }
    for &b in &buf[i..] {
        out.push(b as char);
    }
}

fn push_fixed(out: &mut String, value: f64, decimals: u32) {
    if !value.is_finite() {
        out.push('0');
        return;
    }
    let dec = decimals.min(6);
    let scale = 10_u64.pow(dec);
    let abs = float::abs(value);
    let scaled = float::round(abs * (scale as f64)) as u64;
    if value < 0.0 && scaled != 0 {
        out.push('-');
    }
    push_u64(out, scaled / scale);
    if dec > 0 {
        out.push('.');
        let mut frac = scaled % scale;
        let mut fbuf = [b'0'; 6];
        let mut idx = dec as usize;
        while idx > 0 {
            idx -= 1;
            fbuf[idx] = b'0' + (frac % 10) as u8;
            frac /= 10;
        }
        for &b in &fbuf[..dec as usize] {
            out.push(b as char);
        }
    }
}

fn push_kv_fixed(out: &mut String, key: &str, val: f64, dec: u32) {
    out.push_str(",\"");
    out.push_str(key);
    out.push_str("\":");
    push_fixed(out, val, dec);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifies extracted fixed-point JSON helpers format integers, decimals,
    /// negative zero, and non-finite fallbacks without `core::fmt`.
    #[test]
    fn push_kv_fixed_formats_finite_negative_and_non_finite_values() {
        let mut out = String::from("{\"scene\":\"paper\"");
        push_kv_fixed(&mut out, "temp_c", 21.45, 1);
        push_kv_fixed(&mut out, "rh_pct", 50.0, 0);
        push_kv_fixed(&mut out, "neg_zero", -0.0001, 2);
        push_kv_fixed(&mut out, "nan_val", f64::NAN, 2);
        out.push('}');
        assert_eq!(
            out,
            "{\"scene\":\"paper\",\"temp_c\":21.5,\"rh_pct\":50,\"neg_zero\":0.00,\"nan_val\":0}"
        );
    }
}
