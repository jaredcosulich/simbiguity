//! Garland–Heckbert Quadric Error Metric (QEM) edge-collapse simplification,
//! automatic LOD chain generation, and lowest-LOD collider construction.
//!
//! Operates on [`TriMesh`] in `#![no_std]` with zero external dependencies
//! and deterministic tie-breaking so offline imports and runtime tests produce
//! identical meshes and error bounds across platforms.

use alloc::vec::Vec;

use crate::trimesh::TriMesh;

mod collapse;
mod emit;
mod quadric;

pub use collapse::simplify_mesh;

/// Default fractional cross-fade band width around each LOD threshold (`±10%`).
const DEFAULT_FADE_BAND: f64 = 0.20;

/// Controls how [`simplify_mesh`] decimates a [`TriMesh`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SimplifyOptions {
    /// Target maximum triangle count (clamped to at least 4 triangles for
    /// closed volumes when possible).
    pub target_triangles: usize,
    /// Optional hard upper bound on geometric error (metres). Collapses whose
    /// estimated displacement exceeds this bound are skipped. `f64::INFINITY`
    /// disables the cap.
    pub max_error_m: f64,
    /// When `true`, adds perpendicular boundary-edge penalty planes so open
    /// silhouette edges and borders do not shrink inward.
    pub preserve_boundaries: bool,
}

impl Default for SimplifyOptions {
    fn default() -> SimplifyOptions {
        SimplifyOptions {
            target_triangles: 100,
            max_error_m: f64::INFINITY,
            preserve_boundaries: true,
        }
    }
}

/// Output of [`simplify_mesh`].
#[derive(Debug, Clone, PartialEq)]
pub struct SimplifiedMesh {
    /// The simplified triangle mesh, validated with unit normals and (when the
    /// input carried UVs) preserved UVs and recomputed tangents.
    pub mesh: TriMesh,
    /// Measured maximum Euclidean distance (metres) from every original vertex
    /// to the simplified surface.
    pub error_m: f64,
    /// Number of edge collapses executed.
    pub collapses: usize,
}

/// Specification for one level in an automatic LOD chain produced by
/// [`build_lod_chain`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LodSpec {
    /// Target triangle fraction relative to LOD 0 (e.g. `0.35`, `0.12`).
    pub ratio: f64,
    /// Lower floor on triangle count for this level so silhouettes stay solid.
    pub min_triangles: usize,
    /// Maximum allowed projected screen-space geometric error (pixels) when
    /// this level becomes active (default `1.0` px).
    pub max_error_px: f64,
}

/// One generated coarse LOD level with its measured world-space error and
/// screen-height switch threshold.
#[derive(Debug, Clone, PartialEq)]
pub struct GeneratedLod {
    /// Simplified triangle mesh for this level.
    pub mesh: TriMesh,
    /// Measured maximum geometric deviation from LOD 0, metres.
    pub error_m: f64,
    /// Projected bounding-sphere screen height (pixels) below which this level
    /// activates, guaranteeing screen-space error `<= max_error_px` even at
    /// the top edge of a dithered cross-fade band.
    pub below_pixels: f64,
}

/// Computes the screen-height threshold `below_pixels` (bounding-sphere
/// projected diameter in pixels) below which a simplified mesh with geometric
/// deviation `error_m` and bounding radius `radius_m` stays within
/// `max_error_px` pixels — including at the upper edge of a dithered
/// cross-fade band of width `fade_band`.
pub fn switch_pixels_for_error(
    radius_m: f64,
    error_m: f64,
    max_error_px: f64,
    fade_band: f64,
) -> f64 {
    if !(radius_m.is_finite() && radius_m > 0.0) {
        return 0.0;
    }
    let max_px = if max_error_px.is_finite() && max_error_px > 0.0 {
        max_error_px
    } else {
        1.0
    };
    let e = if error_m.is_finite() && error_m > 1e-9 {
        error_m
    } else {
        // Nearly zero geometric error (e.g. flat planar decimation): can switch
        // at a very large screen size while remaining sub-pixel.
        return 10_000.0;
    };
    let band_guard = 1.0 + 0.5 * fade_band.clamp(0.0, 0.9);
    // Conservative relation: `error_px = (e / (2 * r)) * screen_pixels` for
    // radius-based projection (and `<= (e / r) * screen_pixels` even for a
    // full-diameter error interpretation). Using `0.95 * max_px * (2 * r) / e`
    // divided by `band_guard` guarantees `<= max_px` at the cross-fade start;
    // using `0.95 * max_px * r / e` guarantees BOTH conventions stay <= max_px!
    (0.95 * max_px * radius_m / e) / band_guard
}

/// Builds a multi-level LOD chain from `mesh` according to `specs` (ordered
/// finest coarse level first to coarsest last).
///
/// Each level simplifies from `mesh` (so errors never compound ambiguously),
/// guarantees monotonic non-increasing `below_pixels` thresholds, and sizes
/// every threshold so screen-space geometric error stays `<= spec.max_error_px`
/// at and below the switch distance.
pub fn build_lod_chain(mesh: &TriMesh, specs: &[LodSpec]) -> Vec<GeneratedLod> {
    let base_tris = mesh.triangle_count();
    if base_tris == 0 || specs.is_empty() {
        return Vec::new();
    }
    let bounds = mesh.bounds();
    let radius = ((bounds.max - bounds.min).length() * 0.5).max(1e-4);

    let mut out: Vec<GeneratedLod> = Vec::with_capacity(specs.len());
    let mut prev_tris = base_tris;
    let mut prev_below = f64::INFINITY;

    for spec in specs {
        let ratio = spec.ratio.clamp(0.01, 0.95);
        let target = simbiguity_math::float::round((base_tris as f64) * ratio) as usize;
        let target = target.max(spec.min_triangles.max(4)).min(prev_tris);
        if target >= prev_tris {
            continue;
        }
        let simplified = simplify_mesh(
            mesh,
            SimplifyOptions {
                target_triangles: target,
                max_error_m: f64::INFINITY,
                preserve_boundaries: true,
            },
        );
        let actual_tris = simplified.mesh.triangle_count();
        if actual_tris == 0 || actual_tris >= prev_tris {
            continue;
        }
        let mut below = switch_pixels_for_error(
            radius,
            simplified.error_m,
            spec.max_error_px,
            DEFAULT_FADE_BAND,
        );
        // Keep thresholds strictly descending across the chain so every level
        // has a clean, non-inverted selection range.
        if below >= prev_below * 0.85 {
            below = prev_below * 0.5;
        }
        prev_tris = actual_tris;
        prev_below = below;
        out.push(GeneratedLod {
            mesh: simplified.mesh,
            error_m: simplified.error_m,
            below_pixels: below,
        });
    }
    out
}

/// Builds a lightweight physics collider [`TriMesh`] from the lowest LOD in
/// `lods` (or simplifies `base` directly to `max_triangles` when `lods` is
/// empty). Strips UVs/tangents because physics only uses positions, normals
/// and indices.
pub fn build_lowest_lod_collider(
    base: &TriMesh,
    lods: &[GeneratedLod],
    max_triangles: usize,
) -> TriMesh {
    let src = lods.last().map_or(base, |l| &l.mesh);
    let simplified = if src.triangle_count() > max_triangles.max(12) {
        simplify_mesh(
            src,
            SimplifyOptions {
                target_triangles: max_triangles.max(12),
                max_error_m: f64::INFINITY,
                preserve_boundaries: true,
            },
        )
        .mesh
    } else {
        src.clone()
    };
    TriMesh {
        positions: simplified.positions,
        normals: simplified.normals,
        uvs: Vec::new(),
        tangents: Vec::new(),
        lightmap_uvs: Vec::new(),
        indices: simplified.indices,
        materials: simplified.materials,
        palette: Vec::new(),
    }
}

#[cfg(test)]
#[path = "simplify_tests.rs"]
mod tests;
