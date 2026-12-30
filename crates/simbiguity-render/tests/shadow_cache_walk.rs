//! Acceptance tests for per-view cube-face culling and 60-frame cached vs
//! uncached shadow-map equivalence via a CPU depth-rasterizer twin.
#![cfg(feature = "shadow-cache")]

use std::collections::BTreeMap;

use simbiguity_math::{Mat4, Vec3};
use simbiguity_render::shadow::{ARRAY_TARGET, FAR, FIRST_TARGET};
use simbiguity_render::shadow_pass::casts_shadow;
use simbiguity_render::{
    encode_frame, Command, CommandBuffer, FirstPersonCamera, FrameBuf, LightSource, Material, Mesh,
    MeshId, NodeId, Program, Scene, Shadow, TargetFormat, Uniform,
};

/// Minimal CPU twin of the GPU shadow depth pass (`depth.frag`): stores R32F
/// light-space distances per flat array layer (`0..4`) and per cube face
/// (`0..6`), persisting target contents across frames when `CreateTarget` /
/// `Clear` / draws are omitted.
struct CpuShadowTargets {
    grid: usize,
    meshes: Vec<(Vec<f32>, Vec<u32>)>,
    flat_layers: BTreeMap<(u32, u32), Vec<f32>>,
    cube_faces: BTreeMap<(u32, u32), Vec<f32>>,
    target_size: BTreeMap<u32, (u32, u32)>,
}

impl CpuShadowTargets {
    fn new(scene: &Scene, grid: usize) -> Self {
        let meshes = scene
            .meshes
            .iter()
            .map(|m| (m.vertices.clone(), m.indices.clone()))
            .collect();
        Self {
            grid,
            meshes,
            flat_layers: BTreeMap::new(),
            cube_faces: BTreeMap::new(),
            target_size: BTreeMap::new(),
        }
    }

    fn execute(&mut self, cmds: &[Command]) -> usize {
        let mut program = None;
        let mut bound_flat: Option<(u32, u32)> = None;
        let mut bound_cube: Option<(u32, u32)> = None;
        let mut viewport = (0u32, 0u32, self.grid as u32, self.grid as u32);
        let mut view_proj = Mat4::IDENTITY;
        let mut model = Mat4::IDENTITY;
        let mut shadow_light = [0.0f32; 4];
        let mut bound_mesh: Option<usize> = None;
        let mut shadow_draws = 0usize;

        for cmd in cmds {
            match cmd {
                Command::UpdateMesh { mesh, vertices } => {
                    if let Some((v, _)) = self.meshes.get_mut(*mesh as usize) {
                        v.clone_from(vertices);
                    }
                }
                Command::ReplaceMesh {
                    mesh,
                    vertices,
                    indices,
                } => {
                    if let Some((v, idx)) = self.meshes.get_mut(*mesh as usize) {
                        v.clone_from(vertices);
                        idx.clone_from(indices);
                    }
                }
                Command::CreateTarget {
                    id,
                    width,
                    height,
                    format: TargetFormat::ShadowMap,
                } => {
                    self.target_size.insert(*id, (*width, *height));
                    for layer in 0..4u32 {
                        self.flat_layers
                            .insert((*id, layer), vec![FAR; self.grid * self.grid]);
                    }
                }
                Command::CreateTarget {
                    id,
                    width,
                    height,
                    format: TargetFormat::ShadowCube,
                } => {
                    self.target_size.insert(*id, (*width, *height));
                    for face in 0..6u32 {
                        self.cube_faces
                            .insert((*id, face), vec![FAR; self.grid * self.grid]);
                    }
                }
                Command::BindShadowLayer { target, layer } => {
                    bound_flat = Some((*target, *layer));
                    bound_cube = None;
                    let (w, h) = self.target_size.get(target).copied().unwrap_or((1, 1));
                    viewport = (0, 0, w, h);
                }
                Command::BindCubeFace { target, face } => {
                    bound_cube = Some((*target, *face));
                    bound_flat = None;
                    let (w, h) = self.target_size.get(target).copied().unwrap_or((1, 1));
                    viewport = (0, 0, w, h);
                }
                Command::BindTarget(_) => {
                    bound_flat = None;
                    bound_cube = None;
                }
                Command::Viewport(width, height) => {
                    viewport = (0, 0, *width, *height);
                }
                Command::ViewportRect {
                    x,
                    y,
                    width,
                    height,
                } => {
                    viewport = (*x, *y, *width, *height);
                }
                Command::Clear(rgba) => {
                    if let Some(key) = bound_flat {
                        if let Some(buf) = self.flat_layers.get_mut(&key) {
                            buf.fill(rgba[0]);
                        }
                    } else if let Some(key) = bound_cube {
                        if let Some(buf) = self.cube_faces.get_mut(&key) {
                            buf.fill(rgba[0]);
                        }
                    }
                }
                Command::SetProgram(p) => program = Some(*p),
                Command::SetUniformMat4(Uniform::ViewProj, m) => {
                    view_proj = mat4_from_f32(m);
                }
                Command::SetUniformMat4(Uniform::Model, m) => {
                    model = mat4_from_f32(m);
                }
                Command::SetUniformVec4(Uniform::ShadowLight, v) => {
                    shadow_light = *v;
                }
                Command::BindMesh(id) => bound_mesh = Some(*id as usize),
                Command::DrawIndexed { count, first }
                    if program == Some(Program::Depth)
                        && (bound_flat.is_some() || bound_cube.is_some()) =>
                {
                    shadow_draws += 1;
                    let Some(mid) = bound_mesh else { continue };
                    let (target_id, dst) = if let Some(k) = bound_flat {
                        (k.0, self.flat_layers.get_mut(&k))
                    } else if let Some(k) = bound_cube {
                        (k.0, self.cube_faces.get_mut(&k))
                    } else {
                        continue;
                    };
                    let Some(buf) = dst else { continue };
                    let (tw, th) = self.target_size.get(&target_id).copied().unwrap_or((1, 1));
                    let (verts, indices) = &self.meshes[mid];
                    rasterize_mesh_depth(
                        verts,
                        indices,
                        *first as usize,
                        *count as usize,
                        &model,
                        &view_proj,
                        shadow_light,
                        viewport,
                        (tw, th),
                        self.grid,
                        buf,
                    );
                }
                _ => {}
            }
        }
        shadow_draws
    }
}

fn mat4_from_f32(m: &[f32; 16]) -> Mat4 {
    let mut out = [0.0f64; 16];
    for (dst, &src) in out.iter_mut().zip(m.iter()) {
        *dst = f64::from(src);
    }
    Mat4 { m: out }
}

#[derive(Clone, Copy)]
struct ClipVert {
    clip: [f64; 4],
    world: Vec3,
}

fn mul_mat4_vec4(m: &Mat4, p: Vec3) -> [f64; 4] {
    [
        m.get(0, 0) * p.x + m.get(0, 1) * p.y + m.get(0, 2) * p.z + m.get(0, 3),
        m.get(1, 0) * p.x + m.get(1, 1) * p.y + m.get(1, 2) * p.z + m.get(1, 3),
        m.get(2, 0) * p.x + m.get(2, 1) * p.y + m.get(2, 2) * p.z + m.get(2, 3),
        m.get(3, 0) * p.x + m.get(3, 1) * p.y + m.get(3, 2) * p.z + m.get(3, 3),
    ]
}

fn clip_plane_eval(c: [f64; 4], plane: usize) -> f64 {
    match plane {
        0 => c[3] + c[0],
        1 => c[3] - c[0],
        2 => c[3] + c[1],
        3 => c[3] - c[1],
        4 => c[3] + c[2],
        _ => c[3] - c[2],
    }
}

fn clip_polygon_against_plane(poly: &[ClipVert], plane: usize) -> Vec<ClipVert> {
    if poly.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::with_capacity(poly.len() + 1);
    let mut prev = *poly.last().unwrap();
    let mut prev_d = clip_plane_eval(prev.clip, plane);
    for &curr in poly {
        let curr_d = clip_plane_eval(curr.clip, plane);
        let curr_in = curr_d >= 0.0;
        let prev_in = prev_d >= 0.0;
        if curr_in != prev_in {
            let t = prev_d / (prev_d - curr_d);
            let mut clip = [0.0; 4];
            for (k, c) in clip.iter_mut().enumerate() {
                *c = prev.clip[k] + (curr.clip[k] - prev.clip[k]) * t;
            }
            let world = prev.world + (curr.world - prev.world) * t;
            out.push(ClipVert { clip, world });
        }
        if curr_in {
            out.push(curr);
        }
        prev = curr;
        prev_d = curr_d;
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn rasterize_mesh_depth(
    verts: &[f32],
    indices: &[u32],
    first: usize,
    count: usize,
    model: &Mat4,
    view_proj: &Mat4,
    shadow_light: [f32; 4],
    viewport: (u32, u32, u32, u32),
    target_wh: (u32, u32),
    grid: usize,
    dst: &mut [f32],
) {
    let sx = f64::from(grid as u32) / f64::from(target_wh.0.max(1));
    let sy = f64::from(grid as u32) / f64::from(target_wh.1.max(1));
    let vx = f64::from(viewport.0) * sx;
    let vy = f64::from(viewport.1) * sy;
    let vw = f64::from(viewport.2) * sx;
    let vh = f64::from(viewport.3) * sy;

    let end = (first + count).min(indices.len());
    let mut i = first;
    while i + 2 < end {
        let mut poly = Vec::with_capacity(3);
        let mut valid = true;
        for k in 0..3 {
            let vi = indices[i + k] as usize * 6;
            if vi + 2 >= verts.len() {
                valid = false;
                break;
            }
            let local = Vec3::new(
                f64::from(verts[vi]),
                f64::from(verts[vi + 1]),
                f64::from(verts[vi + 2]),
            );
            let world = model.transform_point(local);
            let clip = mul_mat4_vec4(view_proj, world);
            poly.push(ClipVert { clip, world });
        }
        i += 3;
        if !valid {
            continue;
        }
        for plane in 0..6 {
            poly = clip_polygon_against_plane(&poly, plane);
            if poly.len() < 3 {
                break;
            }
        }
        if poly.len() < 3 {
            continue;
        }
        for fan in 1..poly.len() - 1 {
            rasterize_clipped_tri(
                poly[0],
                poly[fan],
                poly[fan + 1],
                shadow_light,
                (vx, vy, vw, vh),
                grid,
                dst,
            );
        }
    }
}

fn rasterize_clipped_tri(
    v0: ClipVert,
    v1: ClipVert,
    v2: ClipVert,
    shadow_light: [f32; 4],
    vp: (f64, f64, f64, f64),
    grid: usize,
    dst: &mut [f32],
) {
    let project = |v: ClipVert| {
        let inv_w = 1.0 / v.clip[3].max(1e-9);
        let ndc_x = v.clip[0] * inv_w;
        let ndc_y = v.clip[1] * inv_w;
        let px = vp.0 + (ndc_x * 0.5 + 0.5) * vp.2;
        let py = vp.1 + (ndc_y * 0.5 + 0.5) * vp.3;
        (px, py, inv_w)
    };
    let (x0, y0, iw0) = project(v0);
    let (x1, y1, iw1) = project(v1);
    let (x2, y2, iw2) = project(v2);

    let area = (x1 - x0) * (y2 - y0) - (y1 - y0) * (x2 - x0);
    if area.abs() < 1e-9 {
        return;
    }
    let min_x = x0.min(x1).min(x2).floor().max(0.0) as usize;
    let max_x = x0.max(x1).max(x2).ceil().min(grid as f64 - 1.0) as usize;
    let min_y = y0.min(y1).min(y2).floor().max(0.0) as usize;
    let max_y = y0.max(y1).max(y2).ceil().min(grid as f64 - 1.0) as usize;

    let inv_area = 1.0 / area;
    let lvec = Vec3::new(
        f64::from(shadow_light[0]),
        f64::from(shadow_light[1]),
        f64::from(shadow_light[2]),
    );
    let positional = shadow_light[3] > 0.5;

    for py in min_y..=max_y {
        let fy = py as f64 + 0.5;
        for px in min_x..=max_x {
            let fx = px as f64 + 0.5;
            let w0 = ((x1 - fx) * (y2 - fy) - (y1 - fy) * (x2 - fx)) * inv_area;
            let w1 = ((x2 - fx) * (y0 - fy) - (y2 - fy) * (x0 - fx)) * inv_area;
            let w2 = 1.0 - w0 - w1;
            if w0 < -1e-6 || w1 < -1e-6 || w2 < -1e-6 {
                continue;
            }
            let denom = w0 * iw0 + w1 * iw1 + w2 * iw2;
            if denom <= 0.0 {
                continue;
            }
            let world = (v0.world * (w0 * iw0) + v1.world * (w1 * iw1) + v2.world * (w2 * iw2))
                * (1.0 / denom);
            let d = if positional {
                (world - lvec).length() as f32
            } else {
                -world.dot(lvec) as f32
            };
            let idx = py * grid + px;
            if d < dst[idx] {
                dst[idx] = d;
            }
        }
    }
}

/// Builds a furnished room with 36 distributed casters around a central point
/// light, a movable carried box, and a dynamic curtain mesh.
fn build_walk_room() -> (Scene, NodeId, MeshId, Vec<f32>) {
    let mut s = Scene::new();
    let cube = s.add_mesh(Mesh::cuboid(Vec3::new(0.45, 0.45, 0.45)));
    let floor = s.add_mesh(Mesh::cuboid(Vec3::new(6.0, 0.1, 6.0)));
    s.add_node(
        floor,
        Mat4::translation(Vec3::new(0.0, -0.05, 0.0)),
        Material::lit([0.5; 3]),
    );

    // 36 props distributed evenly in all 6 directions around (0, 1.8, 0).
    let ring = [
        (-2.2, 0.4, -2.0),
        (-1.2, 0.5, -2.2),
        (0.0, 0.5, -2.3),
        (1.2, 0.5, -2.2),
        (2.2, 0.4, -2.0),
        (2.3, 0.5, -1.0),
        (2.3, 0.5, 0.0),
        (2.3, 0.5, 1.0),
        (2.2, 0.4, 2.0),
        (1.2, 0.5, 2.2),
        (0.0, 0.5, 2.3),
        (-1.2, 0.5, 2.2),
        (-2.2, 0.4, 2.0),
        (-2.3, 0.5, 1.0),
        (-2.3, 0.5, 0.0),
        (-2.3, 0.5, -1.0),
        (-2.2, 2.8, -1.5),
        (-2.2, 2.8, 0.0),
        (-2.2, 2.8, 1.5),
        (2.2, 2.8, -1.5),
        (2.2, 2.8, 0.0),
        (2.2, 2.8, 1.5),
        (-1.0, 2.9, -2.2),
        (1.0, 2.9, -2.2),
        (-1.0, 2.9, 2.2),
        (1.0, 2.9, 2.2),
        (-1.5, 1.8, -2.3),
        (1.5, 1.8, -2.3),
        (-1.5, 1.8, 2.3),
        (1.5, 1.8, 2.3),
        (-2.3, 1.8, -0.8),
        (-2.3, 1.8, 0.8),
        (2.3, 1.8, -0.8),
        (2.3, 1.8, 0.8),
        (-0.8, 0.3, -0.8),
        (0.8, 0.3, 0.8),
    ];
    for &(x, y, z) in &ring {
        s.add_node(
            cube,
            Mat4::translation(Vec3::new(x, y, z)),
            Material::lit([0.7; 3]),
        );
    }

    // Carried box (movable node).
    let carried_box = s.add_node(
        cube,
        Mat4::translation(Vec3::new(0.8, 0.9, -0.4)),
        Material::lit([0.6, 0.4, 0.2]),
    );
    s.node_mut(carried_box).baked_lightmap = false;

    // Dynamic curtain mesh near +X wall.
    let curtain_base = Mesh::cuboid(Vec3::new(0.08, 1.4, 0.8));
    let curtain_rest = curtain_base.vertices.clone();
    let curtain_mesh = s.add_mesh(curtain_base);
    s.dynamic_meshes.push(curtain_mesh);
    s.add_node(
        curtain_mesh,
        Mat4::translation(Vec3::new(2.1, 1.6, 0.0)),
        Material::lit([0.85; 3]),
    );

    // Three shadow-casting lights: cascaded Sun, Spot, and central Point cube.
    s.lights.push(LightSource::Sun {
        direction: Vec3::new(0.65, 0.65, -0.35).normalize().unwrap(),
        lux: 8_000.0,
        color: [1.0, 0.96, 0.90],
    });
    s.lights.push(LightSource::Spot {
        position: Vec3::new(-1.8, 2.4, -1.6),
        direction: Vec3::new(0.6, -0.7, 0.4).normalize().unwrap(),
        lumens: 1_500.0,
        inner: 0.3,
        outer: 0.7,
        range: 10.0,
        color: [1.0; 3],
    });
    s.lights.push(LightSource::Point {
        position: Vec3::new(0.0, 1.8, 0.0),
        lumens: 1_200.0,
        range: 12.0,
        color: [1.0, 0.92, 0.82],
    });
    for i in 0..3 {
        s.shadows.push(Shadow {
            light: i,
            size: 0.03,
        });
    }
    (s, carried_box, curtain_mesh, curtain_rest)
}

/// Acceptance test (`target`, ≤ 0.35): per-view frustum culling on a point
/// light's six cube faces draws at most 35% of the scene's casters per face.
#[test]
fn cube_face_culling_drops_casters() {
    let (mut s, _, _, _) = build_walk_room();
    // Isolate the central point light so we measure cube-face culling directly.
    let point = s.lights[2];
    s.lights = vec![point];
    s.shadows = vec![Shadow {
        light: 0,
        size: 0.03,
    }];
    let caster_count = s.nodes.iter().filter(|n| casts_shadow(n)).count();
    assert!(caster_count >= 30);

    let cam = FirstPersonCamera {
        position: Vec3::new(-1.0, 1.5, 1.5),
        ..FirstPersonCamera::default()
    };
    let mut buf = FrameBuf::with_shadow_cache();
    let mut out = CommandBuffer::new();
    encode_frame(&s, &cam, 640, 480, &mut buf, &mut out);

    let cmds = CommandBuffer::decode(out.words()).unwrap();
    let mut in_cube = false;
    let mut prog = None;
    let mut cube_draws = 0usize;
    let mut faces_bound = 0usize;
    for c in cmds {
        match c {
            Command::SetProgram(p) => prog = Some(p),
            Command::BindCubeFace { .. } => {
                in_cube = true;
                faces_bound += 1;
            }
            Command::BindTarget(_) | Command::BindShadowLayer { .. } => in_cube = false,
            Command::DrawIndexed { .. } if in_cube && prog == Some(Program::Depth) => {
                cube_draws += 1;
            }
            _ => {}
        }
    }
    assert_eq!(faces_bound, 6);
    let avg_fraction = cube_draws as f64 / (6.0 * caster_count as f64);
    assert!(
        avg_fraction <= 0.35,
        "cube_face_culling_drops_casters fraction={avg_fraction:.4} ({cube_draws}/{}), target <= 0.35",
        6 * caster_count
    );
}

/// Acceptance test (`required`, max depth diff == 0): over a 60-frame scripted
/// walk exercising static holds, camera walking/turning, curtain cloth vertex
/// deformation, moving carried box, lamp dimming, cache invalidation, and
/// viewport resize, persistent cached shadow maps match freshly rasterized
/// uncached shadow maps to 0.0 depth difference across every texel of every
/// flat layer and cube face.
#[test]
fn cached_shadows_match_uncached_over_walk() {
    let (mut scene, carried_box, curtain_mesh, curtain_rest) = build_walk_room();
    let mut cam = FirstPersonCamera {
        position: Vec3::new(-1.2, 1.5, 1.4),
        yaw: -0.6,
        pitch: -0.1,
        near: 0.1,
        far: 30.0,
        ..FirstPersonCamera::default()
    };

    let grid = 32usize;
    let mut cached_buf = FrameBuf::with_shadow_cache();
    let mut cached_cmds = CommandBuffer::new();
    let mut cached_gpu = CpuShadowTargets::new(&scene, grid);
    let mut uncached_cmds = CommandBuffer::new();

    let mut total_cached_draws = 0usize;
    let mut total_uncached_draws = 0usize;
    let mut max_depth_diff = 0.0f32;
    let mut viewport = (640u32, 480u32);

    for frame in 0..60usize {
        // Scripted events across the 60-frame walk.
        if (10..25).contains(&frame) {
            let t = (frame - 10) as f64 * 0.08;
            cam.position = Vec3::new(-1.2 + t * 0.9, 1.5, 1.4 - t * 0.8);
            cam.yaw = -0.6 + t * 0.15;
            // Deform curtain vertices in place + bump version.
            let m = &mut scene.meshes[curtain_mesh.0 as usize];
            for (vi, (dst, &src)) in m.vertices.iter_mut().zip(curtain_rest.iter()).enumerate() {
                *dst = if vi % 6 == 0 {
                    src + (0.12 * (t + vi as f64 * 0.01).sin()) as f32
                } else {
                    src
                };
            }
            // Alternate explicit bump vs vertex-hash-only deformation.
            if frame % 2 == 0 {
                scene.bump_mesh_version(curtain_mesh);
            }
        }
        if (12..35).contains(&frame) {
            let u = (frame - 12) as f64 / 23.0;
            let pos = Vec3::new(
                0.8 - 1.6 * u,
                0.9 + 0.3 * (u * core::f64::consts::PI).sin(),
                -0.4 + 1.2 * u,
            );
            scene.node_mut(carried_box).prev_transform = Some(scene.nodes[carried_box.0].transform);
            scene.node_mut(carried_box).transform = Mat4::translation(pos);
        }
        if frame == 20 {
            if let LightSource::Point { lumens, .. } = &mut scene.lights[2] {
                *lumens = 600.0;
            }
        }
        if frame == 35 {
            cached_buf.invalidate_shadows();
        }
        if (36..49).contains(&frame) {
            let t = (frame - 36) as f64 * 0.07;
            cam.position = Vec3::new(0.0 - t * 0.6, 1.5, 0.2 + t * 0.5);
            cam.yaw = -0.4 - t * 0.12;
        }
        if frame == 50 {
            viewport = (800, 600);
        }

        // Cached execution on persistent FrameBuf + persistent GPU targets.
        encode_frame(
            &scene,
            &cam,
            viewport.0,
            viewport.1,
            &mut cached_buf,
            &mut cached_cmds,
        );
        let c_decoded = CommandBuffer::decode(cached_cmds.words()).unwrap();
        let frame_cached_draws = cached_gpu.execute(&c_decoded);
        if (1..10).contains(&frame) || (51..60).contains(&frame) {
            assert_eq!(
                frame_cached_draws, 0,
                "static hold frame {frame} must emit 0 shadow draws"
            );
        }
        total_cached_draws += frame_cached_draws;

        // Fresh uncached execution on cold FrameBuf + fresh GPU targets.
        let mut fresh_buf = FrameBuf::new();
        encode_frame(
            &scene,
            &cam,
            viewport.0,
            viewport.1,
            &mut fresh_buf,
            &mut uncached_cmds,
        );
        let u_decoded = CommandBuffer::decode(uncached_cmds.words()).unwrap();
        let mut uncached_gpu = CpuShadowTargets::new(&scene, grid);
        total_uncached_draws += uncached_gpu.execute(&u_decoded);

        // Compare every active flat shadow layer (sun layer 0, spot layer 1).
        for layer in [0u32, 1u32] {
            let cached_tex = cached_gpu
                .flat_layers
                .get(&(ARRAY_TARGET, layer))
                .expect("cached flat layer present");
            let uncached_tex = uncached_gpu
                .flat_layers
                .get(&(ARRAY_TARGET, layer))
                .expect("uncached flat layer present");
            for (idx, (&a, &b)) in cached_tex.iter().zip(uncached_tex.iter()).enumerate() {
                let diff = (a - b).abs();
                if diff > max_depth_diff {
                    max_depth_diff = diff;
                }
                assert_eq!(
                    diff, 0.0,
                    "frame {frame} flat layer {layer} texel {idx}: cached={a} vs uncached={b}"
                );
            }
        }
        // Compare all 6 cube faces of point-light slot 2.
        let cube_target = FIRST_TARGET + 2;
        for face in 0..6u32 {
            let cached_tex = cached_gpu
                .cube_faces
                .get(&(cube_target, face))
                .expect("cached cube face present");
            let uncached_tex = uncached_gpu
                .cube_faces
                .get(&(cube_target, face))
                .expect("uncached cube face present");
            for (idx, (&a, &b)) in cached_tex.iter().zip(uncached_tex.iter()).enumerate() {
                let diff = (a - b).abs();
                if diff > max_depth_diff {
                    max_depth_diff = diff;
                }
                assert_eq!(
                    diff, 0.0,
                    "frame {frame} cube face {face} texel {idx}: cached={a} vs uncached={b}"
                );
            }
        }
        // On keyframes (cold start, mid-walk, after resize), also rasterize
        // EVERY caster in `scene` with zero culling into the active shadow views
        // and verify 0.0 depth difference against the cached+culled maps.
        if matches!(frame, 0 | 20 | 50) {
            assert_unculled_matches(&scene, &u_decoded, &cached_gpu, grid, frame);
        }
    }

    assert_eq!(
        max_depth_diff, 0.0,
        "cached_shadows_match_uncached_over_walk max_depth_diff={max_depth_diff}"
    );
    assert!(
        total_cached_draws * 10 < total_uncached_draws * 6,
        "cache must cut shadow draws by >40% on top of per-view culling over 60-frame walk ({total_cached_draws} vs {total_uncached_draws})"
    );
}

/// Replays the view setup from `cmds` (`CreateTarget`, `BindShadowLayer`,
/// `BindCubeFace`, `ViewportRect`, `Clear`, `ViewProj`, `ShadowLight`) but
/// draws EVERY shadow-casting node in `scene` without frustum culling, proving
/// per-view culling dropped zero visible triangles (`0.0` depth difference).
fn assert_unculled_matches(
    scene: &Scene,
    cmds: &[Command],
    cached_gpu: &CpuShadowTargets,
    grid: usize,
    frame: usize,
) {
    let mut unculled = CpuShadowTargets::new(scene, grid);
    let mut bound_flat: Option<(u32, u32)> = None;
    let mut bound_cube: Option<(u32, u32)> = None;
    let mut viewport = (0u32, 0u32, grid as u32, grid as u32);
    let mut shadow_light = [0.0f32; 4];

    for cmd in cmds {
        match cmd {
            Command::CreateTarget {
                id,
                width,
                height,
                format: TargetFormat::ShadowMap,
            } => {
                unculled.target_size.insert(*id, (*width, *height));
                for layer in 0..4u32 {
                    unculled
                        .flat_layers
                        .insert((*id, layer), vec![FAR; grid * grid]);
                }
            }
            Command::CreateTarget {
                id,
                width,
                height,
                format: TargetFormat::ShadowCube,
            } => {
                unculled.target_size.insert(*id, (*width, *height));
                for face in 0..6u32 {
                    unculled
                        .cube_faces
                        .insert((*id, face), vec![FAR; grid * grid]);
                }
            }
            Command::BindShadowLayer { target, layer } => {
                bound_flat = Some((*target, *layer));
                bound_cube = None;
                let (w, h) = unculled.target_size.get(target).copied().unwrap_or((1, 1));
                viewport = (0, 0, w, h);
            }
            Command::BindCubeFace { target, face } => {
                bound_cube = Some((*target, *face));
                bound_flat = None;
                let (w, h) = unculled.target_size.get(target).copied().unwrap_or((1, 1));
                viewport = (0, 0, w, h);
            }
            Command::BindTarget(_) => {
                bound_flat = None;
                bound_cube = None;
            }
            Command::Viewport(width, height) => viewport = (0, 0, *width, *height),
            Command::ViewportRect {
                x,
                y,
                width,
                height,
            } => viewport = (*x, *y, *width, *height),
            Command::Clear(rgba) => {
                if let Some(key) = bound_flat {
                    if let Some(buf) = unculled.flat_layers.get_mut(&key) {
                        buf.fill(rgba[0]);
                    }
                } else if let Some(key) = bound_cube {
                    if let Some(buf) = unculled.cube_faces.get_mut(&key) {
                        buf.fill(rgba[0]);
                    }
                }
            }
            Command::SetUniformVec4(Uniform::ShadowLight, v) => shadow_light = *v,
            Command::SetUniformMat4(Uniform::ViewProj, m)
                if bound_flat.is_some() || bound_cube.is_some() =>
            {
                let vp = mat4_from_f32(m);
                let (target_id, dst) = if let Some(k) = bound_flat {
                    (k.0, unculled.flat_layers.get_mut(&k))
                } else if let Some(k) = bound_cube {
                    (k.0, unculled.cube_faces.get_mut(&k))
                } else {
                    continue;
                };
                let Some(buf) = dst else { continue };
                let (tw, th) = unculled
                    .target_size
                    .get(&target_id)
                    .copied()
                    .unwrap_or((1, 1));
                for node in &scene.nodes {
                    if !casts_shadow(node) {
                        continue;
                    }
                    let mesh = &scene.meshes[node.mesh.0 as usize];
                    let model_f32 = mat4_from_f32(&node.transform.m.map(|v| v as f32));
                    rasterize_mesh_depth(
                        &mesh.vertices,
                        &mesh.indices,
                        0,
                        mesh.indices.len(),
                        &model_f32,
                        &vp,
                        shadow_light,
                        viewport,
                        (tw, th),
                        grid,
                        buf,
                    );
                }
            }
            _ => {}
        }
    }

    for layer in [0u32, 1u32] {
        let a = &cached_gpu.flat_layers[&(ARRAY_TARGET, layer)];
        let b = &unculled.flat_layers[&(ARRAY_TARGET, layer)];
        assert_eq!(
            a, b,
            "frame {frame} flat layer {layer}: cached+culled diverged from unculled reference"
        );
    }
    for face in 0..6u32 {
        let a = &cached_gpu.cube_faces[&(FIRST_TARGET + 2, face)];
        let b = &unculled.cube_faces[&(FIRST_TARGET + 2, face)];
        assert_eq!(
            a, b,
            "frame {frame} cube face {face}: cached+culled diverged from unculled reference"
        );
    }
}
