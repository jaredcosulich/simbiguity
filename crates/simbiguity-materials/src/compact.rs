//! Compact compile-time optical, porosity, and geology projections of
//! [`crate::catalog::MATERIALS`].
//!
//! Engines and render bridges that only need optical shading, open porosity,
//! or geological erodibility can query [`find_optical`] or [`find_geology`]
//! without linking the full mechanics, thermal, acoustic, granular, and
//! citation tables into their WebAssembly binaries. Every table here is
//! computed at compile time directly from [`crate::catalog::MATERIALS`], so
//! there is only one source of truth.

#[path = "compact_tables.rs"]
mod compact_tables;

use crate::catalog::MATERIALS;
use crate::modifiers::{apply_finish, apply_wetness};
use crate::{in_range, Finish, MaterialError, Phase, Surface};
use compact_tables::{
    from_real, from_real3, unpack_ior, unpack_unit, unpack_unit3, ELASTIC_TABLE, GEOLOGY_TABLE,
    NONE_IDX, TABLES,
};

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
    /// Index of refraction (defaults to [`crate::DEFAULT_DIELECTRIC_IOR`]).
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

const EMPTY_LAYERS: OpticalLayers = OpticalLayers {
    clearcoat: 0.0,
    clearcoat_roughness: 0.0,
    sheen_color: [0.0; 3],
    sheen_roughness: 0.0,
    anisotropy: 0.0,
    anisotropy_rotation: 0.0,
};

/// Looks up the compact optical and porosity view of catalog material `id`,
/// avoiding linking the full mechanics/thermal/acoustic/citation tables into
/// renderer-only WebAssembly binaries.
pub fn find_optical(id: &str) -> Result<OpticalMaterial, MaterialError> {
    for (&entry_id, &row) in TABLES.ids.iter().zip(TABLES.rows.iter()) {
        if entry_id != id {
            continue;
        }
        let phase = match row.flags & 3 {
            1 => Phase::Liquid,
            2 => Phase::Gas,
            _ => Phase::Solid,
        };
        return Ok(OpticalMaterial {
            id: entry_id,
            phase,
            metal: (row.flags & 4) != 0,
            has_look: (row.flags & 8) != 0,
            albedo: unpack_unit3(row.albedo),
            roughness: unpack_unit(row.roughness),
            ior: unpack_ior(row.ior),
            texture: (row.tex_idx != NONE_IDX).then(|| TABLES.tex[usize::from(row.tex_idx)]),
            optical_constants: (row.opt_idx != NONE_IDX)
                .then(|| TABLES.opt[usize::from(row.opt_idx)]),
            transmission: (row.trans_idx != NONE_IDX).then(|| {
                let t = TABLES.trans[usize::from(row.trans_idx)];
                OpticalTransmission {
                    factor: unpack_unit(t.factor),
                    attenuation_color: unpack_unit3(t.attenuation_color),
                    attenuation_distance: from_real(t.attenuation_distance),
                    dispersion: (t.dispersion > 0.0).then(|| from_real(t.dispersion)),
                }
            }),
            layers: (row.layers_idx != NONE_IDX).then(|| {
                let l = TABLES.layers[usize::from(row.layers_idx)];
                OpticalLayers {
                    clearcoat: unpack_unit(l.clearcoat),
                    clearcoat_roughness: unpack_unit(l.clearcoat_roughness),
                    sheen_color: unpack_unit3(l.sheen_color),
                    sheen_roughness: unpack_unit(l.sheen_roughness),
                    anisotropy: from_real(l.anisotropy),
                    anisotropy_rotation: from_real(l.anisotropy_rotation),
                }
            }),
            subsurface: (row.sss_idx != NONE_IDX).then(|| {
                let s = TABLES.sss[usize::from(row.sss_idx)];
                OpticalSubsurface {
                    mean_free_path: from_real3(s.mean_free_path),
                    single_scatter_albedo: unpack_unit3(s.single_scatter_albedo),
                    g: from_real(s.g),
                }
            }),
            porous: (row.porous_idx != NONE_IDX).then(|| {
                let p = TABLES.porous[usize::from(row.porous_idx)];
                OpticalPorous {
                    porosity: unpack_unit(p.porosity),
                    sorptivity: from_real(p.sorptivity),
                    saturated_moisture: unpack_unit(p.saturated_moisture),
                }
            }),
        });
    }
    Err(MaterialError::UnknownMaterial)
}

/// Looks up `(erodibility, talus_angle_rad)` for a geological catalog material
/// without linking the full material catalog table.
pub fn find_geology(id: &str) -> Result<(f64, f64), MaterialError> {
    for &(gid, erodibility, talus) in &GEOLOGY_TABLE {
        if gid == id {
            return Ok((from_real(erodibility), from_real(talus)));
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
    if catalog_index(id).is_some() {
        return Err(MaterialError::NoData("elastic"));
    }
    Err(MaterialError::UnknownMaterial)
}

/// Number of entries in [`crate::catalog::all`], without linking the full table.
pub const fn catalog_len() -> usize {
    MATERIALS.len()
}

/// Returns the catalog id at `index` inside [`crate::catalog::all`], without
/// linking the full material table into WebAssembly binaries.
pub fn catalog_id(index: usize) -> Option<&'static str> {
    TABLES.ids.get(index).copied()
}

/// Returns the stable index of material `id` inside [`crate::catalog::all`],
/// without linking the full material table into WebAssembly binaries.
pub fn catalog_index(id: &str) -> Option<usize> {
    TABLES.ids.iter().position(|&entry| entry == id)
}

#[cfg(test)]
mod tests {
    use super::compact_tables::{
        build_elastic_table, build_geology_table, build_optical_tables, count_elastic,
        count_geology, count_layers, count_porous, count_sss, count_trans, BuiltTables,
        ELASTIC_COUNT, GEOLOGY_COUNT, LAYERS_COUNT, MAT_COUNT, POROUS_COUNT, SSS_COUNT,
        TRANS_COUNT,
    };
    use super::*;
    use crate::catalog;
    use crate::modifiers::Finish;
    use crate::DEFAULT_DIELECTRIC_IOR;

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
                assert_eq!(
                    opt.subsurface,
                    look.subsurface.map(|s| OpticalSubsurface {
                        mean_free_path: s.mean_free_path.value,
                        single_scatter_albedo: s.single_scatter_albedo.value,
                        g: s.g.value,
                    })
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
