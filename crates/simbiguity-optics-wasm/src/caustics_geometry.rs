//! Procedural 3D basin geometry, shoreline rocks, and animated optical water
//! sheet meshes for `simbiguity-optics-wasm`.

use alloc::vec;
use alloc::vec::Vec;
use simbiguity_math::{float, Mat4, Quat, Vec3};
use simbiguity_render::{Maps, Material, Mesh, MeshId, NodeId, Scene, TextureId};

/// Water surface grid resolution per side (`WATER_RES × WATER_RES` vertices on top).
pub(crate) const WATER_RES: usize = 64;

/// Visual vertical exaggeration for 3D water wave relief so shallow pool ripples
/// catch crisp sunlight glints in perspective without distorting optics.
pub(crate) const VISUAL_WAVE_SCALE: f64 = 2.0;

/// Freeboard height of pool coping above mean water level (`y = 0`), metres.
pub(crate) const COPING_HEIGHT: f64 = 0.09;

/// Width of each stone coping slab framing the pool rim, metres.
pub(crate) const COPING_WIDTH: f64 = 0.24;

/// Outer courtyard / riverbank apron width around the basin, metres.
pub(crate) const APRON_WIDTH: f64 = 8.0;

/// Placement & base tint metadata for one 3D submerged river cobble.
pub(crate) type CreekStoneRecord = (NodeId, f64, f64, f64, f64, f64, f64, [f32; 3]);

/// Shared stone palette used by submerged river cobbles and shoreline boulders.
const STONE_PALETTES: [[f32; 3]; 6] = [
    [0.54, 0.46, 0.36], // warm sunlit sandstone
    [0.36, 0.38, 0.40], // river slate cobble
    [0.62, 0.49, 0.33], // golden ochre pebble
    [0.42, 0.41, 0.34], // weathered river basalt
    [0.56, 0.40, 0.31], // terracotta river stone
    [0.48, 0.50, 0.46], // pale quartz-grey stone
];

/// Simple deterministic LCG returning `[0, 1)`.
fn next_rng(state: &mut u64) -> f64 {
    *state = state
        .wrapping_mul(6364136223846793005)
        .wrapping_add(1442695040888963407);
    ((*state >> 11) as f64) * (1.0 / ((1u64 << 53) as f64))
}

/// Outlined TRS matrix builder (`T * R_y(yaw) * S`) shared by basin walls,
/// river cobbles, and shoreline boulders so `Mat4::mul` is not duplicated at
/// every call site in WASM builds.
#[cfg_attr(target_arch = "wasm32", inline(never))]
pub(crate) fn trs_yaw(pos: Vec3, yaw: f64, scale: Vec3) -> Mat4 {
    Mat4::translation(pos)
        * Mat4::rotation(Quat::from_axis_angle(Vec3::Y, yaw))
        * Mat4::scale(scale)
}

/// Outlined node-at-position helper so repeated `Mat4::translation` +
/// `Scene::add_node` setup calls do not bloat WASM code size.
#[cfg_attr(target_arch = "wasm32", inline(never))]
pub(crate) fn add_node_at(scene: &mut Scene, mesh: MeshId, pos: Vec3, mat: Material) -> NodeId {
    scene.add_node(mesh, Mat4::translation(pos), mat)
}

/// Outlined textured-material builder shared by basin, deck, creek, and ladder
/// setup so `Material::textured` struct initialization is not repeated inline.
#[cfg_attr(target_arch = "wasm32", inline(never))]
pub(crate) fn make_mat(
    albedo: Option<TextureId>,
    normal: Option<TextureId>,
    normal_strength: f32,
    uv_scale: [f32; 2],
    roughness: f32,
    metallic: f32,
) -> Material {
    Material::textured(
        Maps {
            albedo,
            normal,
            normal_strength,
            uv_scale,
            ..Maps::NONE
        },
        roughness,
        metallic,
    )
}

#[cfg_attr(target_arch = "wasm32", inline(never))]
fn make_quad(vertices: [f32; 24], indices: [u32; 6]) -> Mesh {
    Mesh {
        vertices: vertices.to_vec(),
        indices: indices.to_vec(),
        surface: vec![
            0.0, 0.0, 1.0, 0.0, 0.0, 1.0, //
            1.0, 0.0, 1.0, 0.0, 0.0, 1.0, //
            1.0, 1.0, 1.0, 0.0, 0.0, 1.0, //
            0.0, 1.0, 1.0, 0.0, 0.0, 1.0,
        ],
    }
}

/// Builds a horizontal XZ quad centred on the origin facing +Y with UVs `[0, 1]²`.
pub(crate) fn build_xz_quad(w: f64, d: f64) -> Mesh {
    let hw = (w * 0.5) as f32;
    let hd = (d * 0.5) as f32;
    make_quad(
        [
            -hw, 0.0, -hd, 0.0, 1.0, 0.0, //
            hw, 0.0, -hd, 0.0, 1.0, 0.0, //
            hw, 0.0, hd, 0.0, 1.0, 0.0, //
            -hw, 0.0, hd, 0.0, 1.0, 0.0,
        ],
        [0, 3, 2, 0, 2, 1],
    )
}

/// Builds a vertical XY quad centred on the origin facing +Z with UVs `[0, 1]²`.
pub(crate) fn build_xy_quad(w: f64, h: f64) -> Mesh {
    let hw = (w * 0.5) as f32;
    let hh = (h * 0.5) as f32;
    make_quad(
        [
            -hw, -hh, 0.0, 0.0, 0.0, 1.0, //
            hw, -hh, 0.0, 0.0, 0.0, 1.0, //
            hw, hh, 0.0, 0.0, 0.0, 1.0, //
            -hw, hh, 0.0, 0.0, 0.0, 1.0,
        ],
        [0, 1, 2, 0, 2, 3],
    )
}

/// Builds travertine coping slabs, sunlit courtyard patio strips, and the
/// brushed-chrome pool ladder, returning `(coping_nodes, ladder_nodes, apron_long, apron_side)`.
pub(crate) fn build_pool_architecture(
    scene: &mut Scene,
    span: f64,
    coping_tex_id: TextureId,
) -> (Vec<NodeId>, Vec<NodeId>, MeshId, MeshId) {
    let half = span * 0.5;
    let mut coping_nodes = Vec::new();
    let coping_mat = make_mat(Some(coping_tex_id), None, 1.0, [2.5, 1.0], 0.64, 0.0);
    let long_len = span + 2.0 * COPING_WIDTH;
    let slab_long = scene.add_mesh(Mesh::rounded_cuboid(
        Vec3::new(long_len, 0.07, COPING_WIDTH),
        0.014,
        3,
    ));
    let slab_side = scene.add_mesh(Mesh::rounded_cuboid(
        Vec3::new(COPING_WIDTH, 0.07, span),
        0.014,
        3,
    ));
    let coping_y = COPING_HEIGHT + 0.025;
    let rim_off = half + COPING_WIDTH * 0.5 - 0.01;
    for &(mesh, pos) in &[
        (slab_long, Vec3::new(0.0, coping_y, -rim_off)),
        (slab_long, Vec3::new(0.0, coping_y, rim_off)),
        (slab_side, Vec3::new(-rim_off, coping_y, 0.0)),
        (slab_side, Vec3::new(rim_off, coping_y, 0.0)),
    ] {
        coping_nodes.push(add_node_at(scene, mesh, pos, coping_mat));
    }

    let outer_span = long_len + 2.0 * APRON_WIDTH;
    let apron_long = scene.add_mesh(Mesh::cuboid(Vec3::new(outer_span, 0.08, APRON_WIDTH)));
    let apron_side = scene.add_mesh(Mesh::cuboid(Vec3::new(APRON_WIDTH, 0.08, long_len)));
    let apron_y = COPING_HEIGHT - 0.02;
    let apron_off = half + COPING_WIDTH + APRON_WIDTH * 0.5 - 0.015;
    let deck_mat = make_mat(Some(coping_tex_id), None, 1.0, [14.0, 14.0], 0.76, 0.0)
        .with_tint([0.92, 0.89, 0.84]);
    for &(mesh, pos) in &[
        (apron_long, Vec3::new(0.0, apron_y, -apron_off)),
        (apron_long, Vec3::new(0.0, apron_y, apron_off)),
        (apron_side, Vec3::new(-apron_off, apron_y, 0.0)),
        (apron_side, Vec3::new(apron_off, apron_y, 0.0)),
    ] {
        coping_nodes.push(add_node_at(scene, mesh, pos, deck_mat));
    }

    let mut ladder_nodes = Vec::new();
    let chrome_mat =
        make_mat(None, None, 1.0, [1.0, 1.0], 0.14, 0.94).with_tint([0.88, 0.90, 0.93]);
    let rail_path = [
        Vec3::new(0.0, -0.68, 0.08),
        Vec3::new(0.0, 0.34, 0.08),
        Vec3::new(0.0, 0.44, 0.03),
        Vec3::new(0.0, 0.44, -0.10),
        Vec3::new(0.0, 0.36, -0.17),
        Vec3::new(0.0, COPING_HEIGHT + 0.04, -0.17),
    ];
    let rail_mesh = scene.add_mesh(Mesh::tube(&rail_path, 0.017, 10));
    let rung_mesh = scene.add_mesh(Mesh::rounded_cuboid(
        Vec3::new(0.36, 0.022, 0.055),
        0.006,
        2,
    ));
    let ladder_x = half - 0.36;
    let ladder_z = -half + 0.02;
    ladder_nodes.push(add_node_at(
        scene,
        rail_mesh,
        Vec3::new(ladder_x - 0.18, 0.0, ladder_z),
        chrome_mat,
    ));
    ladder_nodes.push(add_node_at(
        scene,
        rail_mesh,
        Vec3::new(ladder_x + 0.18, 0.0, ladder_z),
        chrome_mat,
    ));
    for ry in [-0.24, -0.50] {
        ladder_nodes.push(add_node_at(
            scene,
            rung_mesh,
            Vec3::new(ladder_x, ry, ladder_z + 0.08),
            chrome_mat,
        ));
    }
    (coping_nodes, ladder_nodes, apron_long, apron_side)
}

/// Populates the 32 submerged 3D river cobbles and mossy creek bank boulders
/// (initially hidden until [`crate::caustics_scene::BasinKind::Creek`] is active).
pub(crate) fn build_creek_environment(
    scene: &mut Scene,
    span: f64,
    coping_tex_id: TextureId,
    bank_tex_id: TextureId,
    pebble_normal_id: TextureId,
    apron_long: MeshId,
    apron_side: MeshId,
) -> (Vec<CreekStoneRecord>, Vec<NodeId>) {
    let half = span * 0.5;
    let pebble_mesh = scene.add_mesh(Mesh::sphere(1.0, 8, 12));
    let mut stone_nodes = Vec::new();
    let mut rng_state: u64 = 0x9E37_79B9_7F4A_7C15;

    for idx in 0..32 {
        let rx = (next_rng(&mut rng_state) * 2.0 - 1.0) * (half - 0.16);
        let rz = (next_rng(&mut rng_state) * 2.0 - 1.0) * (half - 0.16);
        let sx = 0.055 + next_rng(&mut rng_state) * 0.085;
        let sz = 0.048 + next_rng(&mut rng_state) * 0.072;
        let sy = 0.024 + next_rng(&mut rng_state) * 0.032;
        let yaw = next_rng(&mut rng_state) * core::f64::consts::TAU;
        let col = STONE_PALETTES[idx % STONE_PALETTES.len()];
        let mat = make_mat(
            Some(coping_tex_id),
            Some(pebble_normal_id),
            0.4,
            [1.5, 1.5],
            0.34,
            0.0,
        )
        .with_tint(col)
        .with_emissive(0.26);
        let node = scene.add_node(pebble_mesh, Mat4::IDENTITY, mat);
        scene.nodes[node.0].visible = false;
        stone_nodes.push((node, rx, rz, sx, sy, sz, yaw, col));
    }

    let mut bank_nodes = Vec::new();
    let bank_mat = make_mat(
        Some(bank_tex_id),
        Some(pebble_normal_id),
        0.65,
        [10.0, 10.0],
        0.85,
        0.0,
    );
    for &(mesh_id, pos) in &[
        (
            apron_long,
            Vec3::new(0.0, 0.03, -(half + APRON_WIDTH * 0.5)),
        ),
        (apron_long, Vec3::new(0.0, 0.03, half + APRON_WIDTH * 0.5)),
        (
            apron_side,
            Vec3::new(-(half + APRON_WIDTH * 0.5), 0.03, 0.0),
        ),
        (apron_side, Vec3::new(half + APRON_WIDTH * 0.5, 0.03, 0.0)),
    ] {
        let n = add_node_at(scene, mesh_id, pos, bank_mat);
        scene.nodes[n.0].visible = false;
        bank_nodes.push(n);
    }

    let boulder_mesh = scene.add_mesh(Mesh::sphere(1.0, 10, 14));
    for side in 0..4 {
        for k in 0..13 {
            let t = ((k as f64 + 0.5) / 13.0 * 2.0 - 1.0) * 1.08;
            let outward = 0.02 + next_rng(&mut rng_state) * 0.24;
            let along_jit = (next_rng(&mut rng_state) - 0.5) * 0.14;
            let (bx, bz) = match side {
                0 => (t * half + along_jit, -half - outward),
                1 => (t * half + along_jit, half + outward),
                2 => (-half - outward, t * half + along_jit),
                _ => (half + outward, t * half + along_jit),
            };
            let bsx = 0.09 + next_rng(&mut rng_state) * 0.17;
            let bsy = 0.045 + next_rng(&mut rng_state) * 0.075;
            let bsz = 0.09 + next_rng(&mut rng_state) * 0.15;
            let byaw = next_rng(&mut rng_state) * core::f64::consts::TAU;
            let pal = STONE_PALETTES[(side * 13 + k) % STONE_PALETTES.len()];
            let moss = if (k + side) % 3 == 0 { 0.14 } else { 0.0 };
            let col = [
                (pal[0] * (1.0 - moss) + 0.24 * moss) * 0.88,
                (pal[1] * (1.0 - moss) + 0.34 * moss) * 0.90,
                (pal[2] * (1.0 - moss) + 0.18 * moss) * 0.85,
            ];
            let mat = make_mat(
                Some(coping_tex_id),
                Some(pebble_normal_id),
                0.55,
                [1.8, 1.8],
                0.74,
                0.0,
            )
            .with_tint(col);
            let xform = trs_yaw(
                Vec3::new(bx, 0.015 + bsy * 0.22, bz),
                byaw,
                Vec3::new(bsx, bsy, bsz),
            );
            let n = scene.add_node(boulder_mesh, xform, mat);
            scene.nodes[n.0].visible = false;
            bank_nodes.push(n);
        }
    }
    (stone_nodes, bank_nodes)
}

/// Builds a closed thin optical water sheet (`0.075 m` thickness): an animated
/// `res × res` top wave surface plus a shallow bottom back-face so
/// `transmission.frag` refracts submerged tiles locally beneath each wave crest
/// without ray-marching outside the pool rim onto the coping deck.
pub(crate) fn build_water_volume_mesh(res: usize, span: f64) -> Mesh {
    let top_verts = res * res;
    let total_verts = top_verts + 4;
    let mut vertices = vec![0.0_f32; total_verts * 6];
    let mut surface = vec![0.0_f32; total_verts * 6];
    let mut indices = Vec::with_capacity((res - 1) * (res - 1) * 6 + 6 + (res - 1) * 4 * 6);

    let half = span * 0.5;
    let inv = 1.0 / (res - 1) as f64;
    for j in 0..res {
        let v = j as f64 * inv;
        let z = -half + v * span;
        for i in 0..res {
            let u = i as f64 * inv;
            let x = -half + u * span;
            let vi = (j * res + i) * 6;
            vertices[vi] = x as f32;
            vertices[vi + 1] = 0.0;
            vertices[vi + 2] = z as f32;
            vertices[vi + 3] = 0.0;
            vertices[vi + 4] = 1.0;
            vertices[vi + 5] = 0.0;
            surface[vi] = u as f32;
            surface[vi + 1] = v as f32;
            surface[vi + 2] = 1.0;
            surface[vi + 5] = 1.0;
        }
    }

    let bot_y: f32 = -0.075;
    let h_f = half as f32;
    let corners = [
        (-h_f, bot_y, -h_f),
        (h_f, bot_y, -h_f),
        (h_f, bot_y, h_f),
        (-h_f, bot_y, h_f),
    ];
    for (k, &(cx, cy, cz)) in corners.iter().enumerate() {
        let vi = (top_verts + k) * 6;
        vertices[vi] = cx;
        vertices[vi + 1] = cy;
        vertices[vi + 2] = cz;
        vertices[vi + 3] = 0.0;
        vertices[vi + 4] = -1.0;
        vertices[vi + 5] = 0.0;
        surface[vi + 2] = 1.0;
        surface[vi + 5] = 1.0;
    }

    for j in 0..(res - 1) {
        for i in 0..(res - 1) {
            let i00 = (j * res + i) as u32;
            let i10 = (j * res + i + 1) as u32;
            let i01 = ((j + 1) * res + i) as u32;
            let i11 = ((j + 1) * res + i + 1) as u32;
            indices.extend_from_slice(&[i00, i01, i11, i00, i11, i10]);
        }
    }

    let b0 = top_verts as u32;
    let b1 = b0 + 1;
    let b2 = b0 + 2;
    let b3 = b0 + 3;
    indices.extend_from_slice(&[b0, b1, b2, b0, b2, b3]);

    let last_row = (res - 1) * res;
    let edges = [
        (0usize, 1usize, b0, b1, false),
        (last_row, 1usize, b2, b3, true),
        (0usize, res, b3, b0, true),
        (res - 1, res, b1, b2, false),
    ];
    for (start, stride, ba, bb, rev) in edges {
        for k in 0..(res - 1) {
            let t0 = (start + k * stride) as u32;
            let t1 = (start + (k + 1) * stride) as u32;
            let (u0, u1) = if rev { (t1, t0) } else { (t0, t1) };
            indices.extend_from_slice(&[u0, u1, bb, u0, bb, ba]);
        }
    }

    Mesh {
        vertices,
        indices,
        surface,
    }
}

/// Updates the animated `res × res` water top surface heights and normals in-place.
#[allow(clippy::too_many_arguments)]
pub(crate) fn update_water_volume_mesh(
    mesh: &mut Mesh,
    res: usize,
    heights: &[f64],
    nx: usize,
    ny: usize,
    cell_size: f64,
) {
    if nx < 2 || ny < 2 || heights.len() < nx * ny {
        return;
    }
    let inv_res = 1.0 / (res - 1) as f64;
    let inv_2cell = 0.5 / cell_size;
    for j in 0..res {
        let fy = j as f64 * inv_res * (ny - 1) as f64;
        let sy = (float::round(fy) as usize).min(ny - 1);
        let sy_m = sy.saturating_sub(1);
        let sy_p = (sy + 1).min(ny - 1);
        let row = sy * nx;
        for i in 0..res {
            let fx = i as f64 * inv_res * (nx - 1) as f64;
            let sx = (float::round(fx) as usize).min(nx - 1);
            let sx_m = sx.saturating_sub(1);
            let sx_p = (sx + 1).min(nx - 1);
            let h = heights[row + sx];
            let dh_dx = (heights[row + sx_p] - heights[row + sx_m]) * inv_2cell * VISUAL_WAVE_SCALE;
            let dh_dz =
                (heights[sy_p * nx + sx] - heights[sy_m * nx + sx]) * inv_2cell * VISUAL_WAVE_SCALE;
            let n = Vec3::new(-dh_dx, 1.0, -dh_dz)
                .normalize()
                .unwrap_or(Vec3::Y);
            let vi = (j * res + i) * 6;
            mesh.vertices[vi + 1] = (h * VISUAL_WAVE_SCALE) as f32;
            mesh.vertices[vi + 3] = n.x as f32;
            mesh.vertices[vi + 4] = n.y as f32;
            mesh.vertices[vi + 5] = n.z as f32;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Closed water volume mesh has valid triangle indices and updates wave heights in-place.
    #[test]
    fn water_volume_mesh_is_valid_and_updates_heights() {
        let mut mesh = build_water_volume_mesh(8, 2.0);
        let vcount = (mesh.vertices.len() / 6) as u32;
        assert_eq!(vcount, 8 * 8 + 4);
        assert!(mesh.indices.iter().all(|&idx| idx < vcount));

        let mut heights = vec![0.0_f64; 16 * 16];
        for j in 5..=10 {
            for i in 5..=10 {
                let dx = (i as f64 - 7.5) * 0.25;
                let dz = (j as f64 - 7.5) * 0.25;
                heights[j * 16 + i] = 0.02 * float::exp(-(dx * dx + dz * dz));
            }
        }
        update_water_volume_mesh(&mut mesh, 8, &heights, 16, 16, 0.05);
        let max_y = mesh
            .vertices
            .chunks_exact(6)
            .take(64)
            .map(|v| v[1])
            .fold(0.0_f32, f32::max);
        assert!(max_y > 0.01, "expected lifted wave crest, got {max_y}");
    }
}
