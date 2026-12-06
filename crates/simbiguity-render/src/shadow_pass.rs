//! The shadow passes of one frame: which lights get a shadow map, drawing
//! every shadow caster into those maps, and handing the maps to the PBR
//! shader.
//!
//! The math of a single map (its cameras, bias, penumbra) is in
//! [`crate::shadow`]; this module is the bookkeeping that turns a
//! [`Scene`]'s [`Scene::shadows`] list into draw commands. [`crate::frame`]
//! calls it before the main pass, so the maps are ready when the scene is
//! shaded.

use crate::commands::{Blend, Command, CommandBuffer, Program, TargetFormat, Uniform};
use crate::frame::mat;
use crate::pick::Aabb;
use crate::scene::{Node, NodeId, Scene, MAX_LIGHTS};
use crate::shadow::{self, MapKind, ShadowMap, MAX_SHADOWS};

/// Whether node `n` casts shadows: drawn opaque, and not itself glowing
/// (a glowing surface is the light, like a bulb's glass around its own
/// filament, and must not block it).
pub fn casts_shadow(n: &Node) -> bool {
    n.visible && !n.material.is_blended() && n.material.emissive <= 0.0
}

/// The shadow maps of one frame: up to [`MAX_SHADOWS`], in slot order.
/// Fixed-size, so planning them allocates nothing.
#[derive(Debug, Clone, Copy)]
pub struct Shadows {
    /// How many slots are in use.
    pub count: usize,
    /// The light (index into [`Scene::lights`]) each slot serves.
    pub light: [usize; MAX_SHADOWS],
    /// Each slot's map.
    pub maps: [ShadowMap; MAX_SHADOWS],
}

impl Shadows {
    /// No shadow maps at all.
    pub const NONE: Shadows = Shadows {
        count: 0,
        light: [0; MAX_SHADOWS],
        maps: [ShadowMap::NONE; MAX_SHADOWS],
    };

    /// The shadow maps `scene` asks for, fitted around the casters among
    /// `opaque` (node indices). Entries naming a light that does not exist
    /// (or is beyond [`MAX_LIGHTS`]) or one already served are skipped.
    pub fn plan(scene: &Scene, opaque: &[usize]) -> Shadows {
        let mut s = Shadows::NONE;
        if scene.shadows.is_empty() {
            return s;
        }
        let bounds = caster_bounds(scene, opaque);
        if bounds.is_empty() {
            return s;
        }
        let lights = scene.lights.len().min(MAX_LIGHTS);
        for sh in &scene.shadows {
            if s.count == MAX_SHADOWS {
                break;
            }
            if sh.light >= lights || s.light[..s.count].contains(&sh.light) {
                continue;
            }
            s.light[s.count] = sh.light;
            s.maps[s.count] = shadow::plan(&scene.lights[sh.light], sh.size, &bounds);
            s.count += 1;
        }
        s
    }

    /// The shadow slot + 1 that light `i` reads, or 0 for none (the word
    /// packed into its `SetLights` entry).
    pub fn slot_word(&self, i: usize) -> f32 {
        self.light[..self.count]
            .iter()
            .position(|&l| l == i)
            .map_or(0.0, |s| (s + 1) as f32)
    }

    /// Draws every map: each caster among `opaque` from each light (once,
    /// or once per cube face), then binds the maps to their slots for the
    /// PBR pass. Emits nothing when no light casts shadows.
    pub fn encode(&self, scene: &Scene, opaque: &[usize], out: &mut CommandBuffer) {
        if self.count == 0 {
            return;
        }
        out.push(&Command::SetDepth {
            test: true,
            write: true,
        });
        out.push(&Command::SetBlend(Blend::Off));
        out.push(&Command::SetProgram(Program::Depth));
        for (slot, map) in self.maps[..self.count].iter().enumerate() {
            let target = shadow::FIRST_TARGET + slot as u32;
            let cube = map.kind == MapKind::Point;
            out.push(&Command::CreateTarget {
                id: target,
                width: map.size,
                height: map.size,
                format: if cube {
                    TargetFormat::ShadowCube
                } else {
                    TargetFormat::ShadowMap
                },
            });
            out.push(&Command::SetUniformVec4(
                Uniform::ShadowLight,
                f32x4(map.light),
            ));
            for face in 0..map.faces() {
                out.push(&if cube {
                    Command::BindCubeFace {
                        target,
                        face: face as u32,
                    }
                } else {
                    Command::BindTarget(Some(target))
                });
                out.push(&Command::Viewport(map.size, map.size));
                out.push(&Command::Clear([
                    shadow::FAR,
                    shadow::FAR,
                    shadow::FAR,
                    1.0,
                ]));
                out.push(&Command::SetUniformMat4(
                    Uniform::ViewProj,
                    mat(&map.view_proj[face]),
                ));
                draw_casters(scene, opaque, out);
            }
        }
        out.push(&Command::BindTarget(None));
        for slot in 0..self.count {
            out.push(&Command::BindShadow {
                slot: slot as u32,
                target: shadow::FIRST_TARGET + slot as u32,
            });
        }
    }

    /// The per-slot uniforms the PBR shader samples the maps with: each
    /// map's world → clip matrix and its [`ShadowMap::params`].
    pub fn push_uniforms(&self, out: &mut CommandBuffer) {
        for (slot, m) in self.maps[..self.count].iter().enumerate() {
            out.push(&Command::SetUniformMat4(
                Uniform::shadow_mat(slot),
                mat(&m.view_proj[0]),
            ));
            out.push(&Command::SetUniformVec4(
                Uniform::shadow_params(slot),
                f32x4(m.params),
            ));
        }
    }
}

/// The box around every shadow caster among `opaque`: what the sun's map
/// must cover and how far a lamp's camera must see.
fn caster_bounds(scene: &Scene, opaque: &[usize]) -> Aabb {
    let mut bounds = Aabb::EMPTY;
    for &i in opaque {
        if casts_shadow(&scene.nodes[i]) {
            let b = scene.world_bounds(NodeId(i));
            bounds = bounds.including(b.min).including(b.max);
        }
    }
    bounds
}

/// One depth draw per shadow caster among `opaque`.
fn draw_casters(scene: &Scene, opaque: &[usize], out: &mut CommandBuffer) {
    for &i in opaque {
        let n = &scene.nodes[i];
        if !casts_shadow(n) {
            continue;
        }
        let count = scene.meshes[n.mesh.0 as usize].indices.len() as u32;
        out.push(&Command::SetUniformMat4(Uniform::Model, mat(&n.transform)));
        out.push(&Command::BindMesh(n.mesh.0));
        out.push(&Command::DrawIndexed { count, first: 0 });
    }
}

fn f32x4(v: [f64; 4]) -> [f32; 4] {
    [v[0] as f32, v[1] as f32, v[2] as f32, v[3] as f32]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::Mesh;
    use crate::scene::{LightSource, Material};
    use crate::shadow::Shadow;
    use alloc::vec::Vec;
    use simbiguity_math::{Mat4, Vec3};

    fn bulb(y: f64) -> LightSource {
        LightSource::Point {
            position: Vec3::new(0.0, y, 0.0),
            lumens: 800.0,
            range: f64::INFINITY,
            color: [1.0; 3],
        }
    }

    fn sun() -> LightSource {
        LightSource::Sun {
            direction: Vec3::Y,
            lux: 10_000.0,
            color: [1.0; 3],
        }
    }

    /// A 1 m box on a floor slab, lit by `lights`, each casting shadows.
    fn room(lights: &[LightSource]) -> (Scene, Vec<usize>) {
        let mut s = Scene::new();
        let cube = s.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0)));
        s.add_node(cube, Mat4::IDENTITY, Material::lit([1.0; 3]));
        s.add_node(
            cube,
            Mat4::translation(Vec3::new(0.0, -1.0, 0.0)),
            Material::lit([1.0; 3]),
        );
        for (i, l) in lights.iter().enumerate() {
            s.lights.push(*l);
            s.shadows.push(Shadow {
                light: i,
                size: 0.03,
            });
        }
        (s, alloc::vec![0, 1])
    }

    fn commands(s: &Scene, opaque: &[usize]) -> Vec<Command> {
        let mut out = CommandBuffer::new();
        Shadows::plan(s, opaque).encode(s, opaque, &mut out);
        CommandBuffer::decode(out.words()).unwrap_or_default()
    }

    /// Opaque, visible, non-glowing surfaces block light. A bulb's glowing
    /// glass, a see-through pane and a hidden node do not: if the glass
    /// around a filament cast a shadow, the bulb would sit in its own dark.
    #[test]
    fn only_solid_dark_visible_nodes_cast_shadows() {
        let mut s = Scene::new();
        let m = s.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0)));
        let solid = s.add_node(m, Mat4::IDENTITY, Material::lit([1.0; 3]));
        let glowing = s.add_node(
            m,
            Mat4::IDENTITY,
            Material::lit([1.0; 3]).with_emissive(2.0),
        );
        let glass = s.add_node(m, Mat4::IDENTITY, Material::lit([1.0; 3]).with_alpha(0.5));
        let hidden = s.add_node(m, Mat4::IDENTITY, Material::lit([1.0; 3]));
        s.node_mut(hidden).visible = false;
        let casts: Vec<bool> = [solid, glowing, glass, hidden]
            .iter()
            .map(|id| casts_shadow(&s.nodes[id.0]))
            .collect();
        assert_eq!(casts, [true, false, false, false]);
    }

    /// A scene that asks for no shadows costs nothing: no maps are planned
    /// and not a single command is written.
    #[test]
    fn no_shadow_lights_means_no_commands() {
        let (mut s, opaque) = room(&[sun()]);
        s.shadows.clear();
        assert_eq!(Shadows::plan(&s, &opaque).count, 0);
        assert!(commands(&s, &opaque).is_empty());
    }

    /// With nothing solid to cast a shadow there is nothing to draw, so no
    /// map is planned even though a light asked for one.
    #[test]
    fn no_casters_means_no_maps() {
        let (s, _) = room(&[sun()]);
        assert_eq!(Shadows::plan(&s, &[]).count, 0);
    }

    /// A bulb shines every way, so its map is a cube drawn six times, once
    /// per face; the sun's is one flat image drawn once.
    #[test]
    fn a_point_light_draws_six_faces_and_the_sun_one() {
        let (s, opaque) = room(&[bulb(2.0)]);
        let cs = commands(&s, &opaque);
        let faces: Vec<u32> = cs
            .iter()
            .filter_map(|c| match c {
                Command::BindCubeFace { face, .. } => Some(*face),
                _ => None,
            })
            .collect();
        assert_eq!(faces, [0, 1, 2, 3, 4, 5]);
        // Each face draws both casters.
        let draws = cs
            .iter()
            .filter(|c| matches!(c, Command::DrawIndexed { .. }))
            .count();
        assert_eq!(draws, 12);

        let (s, opaque) = room(&[sun()]);
        let cs = commands(&s, &opaque);
        assert!(!cs.iter().any(|c| matches!(c, Command::BindCubeFace { .. })));
        assert_eq!(
            cs.iter()
                .filter(|c| **c == Command::BindTarget(Some(shadow::FIRST_TARGET)))
                .count(),
            1
        );
    }

    /// The passes end by returning to the screen and binding every map to
    /// its slot, so the main pass that follows can sample them.
    #[test]
    fn passes_end_on_the_screen_with_maps_bound() {
        let (s, opaque) = room(&[sun(), bulb(2.0)]);
        let cs = commands(&s, &opaque);
        let n = cs.len();
        assert_eq!(cs[n - 3], Command::BindTarget(None));
        assert_eq!(
            cs[n - 2],
            Command::BindShadow {
                slot: 0,
                target: shadow::FIRST_TARGET
            }
        );
        assert_eq!(
            cs[n - 1],
            Command::BindShadow {
                slot: 1,
                target: shadow::FIRST_TARGET + 1
            }
        );
    }

    /// Each light learns which slot holds its map through one word, slot + 1,
    /// so 0 can mean "no shadow". A light listed twice gets one map, and one
    /// that does not exist gets none.
    #[test]
    fn slot_words_name_each_lights_map() {
        let (mut s, opaque) = room(&[sun(), bulb(2.0), bulb(3.0)]);
        s.shadows = alloc::vec![
            Shadow {
                light: 2,
                size: 0.0
            },
            Shadow {
                light: 2,
                size: 0.0
            },
            Shadow {
                light: 9,
                size: 0.0
            },
            Shadow {
                light: 0,
                size: 0.0
            },
        ];
        let sh = Shadows::plan(&s, &opaque);
        assert_eq!(sh.count, 2);
        assert_eq!(
            [sh.slot_word(0), sh.slot_word(1), sh.slot_word(2)],
            [2.0, 0.0, 1.0]
        );
    }

    /// Each map costs a full extra drawing of the scene (six for a bulb),
    /// so at most MAX_SHADOWS lights cast shadows; the rest are skipped.
    #[test]
    fn at_most_max_shadows_lights_get_maps() {
        let lights: Vec<LightSource> = (0..6).map(|i| bulb(2.0 + f64::from(i))).collect();
        let (s, opaque) = room(&lights);
        let sh = Shadows::plan(&s, &opaque);
        assert_eq!(sh.count, MAX_SHADOWS);
        assert_eq!(sh.slot_word(4), 0.0);
    }

    /// The PBR pass gets one matrix and one parameter set per map, named
    /// by slot, and nothing at all without shadows.
    #[test]
    fn uniforms_follow_the_slots() {
        let (s, opaque) = room(&[sun(), bulb(2.0)]);
        let mut out = CommandBuffer::new();
        Shadows::plan(&s, &opaque).push_uniforms(&mut out);
        let cs = CommandBuffer::decode(out.words()).unwrap_or_default();
        assert_eq!(cs.len(), 4);
        assert!(matches!(cs[0], Command::SetUniformMat4(u, _) if u == Uniform::shadow_mat(0)));
        assert!(matches!(cs[3], Command::SetUniformVec4(u, p)
            if u == Uniform::shadow_params(1) && p[2] == MapKind::Point as u32 as f32));

        let mut out = CommandBuffer::new();
        Shadows::NONE.push_uniforms(&mut out);
        assert_eq!(out.words(), CommandBuffer::new().words());
    }
}
