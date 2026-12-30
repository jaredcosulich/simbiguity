//! Incremental `WGRF` binary delta packers (full-refit and sparse run-encoded
//! dirty-node refit) for [`super::gpu_pack`].

use alloc::vec::Vec;

use crate::trace::gpu_pack::{
    append_bvh_nodes, append_triangles, push_u32s, push_zeros, WGPT_REFIT_MAGIC, WGPT_VERSION,
    WGRF_FLAG_SPARSE,
};
use crate::trace::gpu_pack_shading::{append_area_lights, append_lights};
use crate::trace::scene::TraceScene;

/// Writes a little-endian `WGPT`/`WGRF` header slice into the beginning of `out`.
#[inline(never)]
pub(super) fn write_wgpt_header(out: &mut [u8], header: &[u32]) {
    for (i, &word) in header.iter().enumerate() {
        let bytes = word.to_le_bytes();
        let off = i * 4;
        if let Some(dst) = out.get_mut(off..off + 4) {
            dst.copy_from_slice(&bytes);
        }
    }
}

/// Finds the next contiguous `(start, count)` run in `sorted[cursor..]`
/// (skipping duplicates and indices `>= limit`, bridging gaps up to `max_gap`),
/// returning `(start, count, next_cursor)`. Zero heap allocation.
#[inline(never)]
pub(super) fn next_coalesced_run(
    sorted: &[u32],
    mut cursor: usize,
    limit: usize,
    max_gap: u32,
) -> Option<(u32, u32, usize)> {
    let max_idx = limit as u32;
    let mut start = None;
    let mut end = 0u32;
    while let Some(&idx) = sorted.get(cursor) {
        if idx >= max_idx {
            cursor += 1;
            continue;
        }
        match start {
            None => {
                start = Some(idx);
                end = idx;
            }
            Some(_) if idx <= end => {}
            Some(_) if idx - end <= max_gap + 1 => end = idx,
            Some(_) => break,
        }
        cursor += 1;
    }
    start.map(|s| (s, end - s + 1, cursor))
}

/// Serializes only the dynamic BVH, leaf-ordered triangles, analytic lights,
/// and sphere area lights of a refitted [`TraceScene`] into a compact
/// 16-byte-aligned `WGRF` delta packet (`80`-byte header + 4 dynamic sections),
/// avoiding re-packing and re-uploading static materials, Fresnel LUTs, `E_ss`,
/// and IES tables on animated frames.
#[inline(never)]
pub fn pack_trace_scene_refit(trace: &TraceScene) -> Vec<u8> {
    let bvh_nodes = trace.bvh().nodes();
    let bvh_order = trace.bvh().order();
    let casts_shadow = trace.casts_shadow();

    let mut out = Vec::new();
    push_zeros(&mut out, 20);

    let bvh_off = out.len();
    append_bvh_nodes(&mut out, bvh_nodes);

    let tri_off = out.len();
    append_triangles(
        &mut out,
        &trace.triangles,
        trace.tangents(),
        bvh_order,
        casts_shadow,
        trace.alpha_masks(),
    );

    let light_off = out.len();
    append_lights(
        &mut out,
        &trace.lights,
        &trace.projector_texture_ids,
        &trace.projector_textures,
    );

    let area_off = out.len();
    append_area_lights(&mut out, trace);

    let total_bytes = out.len();
    write_wgpt_header(
        &mut out,
        &[
            WGPT_REFIT_MAGIC,
            WGPT_VERSION,
            bvh_nodes.len() as u32,
            bvh_order.len() as u32,
            trace.materials.len() as u32,
            trace.lights.len() as u32,
            trace.area_lights.len() as u32,
            0,
            0,
            trace.ies_profiles.len() as u32,
            bvh_off as u32,
            tri_off as u32,
            0,
            light_off as u32,
            area_off as u32,
            0,
            0,
            0,
            total_bytes as u32,
            0,
        ],
    );
    out
}

#[inline(never)]
fn emit_sparse_runs(
    out: &mut Vec<u8>,
    dirty: &[u32],
    limit: usize,
    max_gap: u32,
    emit: &mut dyn FnMut(&mut Vec<u8>, usize, usize),
) -> (u32, u32) {
    let mut runs = 0u32;
    let mut total = 0u32;
    let mut cursor = 0usize;
    while let Some((start, count, next)) = next_coalesced_run(dirty, cursor, limit, max_gap) {
        cursor = next;
        runs += 1;
        total += count;
        push_u32s(out, &[start, count, 0, 0]);
        emit(out, start as usize, count as usize);
    }
    (runs, total)
}

/// Serializes only the dirty BVH node runs, dirty leaf-ordered triangle runs,
/// analytic lights, and sphere area lights into a sparse 16-byte-aligned
/// `WGRF` packet (`flags = WGRF_FLAG_SPARSE`), avoiding repacking and
/// re-uploading unchanged static geometry on animated frames (e.g. swaying
/// curtain or moving lamp).
#[inline(never)]
pub fn pack_trace_scene_refit_dirty(
    trace: &TraceScene,
    dirty_bvh_nodes: &[u32],
    dirty_tri_slots: &[u32],
) -> Vec<u8> {
    let bvh_nodes = trace.bvh().nodes();
    let bvh_order = trace.bvh().order();
    let casts_shadow = trace.casts_shadow();
    let tangents = trace.tangents();
    let alpha_masks = trace.alpha_masks();

    let mut out = Vec::new();
    push_zeros(&mut out, 20);

    let bvh_off = out.len();
    let (bvh_run_count, packed_bvh_count) = emit_sparse_runs(
        &mut out,
        dirty_bvh_nodes,
        bvh_nodes.len(),
        8,
        &mut |buf, s, c| {
            if let Some(slice) = bvh_nodes.get(s..s + c) {
                append_bvh_nodes(buf, slice);
            }
        },
    );

    let tri_off = out.len();
    let (tri_run_count, packed_tri_count) = emit_sparse_runs(
        &mut out,
        dirty_tri_slots,
        bvh_order.len(),
        4,
        &mut |buf, s, c| {
            if let Some(slice) = bvh_order.get(s..s + c) {
                append_triangles(
                    buf,
                    &trace.triangles,
                    tangents,
                    slice,
                    casts_shadow,
                    alpha_masks,
                );
            }
        },
    );

    let light_off = out.len();
    append_lights(
        &mut out,
        &trace.lights,
        &trace.projector_texture_ids,
        &trace.projector_textures,
    );

    let area_off = out.len();
    append_area_lights(&mut out, trace);

    let total_bytes = out.len();
    write_wgpt_header(
        &mut out,
        &[
            WGPT_REFIT_MAGIC,
            WGPT_VERSION,
            bvh_nodes.len() as u32,
            bvh_order.len() as u32,
            trace.materials.len() as u32,
            trace.lights.len() as u32,
            trace.area_lights.len() as u32,
            bvh_run_count,
            tri_run_count,
            trace.ies_profiles.len() as u32,
            bvh_off as u32,
            tri_off as u32,
            packed_bvh_count,
            light_off as u32,
            area_off as u32,
            packed_tri_count,
            0,
            0,
            total_bytes as u32,
            WGRF_FLAG_SPARSE,
        ],
    );
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::Mesh;
    use crate::scene::{LightSource, Material, Scene};
    use crate::trace::gpu_pack::pack_trace_scene_only;
    use simbiguity_math::{Mat4, Vec3};

    fn read_u32(buf: &[u8], off: usize) -> u32 {
        u32::from_le_bytes(buf[off..off + 4].try_into().unwrap())
    }

    fn collect_runs(sorted: &[u32], limit: usize, max_gap: u32) -> Vec<(u32, u32)> {
        let mut runs = Vec::new();
        let mut cursor = 0;
        while let Some((s, c, next)) = next_coalesced_run(sorted, cursor, limit, max_gap) {
            runs.push((s, c));
            cursor = next;
        }
        runs
    }

    /// `next_coalesced_run` handles empty input, deduplicates repeats, drops
    /// out-of-range indices, bridges gaps up to `max_gap`, and splits wider gaps.
    #[test]
    fn next_coalesced_run_merges_small_gaps_and_splits_large_ones() {
        assert!(collect_runs(&[], 10, 4).is_empty());
        assert!(collect_runs(&[10, 12], 10, 4).is_empty());
        assert_eq!(
            collect_runs(&[1, 1, 2, 5, 6, 20, 22, 99], 30, 3),
            alloc::vec![(1, 6), (20, 3)]
        );
        assert_eq!(
            collect_runs(&[0, 2, 4], 10, 0),
            alloc::vec![(0, 1), (2, 1), (4, 1)]
        );
    }

    /// Applying a sparse `WGRF` packet emitted by `pack_trace_scene_refit_dirty`
    /// onto an initial full `WGPT` buffer produces bit-identical BVH and triangle
    /// sections to a fresh full pack while transferring far fewer bytes.
    #[test]
    fn pack_trace_scene_refit_dirty_patches_full_buffer_bit_identically() {
        let mut scene = Scene::new();
        let cube = scene.add_mesh(Mesh::cuboid(Vec3::new(0.8, 0.8, 0.8)));
        for i in 0..8 {
            scene.add_node(
                cube,
                Mat4::translation(Vec3::new(f64::from(i) * 2.0, 0.4, 0.0)),
                Material::pbr([0.6, 0.6, 0.6], 0.7, 0.0),
            );
        }
        scene.lights.push(LightSource::Point {
            position: Vec3::new(4.0, 3.0, 0.0),
            lumens: 1200.0,
            range: 0.0,
            color: [1.0, 0.95, 0.9],
        });

        let mut trace = TraceScene::from_scene(&scene);
        let mut gpu_full = pack_trace_scene_only(&trace);

        // Move only node 0 out of 8.
        scene.nodes[0].transform = Mat4::translation(Vec3::new(-3.0, 1.4, 0.5));
        assert!(trace.refit_from_scene(&scene));
        assert!(!trace.last_dirty_bvh_nodes().is_empty());
        assert!(!trace.last_dirty_tri_slots().is_empty());

        let sparse = pack_trace_scene_refit_dirty(
            &trace,
            trace.last_dirty_bvh_nodes(),
            trace.last_dirty_tri_slots(),
        );
        let full_refit = pack_trace_scene_refit(&trace);
        let expected_full = pack_trace_scene_only(&trace);

        assert_eq!(read_u32(&sparse, 0), WGPT_REFIT_MAGIC);
        assert_eq!(read_u32(&sparse, 4), WGPT_VERSION);
        assert_eq!(read_u32(&sparse, 76), WGRF_FLAG_SPARSE);
        assert_eq!(read_u32(&sparse, 72) as usize, sparse.len());
        assert!(
            sparse.len() < full_refit.len(),
            "sparse WGRF ({}) must be smaller than full WGRF ({})",
            sparse.len(),
            full_refit.len()
        );
        for word_idx in [10, 11, 13, 14, 18] {
            assert_eq!(read_u32(&sparse, word_idx * 4) % 16, 0);
        }

        // Apply sparse BVH and triangle runs into the original GPU full buffer.
        let gpu_bvh_off = read_u32(&gpu_full, 40) as usize;
        let gpu_tri_off = read_u32(&gpu_full, 44) as usize;
        let bvh_runs = read_u32(&sparse, 28) as usize;
        let tri_runs = read_u32(&sparse, 32) as usize;
        let mut cursor = read_u32(&sparse, 40) as usize;
        for _ in 0..bvh_runs {
            let start = read_u32(&sparse, cursor) as usize;
            let count = read_u32(&sparse, cursor + 4) as usize;
            cursor += 16;
            let bytes = count * 32;
            gpu_full[gpu_bvh_off + start * 32..gpu_bvh_off + start * 32 + bytes]
                .copy_from_slice(&sparse[cursor..cursor + bytes]);
            cursor += bytes;
        }
        cursor = read_u32(&sparse, 44) as usize;
        for _ in 0..tri_runs {
            let start = read_u32(&sparse, cursor) as usize;
            let count = read_u32(&sparse, cursor + 4) as usize;
            cursor += 16;
            let bytes = count * 112;
            gpu_full[gpu_tri_off + start * 112..gpu_tri_off + start * 112 + bytes]
                .copy_from_slice(&sparse[cursor..cursor + bytes]);
            cursor += bytes;
        }

        let mat_off = read_u32(&expected_full, 48) as usize;
        assert_eq!(
            &gpu_full[gpu_bvh_off..mat_off],
            &expected_full[gpu_bvh_off..mat_off],
            "patched BVH + triangle storage must be bit-identical to full repack"
        );
    }
}
