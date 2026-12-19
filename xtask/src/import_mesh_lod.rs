//! Geometry normalisation, LOD 0 decimation, multi-level QEM LOD chain
//! generation, and lowest-LOD physics collider export for [`crate::import_mesh`].

use simbiguity_geometry::{
    build_lowest_lod_collider, simplify_mesh, switch_pixels_for_error, SimplifyOptions, Transform,
    TriMesh,
};
use simbiguity_math::{Quat, Vec3};
use simbiguity_render::cull::DEFAULT_LOD_FADE_BAND;
use simbiguity_render::mesh::Mesh;
use simbiguity_render::sbmesh::{Model, ModelLod, Part};

use crate::import_mesh::{ImportOptions, ImportedLodInfo};

/// Applies optional uniform scale, target radius/height, and origin/floor
/// centring to `parts` before LOD generation.
pub(crate) fn normalize_parts(parts: Vec<Part>, opts: &ImportOptions) -> Vec<Part> {
    let base_scale = if opts.scale.is_finite() && opts.scale > 0.0 {
        opts.scale
    } else {
        1.0
    };
    if (base_scale - 1.0).abs() <= 1e-9
        && opts.target_radius_m.is_none()
        && opts.target_height_m.is_none()
        && !opts.floor_center
        && !opts.origin_center
    {
        return parts;
    }

    let mut temp_model = Model::new(parts);
    let b = temp_model.bounds();
    let ctr = (b.min + b.max) * 0.5;
    let cur_radius = ((b.max - b.min).length() * 0.5).max(1e-6);
    let cur_height = (b.max.y - b.min.y).max(1e-6);
    let scale = match (opts.target_radius_m, opts.target_height_m) {
        (Some(tr), _) if tr.is_finite() && tr > 0.0 => (tr / cur_radius) * base_scale,
        (_, Some(th)) if th.is_finite() && th > 0.0 => (th / cur_height) * base_scale,
        _ => base_scale,
    };
    let offset = if opts.origin_center {
        Vec3::new(-ctr.x, -ctr.y, -ctr.z)
    } else if opts.floor_center {
        Vec3::new(-ctr.x, -b.min.y, -ctr.z)
    } else {
        Vec3::ZERO
    };
    let tf = Transform {
        position: offset * scale,
        rotation: Quat::IDENTITY,
        scale: Vec3::new(scale, scale, scale),
    };
    for p in &mut temp_model.parts {
        let tm = p.mesh.to_trimesh().transformed(&tf);
        p.mesh = Mesh::from_trimesh(&tm);
    }
    temp_model.parts
}

/// Decimates ultra-dense photogrammetry scans down to `opts.max_lod0_triangles`
/// proportionally across parts while preserving boundaries.
pub(crate) fn decimate_lod0_parts(parts: &mut [Part], max_lod0_triangles: Option<usize>) {
    let Some(cap) = max_lod0_triangles else {
        return;
    };
    let total_tris: usize = parts.iter().map(|p| p.mesh.triangle_count()).sum();
    if total_tris <= cap || cap < 12 {
        return;
    }
    let ratio = (cap as f64) / (total_tris as f64);
    for p in parts {
        let pt = p.mesh.triangle_count();
        if pt <= 12 {
            continue;
        }
        let target = ((pt as f64) * ratio).round().max(12.0) as usize;
        let s = simplify_mesh(
            &p.mesh.to_trimesh(),
            SimplifyOptions {
                target_triangles: target,
                max_error_m: f64::INFINITY,
                preserve_boundaries: true,
            },
        );
        p.mesh = Mesh::from_trimesh(&s.mesh);
    }
}

/// Generates coherent multi-level QEM LOD stand-ins on `model` and returns the
/// per-LOD summary list (always starting with LOD 0).
pub(crate) fn generate_lod_chain(model: &mut Model, opts: &ImportOptions) -> Vec<ImportedLodInfo> {
    let mut lod_info = vec![ImportedLodInfo {
        level: 0,
        triangles: model.triangle_count(),
        vertices: model.vertex_count(),
        error_m: 0.0,
        below_pixels: None,
    }];
    if opts.lod_specs.is_empty() || model.triangle_count() == 0 {
        return lod_info;
    }

    let bounds = model.bounds();
    let radius = ((bounds.max - bounds.min).length() * 0.5).max(1e-4);
    let base_trimeshes: Vec<TriMesh> = model.parts.iter().map(|p| p.mesh.to_trimesh()).collect();
    let mut prev_tris = model.triangle_count();
    let mut prev_below = f64::INFINITY;

    for spec in &opts.lod_specs {
        let ratio = spec.ratio.clamp(0.01, 0.95);
        let mut lod_parts = Vec::with_capacity(model.parts.len());
        let mut max_err_m = 0.0_f64;
        let mut total_tris = 0usize;
        let mut total_verts = 0usize;

        for (pi, base_tm) in base_trimeshes.iter().enumerate() {
            let pt = base_tm.triangle_count();
            let target = ((pt as f64) * ratio)
                .round()
                .max((spec.min_triangles / model.parts.len().max(1)).max(8) as f64)
                as usize;
            let s = simplify_mesh(
                base_tm,
                SimplifyOptions {
                    target_triangles: target.min(pt),
                    max_error_m: f64::INFINITY,
                    preserve_boundaries: true,
                },
            );
            if s.error_m > max_err_m {
                max_err_m = s.error_m;
            }
            let mesh = Mesh::from_trimesh(&s.mesh);
            total_tris += mesh.triangle_count();
            total_verts += mesh.vertex_count();
            lod_parts.push(Part {
                mesh,
                material: model.parts[pi].material,
            });
        }

        if total_tris == 0 || total_tris >= prev_tris {
            continue;
        }
        let mut below =
            switch_pixels_for_error(radius, max_err_m, spec.max_error_px, DEFAULT_LOD_FADE_BAND);
        if below >= prev_below * 0.85 {
            below = prev_below * 0.5;
        }
        prev_tris = total_tris;
        prev_below = below;
        let level = model.lods.len() + 1;
        model.lods.push(ModelLod {
            below_pixels: below as f32,
            error_m: max_err_m as f32,
            parts: lod_parts,
        });
        lod_info.push(ImportedLodInfo {
            level,
            triangles: total_tris,
            vertices: total_verts,
            error_m: max_err_m,
            below_pixels: Some(below),
        });
    }
    lod_info
}

/// Builds a lightweight lowest-LOD physics collider on `model` when requested
/// and returns its triangle count.
pub(crate) fn generate_lowest_lod_collider(model: &mut Model, opts: &ImportOptions) -> usize {
    if !opts.generate_collider || model.triangle_count() == 0 {
        return 0;
    }
    let base_merged = model.to_format().merged();
    let lowest_merged = model.lods.last().map(|l| {
        let mut m = TriMesh::default();
        for p in &l.parts {
            m.append(&p.mesh.to_trimesh());
        }
        m
    });
    let max_col = if opts.max_collider_triangles > 0 {
        opts.max_collider_triangles
    } else {
        64
    };
    let col = match lowest_merged {
        Some(low) => build_lowest_lod_collider(&low, &[], max_col),
        None => build_lowest_lod_collider(&base_merged, &[], max_col),
    };
    let tris = col.triangle_count();
    model.collider = Some(col);
    tris
}
