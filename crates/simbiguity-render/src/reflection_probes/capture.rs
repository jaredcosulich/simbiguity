//! Cube-face capture state, automatic room/level probe placement, solid
//! obstacle nudging, GI ray shading, and GPU cube-face capture command
//! encoding for [`super::ReflectionProbes`].

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_geometry::Aabb;
use simbiguity_math::Vec3;

use crate::brdf::PI;
use crate::commands::{Blend, Command, CommandBuffer, TargetFormat, Uniform};
use crate::frame::mat;
use crate::ibl::cube_texel_direction_and_dw;
use crate::portals::Level;
use crate::probes::GiScene;
use crate::scene::{NodeId, Scene, Shading};
use crate::shadow::cube_face_view_projection;

use super::{ReflectionProbeSpec, ReflectionProbes, MAX_REFL_PROBES};

/// Per-probe cube capture state for time-sliced updates (one face per frame).
#[derive(Debug, Clone, PartialEq)]
pub struct LiveReflectionProbe {
    /// Placement, parallax box, and blend distance.
    pub spec: ReflectionProbeSpec,
    pub(super) face_size: u32,
    pub(super) faces: [Vec<[f64; 3]>; 6],
    pub(super) next_face: usize,
    pub(super) captured_mask: u8,
}

impl LiveReflectionProbe {
    pub(super) fn new(spec: ReflectionProbeSpec, face_size: u32) -> LiveReflectionProbe {
        let res = face_size.max(4);
        let px = (res * res) as usize;
        LiveReflectionProbe {
            spec,
            face_size: res,
            faces: core::array::from_fn(|_| vec![[0.0; 3]; px]),
            next_face: 0,
            captured_mask: 0,
        }
    }

    /// `true` once all six cube faces have been captured at least once.
    pub fn is_ready(&self) -> bool {
        self.captured_mask == 0x3f
    }

    /// Next cube face index (`0..6`) scheduled for time-sliced capture.
    pub fn next_face(&self) -> usize {
        self.next_face
    }

    #[inline(never)]
    pub(super) fn capture_face(&mut self, face: usize, eval_ray: &dyn Fn(Vec3, Vec3) -> [f64; 3]) {
        let f = face % 6;
        let res = self.face_size;
        let pixels = &mut self.faces[f];
        let origin = self.spec.position;
        for iy in 0..res {
            for ix in 0..res {
                let (dir, _) = cube_texel_direction_and_dw(f, ix, iy, res);
                let idx = (iy * res + ix) as usize;
                if let Some(dst) = pixels.get_mut(idx) {
                    *dst = eval_ray(origin, dir);
                }
            }
        }
        self.captured_mask |= 1u8 << f;
    }
}

impl ReflectionProbes {
    /// Automatically places one probe per room/area inside `bounds` (splitting
    /// elongated halls along the longest horizontal axis into up to
    /// [`MAX_REFL_PROBES`] overlapping probes). Returns `None` for empty bounds.
    pub fn auto_for_bounds(bounds: &Aabb) -> Option<ReflectionProbes> {
        let size = bounds.size();
        if size.x <= 0.2 || size.y <= 0.2 || size.z <= 0.2 {
            return None;
        }
        let max_h = size.x.max(size.z);
        let min_h = size.x.min(size.z).max(0.5);
        let splits = if max_h > 10.0 && max_h / min_h >= 1.8 {
            ((max_h / 6.0) as usize).clamp(2, MAX_REFL_PROBES)
        } else {
            1
        };
        let mut specs = Vec::with_capacity(splits);
        if splits == 1 {
            specs.push(ReflectionProbeSpec::from_bounds(bounds));
        } else {
            let split_x = size.x >= size.z;
            let span = if split_x { size.x } else { size.z } / splits as f64;
            let overlap = (span * 0.15).min(0.8);
            for i in 0..splits {
                let mut bmin = bounds.min;
                let mut bmax = bounds.max;
                let lo = i as f64 * span - if i > 0 { overlap } else { 0.0 };
                let hi = (i + 1) as f64 * span + if i + 1 < splits { overlap } else { 0.0 };
                if split_x {
                    bmin.x = bounds.min.x + lo;
                    bmax.x = bounds.min.x + hi;
                } else {
                    bmin.z = bounds.min.z + lo;
                    bmax.z = bounds.min.z + hi;
                }
                specs.push(ReflectionProbeSpec::from_bounds(&Aabb {
                    min: bmin,
                    max: bmax,
                }));
            }
        }
        Some(Self::from_specs(&specs))
    }

    /// Automatically places reflection probes covering `scene`'s opaque PBR
    /// geometry and captures them once so reflections are valid on frame 1.
    pub fn auto_for(scene: &Scene) -> Option<ReflectionProbes> {
        let bounds = scene_opaque_bounds(scene)?;
        let mut rp = Self::auto_for_bounds(&bounds)?;
        let gi = GiScene::from_scene(scene);
        rp.nudge_out_of_solids(&gi);
        rp.capture_all_gi(&gi, scene);
        Some(rp)
    }

    /// Automatically places one reflection probe per portal [`crate::Cell`]
    /// (up to [`MAX_REFL_PROBES`]), falling back to [`Self::auto_for`] when
    /// `level` has no cells.
    pub fn auto_for_level(scene: &Scene, level: &Level) -> Option<ReflectionProbes> {
        let cells = &level.cells;
        if cells.is_empty() {
            return Self::auto_for(scene);
        }
        let specs: Vec<ReflectionProbeSpec> = cells
            .iter()
            .take(MAX_REFL_PROBES)
            .map(|c| ReflectionProbeSpec::from_bounds(&c.bounds))
            .collect();
        let mut rp = Self::from_specs(&specs);
        let gi = GiScene::from_scene_multi_room(scene);
        rp.nudge_out_of_solids(&gi);
        rp.capture_all_gi(&gi, scene);
        Some(rp)
    }

    /// Moves any probe whose capture centre landed inside a solid obstacle
    /// (e.g. a centred rigid body, desk, or pillar) cleanly above or beside
    /// the obstacle so cube-face rays never start trapped inside geometry.
    pub(super) fn nudge_out_of_solids(&mut self, gi: &GiScene) {
        const AXES: [Vec3; 6] = [
            Vec3::X,
            Vec3::new(-1.0, 0.0, 0.0),
            Vec3::Y,
            Vec3::new(0.0, -1.0, 0.0),
            Vec3::Z,
            Vec3::new(0.0, 0.0, -1.0),
        ];
        for probe in &mut self.probes {
            let mut pos = probe.spec.position;
            let is_embedded = |p: Vec3| -> Option<usize> {
                let mut inside_box = None;
                let mut inside_hits = 0usize;
                for &d in &AXES {
                    if let Some(hit) = gi.cast(p, d, 1.0e4) {
                        if hit.inside {
                            inside_hits += 1;
                            inside_box = Some(hit.index);
                        }
                    }
                }
                (inside_hits >= 3).then_some(inside_box).flatten()
            };
            if let Some(box_idx) = is_embedded(pos) {
                if let Some(b) = gi.boxes.get(box_idx) {
                    let above = Vec3::new(pos.x, b.bounds.max.y + 0.35, pos.z);
                    if is_embedded(above).is_none() {
                        pos = above;
                        if probe.spec.box_max.y < pos.y + 0.25 {
                            probe.spec.box_max.y = pos.y + 0.25;
                        }
                    } else {
                        for off in [
                            Vec3::new(b.bounds.size().x * 0.5 + 0.35, 0.0, 0.0),
                            Vec3::new(-(b.bounds.size().x * 0.5 + 0.35), 0.0, 0.0),
                            Vec3::new(0.0, 0.0, b.bounds.size().z * 0.5 + 0.35),
                            Vec3::new(0.0, 0.0, -(b.bounds.size().z * 0.5 + 0.35)),
                        ] {
                            let cand = pos + off;
                            if is_embedded(cand).is_none() {
                                pos = cand;
                                break;
                            }
                        }
                    }
                }
                probe.spec.position = pos;
            }
        }
    }

    /// Time-sliced update (one cube face per frame) shaded against `gi` and
    /// `scene` (direct lighting with shadows + irradiance bounce + emissive
    /// surfaces + sky IBL through windows/open sky).
    pub fn capture_one_face_gi(&mut self, gi: &GiScene, scene: &Scene) -> bool {
        self.capture_one_face(|o, d| shade_gi_ray(gi, scene, o, d))
    }

    /// Captures all 6 faces of every probe against `gi` and `scene`.
    pub fn capture_all_gi(&mut self, gi: &GiScene, scene: &Scene) {
        self.capture_all(|o, d| shade_gi_ray(gi, scene, o, d));
    }

    /// Emits GPU render-target setup commands to capture one cube face `face`
    /// (`0..6`) of probe `probe_idx` into cube target `target_id`.
    pub fn encode_face_capture_commands(
        &self,
        probe_idx: usize,
        face: usize,
        target_id: u32,
        far: f64,
        out: &mut CommandBuffer,
        mut draw_scene: impl FnMut(&mut CommandBuffer),
    ) {
        let Some(p) = self.probes.get(probe_idx) else {
            return;
        };
        let res = p.face_size.max(8);
        let f = face % 6;
        out.push(&Command::CreateTarget {
            id: target_id,
            width: res,
            height: res,
            format: TargetFormat::ShadowCube,
        });
        out.push(&Command::SetDepth {
            test: true,
            write: true,
        });
        out.push(&Command::SetBlend(Blend::Off));
        out.push(&Command::BindCubeFace {
            target: target_id,
            face: f as u32,
        });
        out.push(&Command::Viewport(res, res));
        out.push(&Command::Clear([0.0, 0.0, 0.0, 1.0]));
        let vp = cube_face_view_projection(p.spec.position, f, far);
        out.push(&Command::SetUniformMat4(Uniform::ViewProj, mat(&vp)));
        draw_scene(out);
        out.push(&Command::BindTarget(None));
    }
}

pub(super) fn scene_opaque_bounds(scene: &Scene) -> Option<Aabb> {
    let mut bounds = Aabb::EMPTY;
    let mut found = false;
    for (i, n) in scene.nodes.iter().enumerate() {
        if !n.visible
            || n.material.shading != Shading::Pbr
            || n.material.is_blended()
            || n.material.is_transmissive()
        {
            continue;
        }
        bounds = bounds.union(scene.world_bounds(NodeId(i)));
        found = true;
    }
    found.then_some(bounds)
}

pub(super) fn shade_gi_ray(gi: &GiScene, scene: &Scene, origin: Vec3, dir: Vec3) -> [f64; 3] {
    if let Some(hit) = gi.cast(origin, dir, 1.0e4) {
        if hit.inside {
            return [0.0; 3];
        }
        let Some(b) = gi.boxes.get(hit.index) else {
            return [0.0; 3];
        };
        let direct = gi.direct(hit.point, hit.normal);
        let bounce = if let Some(probes) = &scene.probes {
            probes.irradiance_or(gi.ambient_lux, hit.point, hit.normal)
        } else if let Some(ibl) = &scene.sky_ibl {
            ibl.sh.irradiance(hit.normal)
        } else {
            [gi.ambient_lux; 3]
        };
        core::array::from_fn(|k| b.emission[k] + (b.albedo[k] / PI) * (direct[k] + bounce[k]))
    } else if let Some(ibl) = &scene.sky_ibl {
        ibl.sample_prefiltered(dir, 0.0)
    } else if gi.sky[0] > 0.0 || gi.sky[1] > 0.0 || gi.sky[2] > 0.0 {
        gi.sky
    } else if gi.ambient_lux > 0.0 {
        [gi.ambient_lux / PI; 3]
    } else {
        [0.0; 3]
    }
}
