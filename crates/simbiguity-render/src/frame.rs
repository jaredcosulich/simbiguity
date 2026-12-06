//! Compiling a scene and a camera into one frame of draw commands.
//!
//! Draw order is decided here, not by the backend:
//! 1. opaque nodes, grouped by program (depth test + write, no blending);
//! 2. translucent nodes, back to front (alpha blending, no depth write);
//! 3. glow halos (additive, no depth write);
//! 4. instanced particles (additive, no depth write);
//! 5. when the frame needs it, the HDR pipeline's bloom and tone-map passes
//!    ([`crate::pipeline`]): always under the physical camera
//!    ([`crate::pipeline::Tone::Filmic`]), otherwise only when something
//!    glows.

use alloc::vec::Vec;

use simbiguity_math::{Mat4, Vec3};

use crate::brdf::exposure;
use crate::camera::OrbitCamera;
use crate::commands::{Blend, Command, CommandBuffer, Program, Uniform};
use crate::pipeline::{HdrPipeline, Tone};
use crate::scene::{LightSource, Node, Scene, Shading, MAX_LIGHTS};

/// Writes one frame of `scene` seen through `camera` at `width × height`
/// pixels into `out` (which is cleared first).
/// A reusable buffer for frame encoding allocations.
#[derive(Default, Debug, Clone)]
pub struct FrameBuf {
    /// Opaque nodes.
    pub opaque: Vec<usize>,
    /// Translucent nodes.
    pub glass: Vec<usize>,
    /// Glow nodes.
    pub glows: Vec<usize>,
    /// Particle offsets.
    pub offsets: Vec<[f32; 3]>,
}

impl FrameBuf {
    /// Creates a new empty frame buffer.
    pub fn new() -> Self {
        Self::default()
    }
    /// Clears the buffer.
    pub fn clear(&mut self) {
        self.opaque.clear();
        self.glass.clear();
        self.glows.clear();
        self.offsets.clear();
    }
    /// Total capacity.
    pub fn capacity(&self) -> usize {
        self.opaque.capacity()
            + self.glass.capacity()
            + self.glows.capacity()
            + self.offsets.capacity()
    }
}

/// Writes one frame of `scene` seen through `camera` at `width × height`
/// pixels into `out` (which is cleared first).
pub fn encode_frame(
    scene: &Scene,
    camera: &OrbitCamera,
    width: u32,
    height: u32,
    buf: &mut FrameBuf,
    out: &mut CommandBuffer,
) {
    out.clear();
    let (w, h) = (width.max(1), height.max(1));
    let view_proj = mat(&camera.view_projection(f64::from(w) / f64::from(h)));
    let eye = camera.eye();
    let mut enc = Encoder {
        out,
        program: None,
        view_proj,
        scene,
        eye,
    };
    draw_order(scene, eye, buf);
    let has_particles = scene.instances.iter().any(|i| !i.offsets.is_empty());
    let glows = !buf.glows.is_empty() || has_particles;
    // A physical camera always needs the HDR pipeline; the display look
    // only when something glows, so a frame without glows draws straight
    // to the screen and pays nothing.
    let hdr = (scene.post.tone == Tone::Filmic || glows).then(|| HdrPipeline::new(w, h));
    match &hdr {
        Some(p) => p.begin(enc.out),
        None => enc.out.push(&Command::Viewport(w, h)),
    }
    enc.out.push(&Command::Clear(scene.clear));
    enc.out.push(&Command::SetDepth {
        test: true,
        write: true,
    });
    enc.out.push(&Command::SetBlend(Blend::Off));

    for &i in &buf.opaque {
        enc.draw(&scene.nodes[i]);
    }

    if !buf.glass.is_empty() {
        enc.out.push(&Command::SetDepth {
            test: true,
            write: false,
        });
        enc.out.push(&Command::SetBlend(Blend::Alpha));
        for &i in &buf.glass {
            enc.draw(&scene.nodes[i]);
        }
    }

    if glows {
        enc.out.push(&Command::SetDepth {
            test: true,
            write: false,
        });
        enc.out.push(&Command::SetBlend(Blend::Additive));
    }
    for &i in &buf.glows {
        enc.draw(&scene.nodes[i]);
    }
    for inst in scene.instances.iter().filter(|i| !i.offsets.is_empty()) {
        enc.use_program(Program::Instanced);
        let m = &inst.material;
        enc.out.push(&Command::SetUniformVec4(
            Uniform::Color,
            [m.color[0], m.color[1], m.color[2], m.alpha],
        ));
        enc.out
            .push(&Command::SetUniformF32(Uniform::Emissive, m.emissive));
        enc.out
            .push(&Command::SetUniformF32(Uniform::Scale, inst.scale as f32));
        enc.out.push(&Command::BindMesh(inst.mesh.0));
        let count = scene.meshes[inst.mesh.0 as usize].indices.len() as u32;
        buf.offsets.clear();
        buf.offsets.extend(
            inst.offsets
                .iter()
                .map(|p| [p.x as f32, p.y as f32, p.z as f32]),
        );
        enc.out.push_draw_instanced(count, &buf.offsets);
    }
    enc.out.push(&Command::SetBlend(Blend::Off));
    match &hdr {
        Some(p) => p.finish(&scene.post, enc.out),
        None => enc.out.push(&Command::SetDepth {
            test: true,
            write: true,
        }),
    }
}

/// Sorts the visible nodes of `scene` into the three node passes of a frame
/// seen from `eye`. Hidden nodes and unlit glows are left out.
pub fn draw_order(scene: &Scene, eye: Vec3, buf: &mut FrameBuf) {
    buf.clear();
    let visible = scene.nodes.iter().enumerate().filter(|(_, n)| n.visible);
    for (i, n) in visible {
        if !n.material.is_blended() {
            buf.opaque.push(i);
        } else if n.material.shading != Shading::Glow {
            buf.glass.push(i);
        } else if n.material.emissive > 0.0 {
            buf.glows.push(i);
        }
    }
    buf.opaque.sort_by_key(|&i| {
        let n = &scene.nodes[i];
        (program_of(n.material.shading) as u32, n.mesh.0)
    });
    buf.glass
        .sort_by(|&a, &b| depth(&scene.nodes[b], eye).total_cmp(&depth(&scene.nodes[a], eye)));
}

struct Encoder<'a> {
    out: &'a mut CommandBuffer,
    program: Option<Program>,
    view_proj: [f32; 16],
    scene: &'a Scene,
    eye: Vec3,
}

impl Encoder<'_> {
    /// Binds `p` and its per-frame uniforms, if it is not already bound.
    fn use_program(&mut self, p: Program) {
        if self.program == Some(p) {
            return;
        }
        self.program = Some(p);
        let l = &self.scene.light;
        let o = &mut *self.out;
        o.push(&Command::SetProgram(p));
        o.push(&Command::SetUniformMat4(Uniform::ViewProj, self.view_proj));
        o.push(&Command::SetUniformVec4(
            Uniform::LightDir,
            [
                l.direction.x as f32,
                l.direction.y as f32,
                l.direction.z as f32,
                0.0,
            ],
        ));
        o.push(&Command::SetUniformVec4(
            Uniform::LightColor,
            [l.color[0], l.color[1], l.color[2], l.ambient],
        ));
        o.push(&Command::SetUniformVec4(
            Uniform::Eye,
            [self.eye.x as f32, self.eye.y as f32, self.eye.z as f32, 1.0],
        ));
        if p == Program::Pbr {
            let s = self.scene;
            o.push(&Command::SetUniformF32(
                Uniform::Exposure,
                exposure(s.ev100) as f32,
            ));
            // Set every frame: a program keeps its uniforms between frames,
            // and the next scene drawn with it may want the other output.
            let linear = if s.post.tone == Tone::Filmic {
                1.0
            } else {
                0.0
            };
            o.push(&Command::SetUniformF32(Uniform::LinearOut, linear));
            o.push(&Command::SetUniformF32(
                Uniform::Ambient,
                s.ambient_lux as f32,
            ));
            // The shader has room for MAX_LIGHTS; any more are left out
            // here so the frame stays valid.
            o.push_lights(s.lights.iter().take(MAX_LIGHTS).map(LightSource::pack));
        }
    }

    fn draw(&mut self, n: &Node) {
        self.use_program(program_of(n.material.shading));
        let m = &n.material;
        let count = self.scene.meshes[n.mesh.0 as usize].indices.len() as u32;
        let o = &mut *self.out;
        o.push(&Command::SetUniformMat4(Uniform::Model, mat(&n.transform)));
        o.push(&Command::SetUniformVec4(
            Uniform::Color,
            [m.color[0], m.color[1], m.color[2], m.alpha],
        ));
        // Under the physical camera a PBR surface's glow is a luminance in
        // cd/m², exposed by the same camera as the light it reflects.
        let emissive = if m.shading == Shading::Pbr && self.scene.post.tone == Tone::Filmic {
            m.emissive * exposure(self.scene.ev100) as f32
        } else {
            m.emissive
        };
        o.push(&Command::SetUniformF32(Uniform::Emissive, emissive));
        if m.shading == Shading::Pbr {
            o.push(&Command::SetUniformVec4(
                Uniform::Surface,
                [m.roughness, m.metallic, 0.0, 0.0],
            ));
            let t = &m.maps;
            o.push(&Command::SetUniformVec4(
                Uniform::UvScale,
                [t.uv_scale[0], t.uv_scale[1], t.normal_strength, 0.0],
            ));
            o.push(&Command::BindTextures(t.words()));
        }
        o.push(&Command::BindMesh(n.mesh.0));
        o.push(&Command::DrawIndexed { count, first: 0 });
    }
}

fn program_of(s: Shading) -> Program {
    match s {
        Shading::Unlit => Program::Unlit,
        Shading::Lit => Program::Lit,
        Shading::Glow => Program::Glow,
        Shading::Pbr => Program::Pbr,
    }
}

/// Squared distance from the eye to a node's origin, for back-to-front sorting.
fn depth(n: &Node, eye: Vec3) -> f64 {
    let p = n.transform.transform_point(Vec3::ZERO);
    (p - eye).length_squared()
}

fn mat(m: &Mat4) -> [f32; 16] {
    let mut out = [0.0; 16];
    for (o, v) in out.iter_mut().zip(m.m.iter()) {
        *o = *v as f32;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::Mesh;
    use crate::scene::{Instances, Material};
    use alloc::vec;

    /// Opaque lit and unlit boxes, two glass boxes at different depths, a lit and an unlit halo, one hidden box.
    fn scene() -> Scene {
        let mut s = Scene::new();
        let m = s.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0)));
        let at = |z: f64| Mat4::translation(Vec3::new(0.0, 0.0, z));
        s.add_node(m, at(0.0), Material::lit([1.0; 3]));
        s.add_node(m, at(0.0), Material::unlit([1.0; 3]));
        s.add_node(m, at(3.0), Material::lit([1.0; 3]).with_alpha(0.5));
        s.add_node(m, at(-3.0), Material::lit([1.0; 3]).with_alpha(0.5));
        s.add_node(m, at(0.0), Material::glow([1.0; 3], 0.8));
        s.add_node(m, at(0.0), Material::glow([1.0; 3], 0.0));
        let hidden = s.add_node(m, at(0.0), Material::lit([1.0; 3]));
        s.node_mut(hidden).visible = false;
        s
    }

    fn eye() -> Vec3 {
        Vec3::new(0.0, 0.0, 10.0)
    }

    /// Opaque nodes are grouped by program, unlit before lit, and hidden nodes are left out.
    #[test]
    fn opaque_nodes_group_by_program() {
        let s = scene();
        let mut buf = FrameBuf::new();
        draw_order(&s, eye(), &mut buf);
        let shading: Vec<Shading> = buf
            .opaque
            .iter()
            .map(|&i| s.nodes[i].material.shading)
            .collect();
        assert_eq!(shading, [Shading::Unlit, Shading::Lit]);
    }

    /// Glass is drawn back to front: the far box before the near one.
    #[test]
    fn glass_is_sorted_back_to_front() {
        let s = scene();
        let mut buf = FrameBuf::new();
        draw_order(&s, eye(), &mut buf);
        let z: Vec<f64> = buf
            .glass
            .iter()
            .map(|&i| s.nodes[i].transform.get(2, 3))
            .collect();
        assert_eq!(z, [-3.0, 3.0]);
    }

    /// Only lit halos are drawn.
    #[test]
    fn unlit_glows_are_skipped() {
        let s = scene();
        let mut buf = FrameBuf::new();
        draw_order(&s, eye(), &mut buf);
        assert_eq!(buf.glows.len(), 1);
        assert_eq!(s.nodes[buf.glows[0]].material.emissive, 0.8);
    }

    fn encode(s: &Scene) -> Vec<crate::commands::Command> {
        let mut out = CommandBuffer::new();
        let mut buf = FrameBuf::new();
        encode_frame(s, &OrbitCamera::default(), 640, 400, &mut buf, &mut out);
        CommandBuffer::decode(out.words()).unwrap()
    }

    /// A frame's scene pass starts with the viewport and a clear (after
    /// any render targets it declares), the frame ends with blending off
    /// and depth writes back on, and every visible lit node is drawn.
    #[test]
    fn frame_brackets_its_passes() {
        let cs = encode(&scene());
        let vp = cs
            .iter()
            .position(|c| *c == Command::Viewport(640, 400))
            .unwrap();
        assert!(cs[..vp]
            .iter()
            .all(|c| matches!(c, Command::CreateTarget { .. } | Command::BindTarget(_))));
        assert!(matches!(cs[vp + 1], Command::Clear(_)));
        let blend_off = cs
            .iter()
            .rposition(|c| *c == Command::SetBlend(Blend::Off))
            .unwrap();
        let depth_on = Command::SetDepth {
            test: true,
            write: true,
        };
        assert_eq!(cs.last(), Some(&depth_on));
        assert!(!cs[blend_off..]
            .iter()
            .any(|c| matches!(c, Command::SetBlend(b) if *b != Blend::Off)));
        let draws = cs
            .iter()
            .filter(|c| matches!(c, Command::DrawIndexed { .. }))
            .count();
        assert_eq!(draws, 2 + 2 + 1);
        assert!(cs.contains(&Command::SetBlend(Blend::Alpha)));
        assert!(cs.contains(&Command::SetBlend(Blend::Additive)));
    }

    /// Each program is bound once per pass, not once per node.
    #[test]
    fn programs_are_bound_only_on_change() {
        let mut s = Scene::new();
        let m = s.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0)));
        for _ in 0..3 {
            s.add_node(m, Mat4::IDENTITY, Material::lit([1.0; 3]));
        }
        let binds = encode(&s)
            .iter()
            .filter(|c| matches!(c, Command::SetProgram(_)))
            .count();
        assert_eq!(binds, 1);
    }

    /// Instanced particles draw once with every offset; an empty set draws nothing and skips the additive pass.
    #[test]
    fn instances_draw_in_one_call() {
        let mut s = Scene::new();
        let m = s.add_mesh(Mesh::sphere(1.0, 4, 6));
        s.instances.push(Instances {
            mesh: m,
            material: Material::unlit([1.0; 3]),
            scale: 0.1,
            offsets: vec![],
        });
        assert!(!encode(&s).contains(&Command::SetBlend(Blend::Additive)));
        s.instances[0].offsets = vec![Vec3::X, Vec3::Y];
        let cs = encode(&s);
        let inst: Vec<&Command> = cs
            .iter()
            .filter(|c| matches!(c, Command::DrawInstanced { .. }))
            .collect();
        assert_eq!(
            inst,
            [&Command::DrawInstanced {
                count: s.meshes[0].indices.len() as u32,
                offsets: vec![[1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
            }]
        );
        assert!(cs.contains(&Command::SetProgram(Program::Instanced)));
        assert!(cs.contains(&Command::SetUniformF32(Uniform::Scale, 0.1)));
    }

    /// Bloom spreads the light of glowing things into their surroundings, and
    /// it costs several full-screen passes per frame. In the display look, a
    /// frame with nothing glowing would pay for an effect that barely changes
    /// a pixel, so it only runs the HDR pipeline (ending in one tone-map pass)
    /// when a lit halo or a particle is actually drawn, and then exactly once.
    /// The physical camera always runs it: its tone curve is not optional.
    #[test]
    fn bloom_is_requested_only_when_something_glows() {
        let blooms = |s: &Scene| {
            encode(s)
                .iter()
                .filter(|c| **c == Command::FullscreenPass(Program::Tonemap))
                .count()
        };

        let mut plain = Scene::new();
        let m = plain.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0)));
        plain.add_node(m, Mat4::IDENTITY, Material::lit([1.0; 3]));
        plain.add_node(m, Mat4::IDENTITY, Material::glow([1.0; 3], 0.0));
        assert_eq!(blooms(&plain), 0, "an unlit halo gives off no light");
        let mut camera = plain.clone();
        camera.post = crate::pipeline::Post::filmic();
        assert_eq!(blooms(&camera), 1, "a physical camera always tone-maps");

        assert_eq!(blooms(&scene()), 1, "one lit halo asks for bloom once");

        let mut sparks = Scene::new();
        let m = sparks.add_mesh(Mesh::sphere(1.0, 4, 6));
        sparks.instances.push(Instances {
            mesh: m,
            material: Material::unlit([1.0; 3]),
            scale: 0.1,
            offsets: vec![Vec3::X],
        });
        assert_eq!(blooms(&sparks), 1, "particles glow, so they bloom");
    }

    /// A zero-size viewport is drawn as one pixel rather than dividing by zero.
    #[test]
    fn zero_viewport_is_clamped() {
        let mut out = CommandBuffer::new();
        let mut buf = FrameBuf::new();
        encode_frame(
            &Scene::new(),
            &OrbitCamera::default(),
            0,
            0,
            &mut buf,
            &mut out,
        );
        assert_eq!(
            CommandBuffer::decode(out.words()).unwrap()[0],
            Command::Viewport(1, 1)
        );
    }

    /// Verifies that FrameBuf and CommandBuffer retain their memory allocations across consecutive frames, preventing steady-state allocation overhead.
    #[test]
    fn frame_buf_reuses_allocations() {
        let s = scene();
        let mut out = CommandBuffer::new();
        let mut buf = FrameBuf::new();
        encode_frame(&s, &OrbitCamera::default(), 640, 400, &mut buf, &mut out);

        let buf_cap = buf.capacity();
        let out_cap = out.capacity();
        assert!(buf_cap > 0);
        assert!(out_cap > 0);

        for _ in 0..100 {
            encode_frame(&s, &OrbitCamera::default(), 640, 400, &mut buf, &mut out);
            assert_eq!(buf.capacity(), buf_cap);
            assert_eq!(out.capacity(), out_cap);
        }
    }

    /// A PBR scene with `lights` point bulbs and two PBR boxes of
    /// different roughness.
    fn pbr_scene(lights: usize) -> Scene {
        let mut s = Scene::new();
        s.ev100 = 4.0;
        s.ambient_lux = 18.0;
        let m = s.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0)));
        s.add_node(m, Mat4::IDENTITY, Material::pbr([0.5; 3], 0.8, 0.0));
        s.add_node(m, Mat4::IDENTITY, Material::pbr([0.9; 3], 0.2, 1.0));
        for i in 0..lights {
            s.lights.push(LightSource::Point {
                position: Vec3::new(i as f64, 2.0, 0.0),
                lumens: 800.0,
                range: f64::INFINITY,
                color: [1.0; 3],
            });
        }
        s
    }

    fn light_counts(cs: &[Command]) -> Vec<usize> {
        cs.iter()
            .filter_map(|c| match c {
                Command::SetLights(ls) => Some(ls.len()),
                _ => None,
            })
            .collect()
    }

    /// Binding the PBR program also sends the camera exposure (EV₁₀₀ 4 →
    /// 1 / (1.2 × 2⁴) = 1/19.2), the ambient lux and the light array, once
    /// per bind rather than once per object, since they are the same for
    /// every surface in the frame.
    #[test]
    fn pbr_bind_sends_exposure_ambient_and_lights_once() {
        let cs = encode(&pbr_scene(1));
        assert!(cs.contains(&Command::SetProgram(Program::Pbr)));
        let exposures: Vec<&Command> = cs
            .iter()
            .filter(|c| matches!(c, Command::SetUniformF32(Uniform::Exposure, _)))
            .collect();
        assert_eq!(
            exposures,
            [&Command::SetUniformF32(
                Uniform::Exposure,
                (1.0 / 19.2_f64) as f32
            )]
        );
        assert!(cs.contains(&Command::SetUniformF32(Uniform::Ambient, 18.0)));
        assert_eq!(light_counts(&cs), [1]);
    }

    /// Every PBR object carries its own roughness and metalness in the
    /// `Surface` uniform, so a rough wooden box and a polished metal box
    /// can share one program.
    #[test]
    fn each_pbr_node_sends_its_surface() {
        let cs = encode(&pbr_scene(1));
        let surfaces: Vec<&Command> = cs
            .iter()
            .filter(|c| matches!(c, Command::SetUniformVec4(Uniform::Surface, _)))
            .collect();
        assert_eq!(surfaces.len(), 2);
        assert!(cs.contains(&Command::SetUniformVec4(
            Uniform::Surface,
            [0.8, 0.0, 0.0, 0.0]
        )));
        assert!(cs.contains(&Command::SetUniformVec4(
            Uniform::Surface,
            [0.2, 1.0, 0.0, 0.0]
        )));
    }

    /// The shader has room for eight lights. A scene with ten still makes a
    /// valid frame: the first eight are sent and the rest left out, rather
    /// than producing a frame the decoder would refuse.
    #[test]
    fn more_than_eight_lights_are_truncated_to_eight() {
        assert_eq!(light_counts(&encode(&pbr_scene(8))), [MAX_LIGHTS]);
        assert_eq!(light_counts(&encode(&pbr_scene(10))), [MAX_LIGHTS]);
    }

    /// Scenes without PBR objects send no exposure, surface or lights, so
    /// the older Lit demos produce exactly the frames they always did.
    #[test]
    fn lit_scenes_send_no_pbr_uniforms() {
        let cs = encode(&scene());
        assert!(light_counts(&cs).is_empty());
        assert!(!cs
            .iter()
            .any(|c| matches!(c, Command::SetUniformF32(Uniform::Exposure, _))));
        assert!(!cs
            .iter()
            .any(|c| matches!(c, Command::SetUniformVec4(Uniform::Surface, _))));
        assert!(!cs.iter().any(|c| matches!(c, Command::BindTextures(_))));
    }

    /// A textured PBR object sends its texture repeats and normal strength
    /// (`UvScale`) and binds its three textures before it is drawn; an
    /// untextured PBR object binds "no texture" in every slot, so it never
    /// inherits the previous object's maps.
    #[test]
    fn pbr_nodes_bind_their_textures() {
        let mut s = pbr_scene(1);
        let tex = s.add_texture(crate::Texture {
            width: 1,
            height: 1,
            pixels: vec![255; 4],
            srgb: true,
        });
        let maps = crate::Maps {
            albedo: Some(tex),
            uv_scale: [4.0, 2.0],
            normal_strength: 0.5,
            ..crate::Maps::NONE
        };
        s.nodes[0].material = s.nodes[0].material.with_maps(maps);
        let cs = encode(&s);
        assert!(cs.contains(&Command::SetUniformVec4(
            Uniform::UvScale,
            [4.0, 2.0, 0.5, 0.0]
        )));
        let binds: Vec<&Command> = cs
            .iter()
            .filter(|c| matches!(c, Command::BindTextures(_)))
            .collect();
        assert_eq!(
            binds,
            [
                &Command::BindTextures([tex.0, crate::NO_TEXTURE, crate::NO_TEXTURE]),
                &Command::BindTextures([crate::NO_TEXTURE; 3]),
            ]
        );
        let bind = cs
            .iter()
            .position(|c| matches!(c, Command::BindTextures(_)));
        let draw = cs
            .iter()
            .position(|c| matches!(c, Command::DrawIndexed { .. }));
        assert!(bind < draw);
    }
}
