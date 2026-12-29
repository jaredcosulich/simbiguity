//! Compile-time compact table storage and packing helpers for [`crate::compact`].
//!
//! Optical table flags and optional sub-table indices are packed into `u8` to
//! cut static data size while keeping exact `f64` values identical across
//! native and `wasm32` targets.

use crate::catalog::MATERIALS;
use crate::{Phase, DEFAULT_DIELECTRIC_IOR};

pub(crate) const NONE_IDX: u8 = u8::MAX;

pub(crate) type Real = f64;
pub(crate) type Unit = f64;

const fn to_real(v: f64) -> Real {
    v
}

const fn to_real3(v: [f64; 3]) -> [Real; 3] {
    v
}

const fn pack_unit(v: f64) -> Unit {
    v
}

const fn pack_unit3(v: [f64; 3]) -> [Unit; 3] {
    v
}

const fn pack_ior(v: f64) -> Unit {
    v
}

#[inline]
pub(crate) fn unpack_unit(v: Unit) -> f64 {
    v
}

#[inline]
pub(crate) fn unpack_unit3(v: [Unit; 3]) -> [f64; 3] {
    v
}

#[inline]
pub(crate) fn unpack_ior(v: Unit) -> f64 {
    v
}

#[inline]
pub(crate) fn from_real(v: Real) -> f64 {
    v
}

#[inline]
pub(crate) fn from_real3(v: [Real; 3]) -> [f64; 3] {
    v
}

const fn pack_flags(phase: Phase, metal: bool, has_look: bool) -> u8 {
    let p = match phase {
        Phase::Solid => 0,
        Phase::Liquid => 1,
        Phase::Gas => 2,
    };
    p | ((metal as u8) << 2) | ((has_look as u8) << 3)
}

#[derive(Clone, Copy)]
pub(crate) struct CompactOpticalRow {
    pub(crate) flags: u8,
    pub(crate) trans_idx: u8,
    pub(crate) layers_idx: u8,
    pub(crate) sss_idx: u8,
    pub(crate) porous_idx: u8,
    pub(crate) tex_idx: u8,
    pub(crate) opt_idx: u8,
    pub(crate) albedo: [Unit; 3],
    pub(crate) roughness: Unit,
    pub(crate) ior: Unit,
}

#[derive(Clone, Copy)]
pub(crate) struct CompactTrans {
    pub(crate) factor: Unit,
    pub(crate) attenuation_color: [Unit; 3],
    pub(crate) attenuation_distance: Real,
    pub(crate) dispersion: Real,
}

#[derive(Clone, Copy)]
pub(crate) struct CompactLayers {
    pub(crate) clearcoat: Unit,
    pub(crate) clearcoat_roughness: Unit,
    pub(crate) sheen_color: [Unit; 3],
    pub(crate) sheen_roughness: Unit,
    pub(crate) anisotropy: Real,
    pub(crate) anisotropy_rotation: Real,
}

#[derive(Clone, Copy)]
pub(crate) struct CompactSss {
    pub(crate) mean_free_path: [Real; 3],
    pub(crate) single_scatter_albedo: [Unit; 3],
    pub(crate) g: Real,
}

#[derive(Clone, Copy)]
pub(crate) struct CompactPorous {
    pub(crate) porosity: Unit,
    pub(crate) sorptivity: Real,
    pub(crate) saturated_moisture: Unit,
}

const EMPTY_ROW: CompactOpticalRow = CompactOpticalRow {
    flags: 0,
    trans_idx: NONE_IDX,
    layers_idx: NONE_IDX,
    sss_idx: NONE_IDX,
    porous_idx: NONE_IDX,
    tex_idx: NONE_IDX,
    opt_idx: NONE_IDX,
    albedo: [pack_unit(0.0); 3],
    roughness: pack_unit(0.0),
    ior: pack_ior(DEFAULT_DIELECTRIC_IOR),
};

const EMPTY_TRANS: CompactTrans = CompactTrans {
    factor: pack_unit(0.0),
    attenuation_color: [pack_unit(1.0); 3],
    attenuation_distance: 1.0,
    dispersion: 0.0,
};

const EMPTY_COMPACT_LAYERS: CompactLayers = CompactLayers {
    clearcoat: pack_unit(0.0),
    clearcoat_roughness: pack_unit(0.0),
    sheen_color: [pack_unit(0.0); 3],
    sheen_roughness: pack_unit(0.0),
    anisotropy: 0.0,
    anisotropy_rotation: 0.0,
};

const EMPTY_SSS: CompactSss = CompactSss {
    mean_free_path: [0.0; 3],
    single_scatter_albedo: [pack_unit(0.0); 3],
    g: 0.0,
};

const EMPTY_POROUS: CompactPorous = CompactPorous {
    porosity: pack_unit(0.0),
    sorptivity: 0.0,
    saturated_moisture: pack_unit(0.0),
};

pub(crate) const fn count_trans() -> usize {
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

pub(crate) const fn count_layers() -> usize {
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

pub(crate) const fn count_sss() -> usize {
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

pub(crate) const fn count_porous() -> usize {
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

pub(crate) const fn count_geology() -> usize {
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

pub(crate) const fn count_elastic() -> usize {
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

const fn count_tex() -> usize {
    let mut c = 0;
    let mut i = 0;
    while i < MATERIALS.len() {
        if let Some(look) = MATERIALS[i].look {
            if look.texture.is_some() {
                c += 1;
            }
        }
        i += 1;
    }
    c
}

const fn count_opt() -> usize {
    let mut c = 0;
    let mut i = 0;
    while i < MATERIALS.len() {
        if let Some(look) = MATERIALS[i].look {
            if look.optical_constants.is_some() {
                c += 1;
            }
        }
        i += 1;
    }
    c
}

pub(crate) const MAT_COUNT: usize = MATERIALS.len();
pub(crate) const TRANS_COUNT: usize = count_trans();
pub(crate) const LAYERS_COUNT: usize = count_layers();
pub(crate) const SSS_COUNT: usize = count_sss();
pub(crate) const POROUS_COUNT: usize = count_porous();
const TEX_COUNT: usize = count_tex();
const OPT_COUNT: usize = count_opt();
pub(crate) const GEOLOGY_COUNT: usize = count_geology();
pub(crate) const ELASTIC_COUNT: usize = count_elastic();

pub(crate) struct BuiltTables {
    pub(crate) ids: [&'static str; MAT_COUNT],
    pub(crate) rows: [CompactOpticalRow; MAT_COUNT],
    pub(crate) trans: [CompactTrans; TRANS_COUNT],
    pub(crate) layers: [CompactLayers; LAYERS_COUNT],
    pub(crate) sss: [CompactSss; SSS_COUNT],
    pub(crate) porous: [CompactPorous; POROUS_COUNT],
    pub(crate) tex: [&'static str; TEX_COUNT],
    pub(crate) opt: [&'static str; OPT_COUNT],
}

pub(crate) const fn build_optical_tables() -> BuiltTables {
    let mut ids = [""; MAT_COUNT];
    let mut rows = [EMPTY_ROW; MAT_COUNT];
    let mut trans = [EMPTY_TRANS; TRANS_COUNT];
    let mut layers = [EMPTY_COMPACT_LAYERS; LAYERS_COUNT];
    let mut sss = [EMPTY_SSS; SSS_COUNT];
    let mut porous = [EMPTY_POROUS; POROUS_COUNT];
    let mut tex = [""; TEX_COUNT];
    let mut opt = [""; OPT_COUNT];
    let mut ti = 0usize;
    let mut li = 0usize;
    let mut si = 0usize;
    let mut pi = 0usize;
    let mut txi = 0usize;
    let mut oi = 0usize;
    let mut i = 0usize;
    while i < MAT_COUNT {
        let m = &MATERIALS[i];
        ids[i] = m.id;
        let mut row = EMPTY_ROW;
        row.flags = pack_flags(m.phase, m.metal, m.look.is_some());
        if let Some(look) = m.look {
            row.albedo = pack_unit3(look.albedo.value);
            row.roughness = pack_unit(look.roughness.value);
            row.ior = pack_ior(match look.ior {
                Some(c) => c.value,
                None => DEFAULT_DIELECTRIC_IOR,
            });
            if let Some(t) = look.texture {
                tex[txi] = t;
                row.tex_idx = txi as u8;
                txi += 1;
            }
            if let Some(o) = look.optical_constants {
                opt[oi] = o;
                row.opt_idx = oi as u8;
                oi += 1;
            }
            if let Some(tr) = look.transmission {
                let disp = match tr.dispersion {
                    Some(d) => to_real(d.value),
                    None => 0.0,
                };
                trans[ti] = CompactTrans {
                    factor: pack_unit(tr.factor.value),
                    attenuation_color: pack_unit3(tr.attenuation_color.value),
                    attenuation_distance: to_real(tr.attenuation_distance.value),
                    dispersion: disp,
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
                layers[li] = CompactLayers {
                    clearcoat: pack_unit(cc),
                    clearcoat_roughness: pack_unit(ccr),
                    sheen_color: pack_unit3(sc),
                    sheen_roughness: pack_unit(sr),
                    anisotropy: to_real(an),
                    anisotropy_rotation: to_real(ar),
                };
                row.layers_idx = li as u8;
                li += 1;
            }
            if let Some(ss) = look.subsurface {
                sss[si] = CompactSss {
                    mean_free_path: to_real3(ss.mean_free_path.value),
                    single_scatter_albedo: pack_unit3(ss.single_scatter_albedo.value),
                    g: to_real(ss.g.value),
                };
                row.sss_idx = si as u8;
                si += 1;
            }
        }
        if let Some(p) = m.porous {
            porous[pi] = CompactPorous {
                porosity: pack_unit(p.porosity.value),
                sorptivity: to_real(p.sorptivity.value),
                saturated_moisture: pack_unit(p.saturated_moisture.value),
            };
            row.porous_idx = pi as u8;
            pi += 1;
        }
        rows[i] = row;
        i += 1;
    }
    BuiltTables {
        ids,
        rows,
        trans,
        layers,
        sss,
        porous,
        tex,
        opt,
    }
}

pub(crate) const TABLES: BuiltTables = build_optical_tables();

pub(crate) const fn build_geology_table() -> [(&'static str, Real, Real); GEOLOGY_COUNT] {
    let mut out = [("", 0.0 as Real, 0.0 as Real); GEOLOGY_COUNT];
    let mut gi = 0usize;
    let mut i = 0usize;
    while i < MAT_COUNT {
        if let Some(g) = MATERIALS[i].geology {
            out[gi] = (
                MATERIALS[i].id,
                to_real(g.erodibility.value),
                to_real(g.talus_angle.value),
            );
            gi += 1;
        }
        i += 1;
    }
    out
}

pub(crate) const GEOLOGY_TABLE: [(&str, Real, Real); GEOLOGY_COUNT] = build_geology_table();

pub(crate) const fn build_elastic_table() -> [(&'static str, f64, f64, f64); ELASTIC_COUNT] {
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

pub(crate) const ELASTIC_TABLE: [(&str, f64, f64, f64); ELASTIC_COUNT] = build_elastic_table();

#[cfg(test)]
mod tests {
    use super::*;

    /// Exercises `count_tex` and `count_opt` at runtime so coverage verifies
    /// their counts match the compile-time table dimensions.
    #[test]
    fn compact_table_counts_match_compiled_constants() {
        let tex_fn: fn() -> usize = count_tex;
        let opt_fn: fn() -> usize = count_opt;
        let tex = core::hint::black_box(tex_fn)();
        let opt = core::hint::black_box(opt_fn)();
        assert_eq!(tex, TEX_COUNT);
        assert_eq!(opt, OPT_COUNT);
        assert!(tex > 0 && opt > 0);
    }
}
