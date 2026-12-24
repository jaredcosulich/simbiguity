//! Compact compile-time optical, porosity, and geology projections of
//! [`crate::catalog::MATERIALS`].
//!
//! Engines and render bridges that only need optical shading, open porosity,
//! or geological erodibility can query [`find_optical`] or [`find_geology`]
//! without linking the full mechanics, thermal, acoustic, granular, and
//! citation tables into their WebAssembly binaries. Every table here is
//! computed at compile time directly from [`crate::catalog::MATERIALS`], so
//! there is only one source of truth.

use crate::catalog::MATERIALS;
use crate::modifiers::{apply_finish, apply_wetness};
use crate::{in_range, Finish, MaterialError, Phase, Surface, DEFAULT_DIELECTRIC_IOR};

const NONE_IDX: u8 = u8::MAX;

/// Compact optical transmission values projected from [`crate::Transmission`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OpticalTransmission {
    /// Fraction of refracted light transmitted through the surface (`0..=1`).
    pub factor: f64,
    /// Linear RGB transmittance at [`Self::attenuation_distance`].
    pub attenuation_color: [f64; 3],
    /// Reference path length in metres.
    pub attenuation_distance: f64,
    /// Optional Cauchy dispersion coefficient `B` in `µm²`.
    pub dispersion: Option<f64>,
}

/// Compact layered-surface values projected from [`crate::Layers`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OpticalLayers {
    /// Clearcoat top-layer strength (`0..=1`).
    pub clearcoat: f64,
    /// Clearcoat perceptual roughness (`0..=1`).
    pub clearcoat_roughness: f64,
    /// Linear RGB microfibre sheen tint (`0..=1`).
    pub sheen_color: [f64; 3],
    /// Sheen perceptual roughness (`0..=1`).
    pub sheen_roughness: f64,
    /// Specular anisotropy strength (`-1..=1`).
    pub anisotropy: f64,
    /// Anisotropy direction from mesh tangent, radians.
    pub anisotropy_rotation: f64,
}

/// Compact subsurface scattering values projected from [`crate::Subsurface`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OpticalSubsurface {
    /// Diffusion mean free path `ℓ_d` per linear RGB channel, metres.
    pub mean_free_path: [f64; 3],
    /// Reduced single-scattering albedo `α'` per channel (`0..=1`).
    pub single_scatter_albedo: [f64; 3],
    /// Henyey–Greenstein phase asymmetry `g ∈ (-1, 1)`.
    pub g: f64,
}

/// Compact porosity values projected from [`crate::Porous`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OpticalPorous {
    /// Open porosity `φ` (`0..1`).
    pub porosity: f64,
    /// Capillary water sorptivity `S` in `m / √s`.
    pub sorptivity: f64,
    /// Saturated volumetric moisture content `θ_sat`.
    pub saturated_moisture: f64,
}

/// Optical, surface, and porosity view of one catalog material, projected at
/// compile time from [`crate::catalog::MATERIALS`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OpticalMaterial {
    /// Stable catalog id (e.g. `"oak"`).
    pub id: &'static str,
    /// Solid, liquid, or gas at room temperature.
    pub phase: Phase,
    /// Whether this material is a metal.
    pub metal: bool,
    /// Whether this entry defines optical [`crate::Look`] data.
    pub has_look: bool,
    /// Linear base colour `[r, g, b]` (`0..=1`).
    pub albedo: [f64; 3],
    /// Base perceptual roughness (`0..=1`).
    pub roughness: f64,
    /// Index of refraction (defaults to [`DEFAULT_DIELECTRIC_IOR`]).
    pub ior: f64,
    /// Optional procedural texture recipe key in `simbiguity-texture`.
    pub texture: Option<&'static str>,
    /// Optional key into `simbiguity_colour::metals::METALS`.
    pub optical_constants: Option<&'static str>,
    /// Optional transmission parameters.
    pub transmission: Option<OpticalTransmission>,
    /// Optional layered-surface parameters.
    pub layers: Option<OpticalLayers>,
    /// Optional subsurface scattering parameters.
    pub subsurface: Option<OpticalSubsurface>,
    /// Optional open-porosity parameters.
    pub porous: Option<OpticalPorous>,
}

impl OpticalMaterial {
    /// Evaluates this material's optical [`Surface`] under `finish` and
    /// `wetness` (`0..=1`), matching [`crate::Material::surface`] bit-for-bit on
    /// every optical field (with `friction: None`).
    pub fn surface(&self, finish: Finish, wetness: f64) -> Result<Surface, MaterialError> {
        if !self.has_look {
            return Err(MaterialError::NoData("look"));
        }
        let w = in_range(wetness, 0.0, 1.0, "wetness")?;
        let layers = self.layers.unwrap_or(EMPTY_LAYERS);
        let dry = Surface {
            albedo: self.albedo,
            roughness: self.roughness,
            friction: None,
            clearcoat: layers.clearcoat,
            clearcoat_roughness: layers.clearcoat_roughness,
            sheen_color: layers.sheen_color,
            sheen_roughness: layers.sheen_roughness,
            anisotropy: layers.anisotropy,
            anisotropy_rotation: layers.anisotropy_rotation,
        };
        if self.phase != Phase::Solid {
            return Ok(dry);
        }
        Ok(apply_wetness(apply_finish(dry, finish), w, self.metal))
    }
}

#[derive(Clone, Copy)]
struct CompactOpticalRow {
    id: &'static str,
    phase: Phase,
    metal: bool,
    has_look: bool,
    trans_idx: u8,
    layers_idx: u8,
    sss_idx: u8,
    porous_idx: u8,
    albedo: [f64; 3],
    roughness: f64,
    ior: f64,
    texture: Option<&'static str>,
    optical_constants: Option<&'static str>,
}

const EMPTY_ROW: CompactOpticalRow = CompactOpticalRow {
    id: "",
    phase: Phase::Solid,
    metal: false,
    has_look: false,
    trans_idx: NONE_IDX,
    layers_idx: NONE_IDX,
    sss_idx: NONE_IDX,
    porous_idx: NONE_IDX,
    albedo: [0.0; 3],
    roughness: 0.0,
    ior: DEFAULT_DIELECTRIC_IOR,
    texture: None,
    optical_constants: None,
};

const EMPTY_TRANS: OpticalTransmission = OpticalTransmission {
    factor: 0.0,
    attenuation_color: [1.0; 3],
    attenuation_distance: 1.0,
    dispersion: None,
};

const EMPTY_LAYERS: OpticalLayers = OpticalLayers {
    clearcoat: 0.0,
    clearcoat_roughness: 0.0,
    sheen_color: [0.0; 3],
    sheen_roughness: 0.0,
    anisotropy: 0.0,
    anisotropy_rotation: 0.0,
};

const EMPTY_SSS: OpticalSubsurface = OpticalSubsurface {
    mean_free_path: [0.0; 3],
    single_scatter_albedo: [0.0; 3],
    g: 0.0,
};

const EMPTY_POROUS: OpticalPorous = OpticalPorous {
    porosity: 0.0,
    sorptivity: 0.0,
    saturated_moisture: 0.0,
};

const fn count_trans() -> usize {
    let mut c = 0;
    let mut i = 0;
    while i < MATERIALS.len() {
        if let Some(look) = MATERIALS[i].look {
            if look.transmission.is_some() {
                c += 1;
            }
        }
        i += 1;
    }
    c
}

const fn count_layers() -> usize {
    let mut c = 0;
    let mut i = 0;
    while i < MATERIALS.len() {
        if let Some(look) = MATERIALS[i].look {
            if look.layers.is_some() {
                c += 1;
            }
        }
        i += 1;
    }
    c
}

const fn count_sss() -> usize {
    let mut c = 0;
    let mut i = 0;
    while i < MATERIALS.len() {
        if let Some(look) = MATERIALS[i].look {
            if look.subsurface.is_some() {
                c += 1;
            }
        }
        i += 1;
    }
    c
}

const fn count_porous() -> usize {
    let mut c = 0;
    let mut i = 0;
    while i < MATERIALS.len() {
        if MATERIALS[i].porous.is_some() {
            c += 1;
        }
        i += 1;
    }
    c
}

const fn count_geology() -> usize {
    let mut c = 0;
    let mut i = 0;
    while i < MATERIALS.len() {
        if MATERIALS[i].geology.is_some() {
            c += 1;
        }
        i += 1;
    }
    c
}

const fn count_elastic() -> usize {
    let mut c = 0;
    let mut i = 0;
    while i < MATERIALS.len() {
        if MATERIALS[i].mechanics.elastic.is_some() {
            c += 1;
        }
        i += 1;
    }
    c
}

const MAT_COUNT: usize = MATERIALS.len();
const TRANS_COUNT: usize = count_trans();
const LAYERS_COUNT: usize = count_layers();
const SSS_COUNT: usize = count_sss();
const POROUS_COUNT: usize = count_porous();
const GEOLOGY_COUNT: usize = count_geology();
const ELASTIC_COUNT: usize = count_elastic();

struct BuiltTables {
    rows: [CompactOpticalRow; MAT_COUNT],
    trans: [OpticalTransmission; TRANS_COUNT],
    layers: [OpticalLayers; LAYERS_COUNT],
    sss: [OpticalSubsurface; SSS_COUNT],
    porous: [OpticalPorous; POROUS_COUNT],
}

const fn build_optical_tables() -> BuiltTables {
    let mut rows = [EMPTY_ROW; MAT_COUNT];
    let mut trans = [EMPTY_TRANS; TRANS_COUNT];
    let mut layers = [EMPTY_LAYERS; LAYERS_COUNT];
    let mut sss = [EMPTY_SSS; SSS_COUNT];
    let mut porous = [EMPTY_POROUS; POROUS_COUNT];
    let mut ti = 0usize;
    let mut li = 0usize;
    let mut si = 0usize;
    let mut pi = 0usize;
    let mut i = 0usize;
    while i < MAT_COUNT {
        let m = &MATERIALS[i];
        let mut row = EMPTY_ROW;
        row.id = m.id;
        row.phase = m.phase;
        row.metal = m.metal;
        if let Some(look) = m.look {
            row.has_look = true;
            row.albedo = look.albedo.value;
            row.roughness = look.roughness.value;
            row.ior = match look.ior {
                Some(c) => c.value,
                None => DEFAULT_DIELECTRIC_IOR,
            };
            row.texture = look.texture;
            row.optical_constants = look.optical_constants;
            if let Some(tr) = look.transmission {
                trans[ti] = OpticalTransmission {
                    factor: tr.factor.value,
                    attenuation_color: tr.attenuation_color.value,
                    attenuation_distance: tr.attenuation_distance.value,
                    dispersion: match tr.dispersion {
                        Some(d) => Some(d.value),
                        None => None,
                    },
                };
                row.trans_idx = ti as u8;
                ti += 1;
            }
            if let Some(ly) = look.layers {
                let (cc, ccr) = match ly.clearcoat {
                    Some(c) => (c.strength.value, c.roughness.value),
                    None => (0.0, 0.0),
                };
                let (sc, sr) = match ly.sheen {
                    Some(s) => (s.color.value, s.roughness.value),
                    None => ([0.0; 3], 0.0),
                };
                let (an, ar) = match ly.anisotropy {
                    Some(a) => (a.strength.value, a.direction.value),
                    None => (0.0, 0.0),
                };
                layers[li] = OpticalLayers {
                    clearcoat: cc,
                    clearcoat_roughness: ccr,
                    sheen_color: sc,
                    sheen_roughness: sr,
                    anisotropy: an,
                    anisotropy_rotation: ar,
                };
                row.layers_idx = li as u8;
                li += 1;
            }
            if let Some(ss) = look.subsurface {
                sss[si] = OpticalSubsurface {
                    mean_free_path: ss.mean_free_path.value,
                    single_scatter_albedo: ss.single_scatter_albedo.value,
                    g: ss.g.value,
                };
                row.sss_idx = si as u8;
                si += 1;
            }
        }
        if let Some(p) = m.porous {
            porous[pi] = OpticalPorous {
                porosity: p.porosity.value,
                sorptivity: p.sorptivity.value,
                saturated_moisture: p.saturated_moisture.value,
            };
            row.porous_idx = pi as u8;
            pi += 1;
        }
        rows[i] = row;
        i += 1;
    }
    BuiltTables {
        rows,
        trans,
        layers,
        sss,
        porous,
    }
}

const TABLES: BuiltTables = build_optical_tables();

const fn build_geology_table() -> [(&'static str, f64, f64); GEOLOGY_COUNT] {
    let mut out = [("", 0.0, 0.0); GEOLOGY_COUNT];
    let mut gi = 0usize;
    let mut i = 0usize;
    while i < MAT_COUNT {
        if let Some(g) = MATERIALS[i].geology {
            out[gi] = (MATERIALS[i].id, g.erodibility.value, g.talus_angle.value);
            gi += 1;
        }
        i += 1;
    }
    out
}

const GEOLOGY_TABLE: [(&str, f64, f64); GEOLOGY_COUNT] = build_geology_table();

const fn build_elastic_table() -> [(&'static str, f64, f64, f64); ELASTIC_COUNT] {
    let mut out = [("", 0.0, 0.0, 0.0); ELASTIC_COUNT];
    let mut ei = 0usize;
    let mut i = 0usize;
    while i < MAT_COUNT {
        if let Some(el) = MATERIALS[i].mechanics.elastic {
            out[ei] = (
                MATERIALS[i].id,
                el.youngs_modulus.value,
                MATERIALS[i].mechanics.density.value,
                el.loss_factor.value,
            );
            ei += 1;
        }
        i += 1;
    }
    out
}

const ELASTIC_TABLE: [(&str, f64, f64, f64); ELASTIC_COUNT] = build_elastic_table();

/// Looks up the compact optical and porosity view of catalog material `id`,
/// avoiding linking the full mechanics/thermal/acoustic/citation tables into
/// renderer-only WebAssembly binaries.
pub fn find_optical(id: &str) -> Result<OpticalMaterial, MaterialError> {
    for row in &TABLES.rows {
        if row.id == id {
            return Ok(OpticalMaterial {
                id: row.id,
                phase: row.phase,
                metal: row.metal,
                has_look: row.has_look,
                albedo: row.albedo,
                roughness: row.roughness,
                ior: row.ior,
                texture: row.texture,
                optical_constants: row.optical_constants,
                transmission: (row.trans_idx != NONE_IDX)
                    .then(|| TABLES.trans[usize::from(row.trans_idx)]),
                layers: (row.layers_idx != NONE_IDX)
                    .then(|| TABLES.layers[usize::from(row.layers_idx)]),
                subsurface: (row.sss_idx != NONE_IDX).then(|| TABLES.sss[usize::from(row.sss_idx)]),
                porous: (row.porous_idx != NONE_IDX)
                    .then(|| TABLES.porous[usize::from(row.porous_idx)]),
            });
        }
    }
    Err(MaterialError::UnknownMaterial)
}

/// Looks up `(erodibility, talus_angle_rad)` for a geological catalog material
/// without linking the full material catalog table.
pub fn find_geology(id: &str) -> Result<(f64, f64), MaterialError> {
    for &(gid, erodibility, talus) in &GEOLOGY_TABLE {
        if gid == id {
            return Ok((erodibility, talus));
        }
    }
    Err(MaterialError::UnknownMaterial)
}

/// Looks up `(youngs_modulus_pa, density_kg_m3, loss_factor)` for a catalog
/// material with elastic data without linking the full material catalog table.
pub fn find_elastic_mechanics(id: &str) -> Result<(f64, f64, f64), MaterialError> {
    for &(eid, youngs_modulus, density, loss_factor) in &ELASTIC_TABLE {
        if eid == id {
            return Ok((youngs_modulus, density, loss_factor));
        }
    }
    for row in &TABLES.rows {
        if row.id == id {
            return Err(MaterialError::NoData("elastic"));
        }
    }
    Err(MaterialError::UnknownMaterial)
}

/// Number of entries in [`crate::catalog::all`], without linking the full table.
pub const fn catalog_len() -> usize {
    MATERIALS.len()
}

const CATALOG_IDS: [&str; MATERIALS.len()] = {
    let mut out = [""; MATERIALS.len()];
    let mut i = 0;
    while i < MATERIALS.len() {
        out[i] = MATERIALS[i].id;
        i += 1;
    }
    out
};

/// Returns the catalog id at `index` inside [`crate::catalog::all`], without
/// linking the full material table into WebAssembly binaries.
pub fn catalog_id(index: usize) -> Option<&'static str> {
    CATALOG_IDS.get(index).copied()
}

/// Returns the stable index of material `id` inside [`crate::catalog::all`],
/// without linking the full material table into WebAssembly binaries.
pub fn catalog_index(id: &str) -> Option<usize> {
    CATALOG_IDS.iter().position(|&entry| entry == id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog;
    use crate::modifiers::Finish;

    /// Verifies `find_optical`, `find_geology`, `find_elastic_mechanics`, and
    /// `OpticalMaterial::surface` agree with the full `MATERIALS` catalog on
    /// every entry and return expected errors on unknown or missing-data ids.
    #[test]
    fn compact_projections_match_full_catalog() {
        assert_eq!(catalog_len(), catalog::all().len());
        assert_eq!(catalog_id(catalog_len()), None);
        assert_eq!(catalog_index("nonexistent-id"), None);
        for (i, mat) in catalog::all().iter().enumerate() {
            assert_eq!(catalog_id(i), Some(mat.id));
            assert_eq!(catalog_index(mat.id), Some(i));
            let opt = find_optical(mat.id).expect("every catalog material has compact optical row");
            assert_eq!(opt.id, mat.id);
            assert_eq!(opt.phase, mat.phase);
            assert_eq!(opt.metal, mat.metal);
            assert_eq!(opt.has_look, mat.look.is_some());
            if let Some(look) = &mat.look {
                assert_eq!(opt.albedo, look.albedo.value);
                assert_eq!(opt.roughness, look.roughness.value);
                assert_eq!(
                    opt.ior,
                    look.ior.map_or(DEFAULT_DIELECTRIC_IOR, |c| c.value)
                );
                for finish in [
                    Finish::Raw,
                    Finish::Polished,
                    Finish::Varnished,
                    Finish::Worn,
                ] {
                    let mut want = mat.surface(finish, 0.25).expect("full surface");
                    want.friction = None;
                    assert_eq!(opt.surface(finish, 0.25).expect("compact surface"), want);
                }
            } else {
                assert_eq!(
                    opt.surface(Finish::Raw, 0.0),
                    Err(MaterialError::NoData("look"))
                );
            }
            if let Some(g) = &mat.geology {
                assert_eq!(
                    find_geology(mat.id),
                    Ok((g.erodibility.value, g.talus_angle.value))
                );
            }
            if let Some(el) = &mat.mechanics.elastic {
                assert_eq!(
                    find_elastic_mechanics(mat.id),
                    Ok((
                        el.youngs_modulus.value,
                        mat.mechanics.density.value,
                        el.loss_factor.value
                    ))
                );
            } else {
                assert_eq!(
                    find_elastic_mechanics(mat.id),
                    Err(MaterialError::NoData("elastic"))
                );
            }
        }
        assert_eq!(
            find_optical("nonexistent-id"),
            Err(MaterialError::UnknownMaterial)
        );
        assert_eq!(
            find_geology("nonexistent-id"),
            Err(MaterialError::UnknownMaterial)
        );
        assert_eq!(
            find_elastic_mechanics("nonexistent-id"),
            Err(MaterialError::UnknownMaterial)
        );
        let oak = find_optical("oak").expect("oak");
        assert_eq!(
            oak.surface(Finish::Raw, 2.0),
            Err(MaterialError::InvalidParameter("wetness"))
        );
    }

    /// Exercises the `const fn` compact-table builders and counters at runtime
    /// so they stay covered and agree with the compile-time constants.
    #[test]
    fn runtime_compact_table_builders_match_constants() {
        let f_trans: fn() -> usize = count_trans;
        let f_layers: fn() -> usize = count_layers;
        let f_sss: fn() -> usize = count_sss;
        let f_porous: fn() -> usize = count_porous;
        let f_geology: fn() -> usize = count_geology;
        let f_elastic: fn() -> usize = count_elastic;
        assert_eq!(core::hint::black_box(f_trans)(), TRANS_COUNT);
        assert_eq!(core::hint::black_box(f_layers)(), LAYERS_COUNT);
        assert_eq!(core::hint::black_box(f_sss)(), SSS_COUNT);
        assert_eq!(core::hint::black_box(f_porous)(), POROUS_COUNT);
        assert_eq!(core::hint::black_box(f_geology)(), GEOLOGY_COUNT);
        assert_eq!(core::hint::black_box(f_elastic)(), ELASTIC_COUNT);

        let f_opt: fn() -> BuiltTables = build_optical_tables;
        let built = core::hint::black_box(f_opt)();
        assert_eq!(built.rows.len(), MAT_COUNT);
        assert_eq!(built.trans.len(), TRANS_COUNT);
        assert_eq!(built.layers.len(), LAYERS_COUNT);
        assert_eq!(built.sss.len(), SSS_COUNT);
        assert_eq!(built.porous.len(), POROUS_COUNT);

        let f_geo: fn() -> [(&'static str, f64, f64); GEOLOGY_COUNT] = build_geology_table;
        let geo = core::hint::black_box(f_geo)();
        assert_eq!(geo.len(), GEOLOGY_COUNT);
        assert_eq!(geo[0].0, GEOLOGY_TABLE[0].0);

        type ElasticTable = [(&'static str, f64, f64, f64); ELASTIC_COUNT];
        let f_el: fn() -> ElasticTable = build_elastic_table;
        let el = core::hint::black_box(f_el)();
        assert_eq!(el.len(), ELASTIC_COUNT);
        assert_eq!(el[0].0, ELASTIC_TABLE[0].0);
    }
}
