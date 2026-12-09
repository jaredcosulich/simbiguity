//! Scene and liquid preset definitions and 3D panel builders.

use std::vec;
use std::vec::Vec;

use simbiguity_math::{Mat4, Vec2, Vec3};
use simbiguity_moisture::{AmbientAir, MoistureError, Sheet, SheetMaterial};
use simbiguity_render::{Maps, Material, Mesh, MeshId, OrbitCamera, Scene, Texture};

use crate::bake::Panel;

/// Grid cells across each moisture sheet (odd so the centre cell is exact).
pub const GRID_SIZE: usize = 37;

/// Fixed simulation substep in seconds.
pub const SUBSTEP_S: f64 = 1.0;

/// Which demo scene is active.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SceneKind {
    /// Paper sheet with anisotropic grain: ink spreads faster along the grain.
    Paper = 0,
    /// Cotton napkin: tea spill spreads, darkens and dries to a coffee ring.
    Cloth = 1,
    /// Window glass pane: drops bead up on top and absorb strictly zero water.
    Glass = 2,
    /// Two damp lime-plaster wall patches side by side: warm/dry vs cold/humid.
    Plaster = 3,
}

impl SceneKind {
    /// Converts a numeric FFI code (`0..=3`) to a [`SceneKind`].
    pub fn from_code(code: u32) -> Option<Self> {
        match code {
            0 => Some(Self::Paper),
            1 => Some(Self::Cloth),
            2 => Some(Self::Glass),
            3 => Some(Self::Plaster),
            _ => None,
        }
    }

    /// Stable slug string matching URL hash `#scene=<slug>`.
    pub fn slug(self) -> &'static str {
        match self {
            Self::Paper => "paper",
            Self::Cloth => "cloth",
            Self::Glass => "glass",
            Self::Plaster => "plaster",
        }
    }

    /// Material id in `simbiguity-materials`.
    pub fn material_id(self) -> &'static str {
        match self {
            Self::Paper => "paper",
            Self::Cloth => "cotton",
            Self::Glass => "glass",
            Self::Plaster => "lime-plaster",
        }
    }
}

/// Which liquid is being dripped onto the sheet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LiquidKind {
    /// Pure water: darkens while wet, dries invisible.
    Water = 0,
    /// Amber tea: leaves a warm golden-brown ring.
    Tea = 1,
    /// Dark coffee: leaves a high-contrast espresso ring.
    Coffee = 2,
    /// Fountain-pen blue-black ink: wicks vividly along paper grain.
    Ink = 3,
}

impl LiquidKind {
    /// Converts a numeric FFI code (`0..=3`) to a [`LiquidKind`].
    pub fn from_code(code: u32) -> Option<Self> {
        match code {
            0 => Some(Self::Water),
            1 => Some(Self::Tea),
            2 => Some(Self::Coffee),
            3 => Some(Self::Ink),
            _ => None,
        }
    }

    /// Linear RGB stain colour multiplied into dry albedo at full stain.
    pub fn tint_rgb(self) -> [f64; 3] {
        match self {
            Self::Water => [1.0, 1.0, 1.0],
            Self::Tea => [0.46, 0.22, 0.06],
            Self::Coffee => [0.16, 0.075, 0.025],
            Self::Ink => [0.06, 0.13, 0.42],
        }
    }

    /// Dissolved solute concentration for this liquid.
    pub fn concentration(self) -> f64 {
        match self {
            Self::Water => 0.0,
            Self::Tea => 1.0,
            Self::Coffee => 1.4,
            Self::Ink => 1.25,
        }
    }

    /// Human label for readouts.
    pub fn name(self) -> &'static str {
        match self {
            Self::Water => "Water",
            Self::Tea => "Tea",
            Self::Coffee => "Coffee",
            Self::Ink => "Ink",
        }
    }
}

pub(crate) fn build_preset(
    kind: SceneKind,
    scene: &mut Scene,
    sheet_mesh: MeshId,
) -> Result<(Vec<Panel>, OrbitCamera), MoistureError> {
    match kind {
        SceneKind::Paper => build_paper(scene, sheet_mesh),
        SceneKind::Cloth => build_cloth(scene, sheet_mesh),
        SceneKind::Glass => build_glass(scene, sheet_mesh),
        SceneKind::Plaster => build_plaster(scene, sheet_mesh),
    }
}

fn build_paper(
    scene: &mut Scene,
    sheet_mesh: MeshId,
) -> Result<(Vec<Panel>, OrbitCamera), MoistureError> {
    let catalog_mat = simbiguity_materials::find("paper")?;
    let mat =
        SheetMaterial::from_material(catalog_mat, 0.12e-3)?.with_grain_anisotropy(3.2, 0.55)?;
    let mut sheet = Sheet::new(GRID_SIZE, GRID_SIZE, 1.6e-3, mat)?.with_air(AmbientAir::ROOM)?;
    let (pw, ph) = sheet.physical_size();
    sheet.drip_solute(
        Vec2::new(pw * 0.5, ph * 0.5),
        6.0e-9,
        LiquidKind::Ink.concentration() * 1.6,
        4.2e-3,
    )?;
    let panel = add_panel(
        scene,
        sheet_mesh,
        sheet,
        [0.0, 0.0],
        [0.34, 0.34],
        simbiguity_render::catalog_material("paper", simbiguity_render::Finish::Raw, 0.0, 1)
            .with_roughness(0.85),
        LiquidKind::Ink.tint_rgb(),
        11,
    );
    Ok((vec![panel], overhead_camera(0.46, 56.0)))
}

fn build_cloth(
    scene: &mut Scene,
    sheet_mesh: MeshId,
) -> Result<(Vec<Panel>, OrbitCamera), MoistureError> {
    let catalog_mat = simbiguity_materials::find("cotton")?;
    let mat = SheetMaterial::from_material(catalog_mat, 0.40e-3)?;
    let mut sheet =
        Sheet::new(GRID_SIZE, GRID_SIZE, 1.5e-3, mat)?.with_air(AmbientAir::new(22.0, 0.40)?)?;
    let (pw, ph) = sheet.physical_size();
    sheet.drip_solute(
        Vec2::new(pw * 0.5, ph * 0.5),
        1.6e-8,
        LiquidKind::Tea.concentration(),
        7.5e-3,
    )?;
    let panel = add_panel(
        scene,
        sheet_mesh,
        sheet,
        [0.0, 0.0],
        [0.34, 0.34],
        simbiguity_render::catalog_material("cotton", simbiguity_render::Finish::Raw, 0.0, 2)
            .with_roughness(0.95),
        LiquidKind::Tea.tint_rgb(),
        23,
    );
    Ok((vec![panel], overhead_camera(0.46, 56.0)))
}

fn build_glass(
    scene: &mut Scene,
    sheet_mesh: MeshId,
) -> Result<(Vec<Panel>, OrbitCamera), MoistureError> {
    let catalog_mat = simbiguity_materials::find("glass")?;
    let mat = SheetMaterial::from_material(catalog_mat, 0.40e-3)?;
    let mut sheet = Sheet::new(GRID_SIZE, GRID_SIZE, 1.5e-3, mat)?.with_air(AmbientAir::ROOM)?;
    let (pw, ph) = sheet.physical_size();
    sheet.drip_solute(
        Vec2::new(pw * 0.38, ph * 0.50),
        2.6e-8,
        LiquidKind::Tea.concentration() * 1.4,
        8.5e-3,
    )?;
    sheet.drip_solute(
        Vec2::new(pw * 0.65, ph * 0.46),
        1.8e-8,
        LiquidKind::Water.concentration(),
        7.0e-3,
    )?;
    let panel = add_panel(
        scene,
        sheet_mesh,
        sheet,
        [0.0, 0.0],
        [0.34, 0.34],
        simbiguity_render::catalog_material("glass", simbiguity_render::Finish::Raw, 0.0, 3)
            .with_transmission(0.0)
            .with_tint([0.38, 0.48, 0.49])
            .with_roughness(0.08),
        LiquidKind::Tea.tint_rgb(),
        37,
    );
    Ok((vec![panel], overhead_camera(0.46, 52.0)))
}

fn build_plaster(
    scene: &mut Scene,
    sheet_mesh: MeshId,
) -> Result<(Vec<Panel>, OrbitCamera), MoistureError> {
    let catalog_mat = simbiguity_materials::find("lime-plaster")?;
    let mat = SheetMaterial::from_material(catalog_mat, 0.45e-3)?;
    let warm_air = AmbientAir::WARM_DRY.with_mass_transfer_coeff(3.5e-8)?;
    let cold_air = AmbientAir::COLD_HUMID.with_mass_transfer_coeff(3.5e-8)?;
    let mut warm = Sheet::new(GRID_SIZE, GRID_SIZE, 2.0e-3, mat)?.with_air(warm_air)?;
    let mut cold = Sheet::new(GRID_SIZE, GRID_SIZE, 2.0e-3, mat)?.with_air(cold_air)?;
    warm.wet_uniform(0.85)?;
    cold.wet_uniform(0.85)?;
    let left = add_panel(
        scene,
        sheet_mesh,
        warm,
        [-0.175, 0.0],
        [0.30, 0.30],
        simbiguity_render::catalog_material("linen", simbiguity_render::Finish::Raw, 0.0, 4)
            .with_roughness(0.92),
        LiquidKind::Water.tint_rgb(),
        51,
    );
    let right = add_panel(
        scene,
        sheet_mesh,
        cold,
        [0.175, 0.0],
        [0.30, 0.30],
        simbiguity_render::catalog_material("linen", simbiguity_render::Finish::Raw, 0.0, 5)
            .with_roughness(0.92),
        LiquidKind::Water.tint_rgb(),
        51,
    );
    Ok((vec![left, right], overhead_camera(0.68, 56.0)))
}

#[allow(clippy::too_many_arguments)]
fn add_panel(
    scene: &mut Scene,
    sheet_mesh: MeshId,
    sheet: Sheet,
    center_xz: [f64; 2],
    size_xz: [f64; 2],
    dry_material: Material,
    tint_rgb: [f64; 3],
    seed: u32,
) -> Panel {
    let (w, h) = sheet.dimensions();
    let albedo_tex = scene.add_texture(Texture {
        width: w as u32,
        height: h as u32,
        pixels: vec![255; w * h * 4],
        srgb: true,
    });
    let rough_tex = scene.add_texture(Texture {
        width: w as u32,
        height: h as u32,
        pixels: vec![255; w * h * 4],
        srgb: false,
    });

    let mat = Material::textured(
        Maps {
            albedo: Some(albedo_tex),
            metal_rough: Some(rough_tex),
            normal: None,
            uv_scale: [1.0, 1.0],
            normal_strength: 1.0,
            ..Maps::NONE
        },
        1.0,
        0.0,
    );

    let transform = Mat4::translation(Vec3::new(center_xz[0], 0.0, center_xz[1]))
        * Mat4::scale(Vec3::new(size_xz[0], 1.0, size_xz[1]));
    scene.add_node(sheet_mesh, transform, mat);

    let mut grain = Vec::with_capacity(w * h);
    for y in 0..h {
        for x in 0..w {
            let h1 = hash01(x as u32, y as u32, seed);
            let streak = hash01((x / 3) as u32, y as u32, seed.wrapping_add(7));
            grain.push((h1 * 0.55 + streak * 0.45) * 2.0 - 1.0);
        }
    }

    Panel {
        sheet,
        center_xz,
        size_xz,
        albedo_tex,
        rough_tex,
        dry_material,
        tint_rgb,
        grain,
    }
}

/// Unit horizontal quad on `y = 0`, spanning `x ∈ [-0.5, 0.5]`, `z ∈ [-0.5, 0.5]`,
/// facing `+y` with UVs `(0, 0)` at `(-0.5, -0.5)` and `(1, 1)` at `(+0.5, +0.5)`.
pub(crate) fn unit_top_quad() -> Mesh {
    Mesh {
        vertices: vec![
            -0.5, 0.0, -0.5, 0.0, 1.0, 0.0, // 0: back-left
            -0.5, 0.0, 0.5, 0.0, 1.0, 0.0, // 1: front-left
            0.5, 0.0, 0.5, 0.0, 1.0, 0.0, // 2: front-right
            0.5, 0.0, -0.5, 0.0, 1.0, 0.0, // 3: back-right
        ],
        indices: vec![0, 1, 2, 0, 2, 3],
        surface: vec![
            0.0, 0.0, 1.0, 0.0, 0.0, 1.0, //
            0.0, 1.0, 1.0, 0.0, 0.0, 1.0, //
            1.0, 1.0, 1.0, 0.0, 0.0, 1.0, //
            1.0, 0.0, 1.0, 0.0, 0.0, 1.0, //
        ],
    }
}

fn overhead_camera(distance: f64, pitch_deg: f64) -> OrbitCamera {
    OrbitCamera {
        target: Vec3::new(0.0, 0.0, 0.0),
        yaw: 0.0,
        pitch: pitch_deg.to_radians(),
        distance,
        min_distance: 0.25,
        max_distance: 1.6,
        ..OrbitCamera::default()
    }
}

fn hash01(x: u32, y: u32, seed: u32) -> f64 {
    let mut v = x
        .wrapping_mul(0x9E37_79B9)
        .wrapping_add(y.wrapping_mul(0x85EB_CA6B))
        .wrapping_add(seed.wrapping_mul(0xC2B2_AE35));
    v ^= v >> 16;
    v = v.wrapping_mul(0x7FEB_352D);
    v ^= v >> 15;
    v = v.wrapping_mul(0x846C_A68B);
    v ^= v >> 16;
    f64::from(v) / 4_294_967_296.0
}
