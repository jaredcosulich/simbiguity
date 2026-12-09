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

use std::fmt::Write as _;
use std::string::String;
use std::vec::Vec;

use simbiguity_math::{float, Mat4, Vec2, Vec3};
use simbiguity_moisture::{
    saturation_vapour_pressure_kpa, vapour_pressure_deficit_kpa, AmbientAir, MoistureError,
};
use simbiguity_render::{
    encode_frame, CommandBuffer, FrameBuf, LightSource, Look, Material, Mesh, OrbitCamera, Scene,
};

use crate::bake::{rebake_panels, sheet_diagnostics, Panel};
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

        let desk_albedo = simbiguity_materials::find("walnut")
            .ok()
            .and_then(|m| m.look)
            .map_or([0.16, 0.09, 0.05], |l| {
                [
                    l.albedo.value[0] as f32,
                    l.albedo.value[1] as f32,
                    l.albedo.value[2] as f32,
                ]
            });
        scene.add_node(
            desk_mesh,
            Mat4::translation(Vec3::new(0.0, -0.025, 0.0)) * Mat4::scale(Vec3::new(1.6, 0.04, 1.2)),
            Material::pbr(desk_albedo, 0.65, 0.0),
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

        let _ = write!(
            self.text,
            concat!(
                "{{\"scene\":\"{}\",\"material\":\"{}\",\"time_s\":{:.2},",
                "\"temp_c\":{:.1},\"rh_pct\":{:.0},\"es_kpa\":{:.3},\"vpd_kpa\":{:.3},",
                "\"absorbed_ul\":{:.3},\"surface_ul\":{:.3},\"mean_sat_pct\":{:.1},",
                "\"ring_ratio\":{:.2},\"grain_aspect\":{:.2},",
                "\"sorptivity_mm_sqrt_s\":{:.2},\"porosity_pct\":{:.0},",
                "\"cold_sat_pct\":{:.1},\"cold_vpd_kpa\":{:.3}}}"
            ),
            self.kind.slug(),
            self.kind.material_id(),
            s0.time_s(),
            air.temp_c,
            air.relative_humidity * 100.0,
            es_kpa,
            vpd_kpa,
            absorbed_ul,
            surface_ul,
            mean_sat_pct,
            ring_ratio,
            aspect_ratio,
            s0.material().sorptivity * 1.0e3,
            s0.material().porosity * 100.0,
            cold_sat_pct,
            cold_vpd_kpa,
        );
        self.text.as_bytes()
    }

    /// Pointer to the latest readout JSON bytes.
    pub fn text_ptr(&self) -> *const u8 {
        self.text.as_ptr()
    }

    fn rebake_textures(&mut self) {
        rebake_panels(&mut self.scene, &self.panels, self.kind == SceneKind::Glass);
    }
}
