//! Live local reflection probes: placement per room, cell, or outdoor area,
//! time-sliced cube capture (one face per frame), GGX octahedral mip-pyramid
//! prefiltering, and box-parallax projection shared with [`crate::bake`].
//!
//! Each probe captures local surroundings (walls, furniture, windows, street
//! buildings, glowing lamps) into a 6-face cube map and prefilters it into a
//! compact 5-mip octahedral GGX pyramid (`64 → 32 → 16 → 8 → 4`, packed into
//! `100 × 68` texels per probe). Up to [`MAX_REFL_PROBES`] probes stack
//! vertically into one float atlas uploaded via `Command::UploadReflectionProbes`
//! and sampled smoothly in both `pbr.frag` and `ssr.frag` (plus WGSL twins).

mod capture;
#[cfg(test)]
mod tests;

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_geometry::Aabb;
use simbiguity_math::{clamp_f64, float, Vec3};

use crate::ibl::sample_cube_faces;
use crate::ibl_pyramid::{
    oct_pyramid_atlas_size, prefilter_ggx_octahedral_pyramid_into, sample_oct_pyramid,
};

pub use self::capture::LiveReflectionProbe;
pub use crate::ibl_pyramid::box_parallax_direction;

/// Maximum simultaneous live local reflection probes uploaded to GPU shaders.
pub const MAX_REFL_PROBES: usize = 4;

/// Number of GGX roughness mip levels per reflection probe (`0.0..=1.0`).
pub const REFL_PROBE_MIP_COUNT: u32 = 5;

/// Default top-mip inner octahedral resolution for each local reflection probe.
pub const REFL_PROBE_TOP_INNER: u32 = 64;

/// Default cube-face capture resolution (`face_size × face_size` per face).
pub const REFL_PROBE_FACE_SIZE: u32 = 32;

/// Default smooth edge-blend distance (metres) outside a probe's influence box.
pub const REFL_PROBE_DEFAULT_BLEND: f64 = 0.6;

/// Outer-fade influence weight in `[0, 1]` of a reflection probe covering
/// `[box_min, box_max]` with edge fade `blend_distance` (metres).
///
/// Points anywhere inside `[box_min, box_max]` — including objects resting on
/// the floor or mounted on walls — get full weight `1.0`. Outside the box the
/// weight fades smoothly via Hermite smoothstep over `blend_distance` metres
/// into neighbouring probes or the 256² prefiltered sky.
pub fn box_influence_weight(
    world_pos: Vec3,
    box_min: Vec3,
    box_max: Vec3,
    blend_distance: f64,
) -> f64 {
    let ox = (box_min.x - world_pos.x)
        .max(world_pos.x - box_max.x)
        .max(0.0);
    let oy = (box_min.y - world_pos.y)
        .max(world_pos.y - box_max.y)
        .max(0.0);
    let oz = (box_min.z - world_pos.z)
        .max(world_pos.z - box_max.z)
        .max(0.0);
    let dist = float::sqrt(ox * ox + oy * oy + oz * oz);
    if dist <= 0.0 {
        return 1.0;
    }
    let b = blend_distance.max(1e-3);
    let t = clamp_f64(dist / b, 0.0, 1.0);
    1.0 - t * t * (3.0 - 2.0 * t)
}

/// Placement and box-parallax volume of one local reflection probe.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ReflectionProbeSpec {
    /// Capture centre of the probe in world space, metres.
    pub position: Vec3,
    /// Low corner of the room / street parallax and influence box, metres.
    pub box_min: Vec3,
    /// High corner of the room / street parallax and influence box, metres.
    pub box_max: Vec3,
    /// Smooth fade distance outside `[box_min, box_max]`, metres.
    pub blend_distance: f64,
}

impl ReflectionProbeSpec {
    /// Builds a reflection probe centred inside `bounds` (at eye/mid height)
    /// with default smooth edge blending.
    pub fn from_bounds(bounds: &Aabb) -> ReflectionProbeSpec {
        let center = (bounds.min + bounds.max) * 0.5;
        let size = bounds.size();
        let min_span = size.x.min(size.y).min(size.z).max(0.4);
        ReflectionProbeSpec {
            position: center,
            box_min: bounds.min,
            box_max: bounds.max,
            blend_distance: (min_span * 0.25).clamp(0.35, 1.5),
        }
    }
}

/// Live local reflection-probe set (up to [`MAX_REFL_PROBES`] probes) packed
/// into one vertical stack of octahedral GGX mip pyramids for GPU upload.
#[derive(Debug, Clone, PartialEq)]
pub struct ReflectionProbes {
    probes: Vec<LiveReflectionProbe>,
    mip_count: u32,
    top_inner: u32,
    atlas_width: u32,
    probe_height: u32,
    atlas_height: u32,
    texels: Vec<f32>,
    next_probe: usize,
    version: u64,
}

impl ReflectionProbes {
    /// Creates an empty (un-captured) probe set from up to [`MAX_REFL_PROBES`]
    /// placement specs using the default cube resolution (`32²`) and octahedral
    /// pyramid top mip (`64²`).
    pub fn from_specs(specs: &[ReflectionProbeSpec]) -> ReflectionProbes {
        Self::from_specs_sized(specs, REFL_PROBE_FACE_SIZE, REFL_PROBE_TOP_INNER)
    }

    /// Creates an un-captured probe set with explicit `face_size` and octahedral
    /// pyramid `top_inner`.
    pub fn from_specs_sized(
        specs: &[ReflectionProbeSpec],
        face_size: u32,
        top_inner: u32,
    ) -> ReflectionProbes {
        let top = top_inner.max(4);
        let mips = REFL_PROBE_MIP_COUNT;
        let (aw, ph) = oct_pyramid_atlas_size(mips, top);
        let probes: Vec<LiveReflectionProbe> = specs
            .iter()
            .take(MAX_REFL_PROBES)
            .map(|&s| LiveReflectionProbe::new(s, face_size))
            .collect();
        let count = probes.len() as u32;
        let ah = ph.saturating_mul(count.max(1));
        let texels = if count == 0 {
            Vec::new()
        } else {
            vec![0.0f32; (aw as usize) * (ah as usize) * 4]
        };
        ReflectionProbes {
            probes,
            mip_count: mips,
            top_inner: top,
            atlas_width: aw,
            probe_height: ph,
            atlas_height: ah,
            texels,
            next_probe: 0,
            version: 0,
        }
    }

    /// Number of active reflection probes (`0..=MAX_REFL_PROBES`).
    pub fn len(&self) -> usize {
        self.probes.len()
    }

    /// `true` when no reflection probes are placed.
    pub fn is_empty(&self) -> bool {
        self.probes.is_empty()
    }

    /// Read-only slice of the live probes.
    pub fn probes(&self) -> &[LiveReflectionProbe] {
        &self.probes
    }

    /// Packed GPU atlas dimensions `(width, height)` in texels.
    pub fn atlas_size(&self) -> (u32, u32) {
        (self.atlas_width, self.atlas_height)
    }

    /// Packed RGBA32F texels ready for [`crate::Command::UploadReflectionProbes`].
    pub fn texels(&self) -> &[f32] {
        &self.texels
    }

    /// Monotonic version tag bumped every time the prefiltered atlas changes.
    pub fn version(&self) -> u64 {
        self.version
    }

    /// Prefilters probe `probe_idx`'s 6 captured cube faces into its slice of
    /// the shared octahedral mip-pyramid atlas and bumps [`Self::version`].
    pub fn prefilter_probe(&mut self, probe_idx: usize) {
        let Some(p) = self.probes.get(probe_idx) else {
            return;
        };
        let face_size = p.face_size;
        let eval = |d: Vec3| sample_cube_faces(face_size, &p.faces, d);
        let y_off = (probe_idx as u32) * self.probe_height;
        prefilter_ggx_octahedral_pyramid_into(
            &eval,
            self.mip_count,
            self.top_inner,
            self.atlas_width,
            y_off,
            &mut self.texels,
        );
        self.version = self.version.wrapping_add(1).max(1);
    }

    /// Time-sliced update: captures exactly **one cube face** of the next
    /// probe in round-robin order using `eval_ray(origin, unit_dir)`.
    ///
    /// Re-prefilters the probe's GGX pyramid whenever all 6 faces of that
    /// probe have been captured (returning `true` when the GPU atlas updated).
    #[inline]
    pub fn capture_one_face(&mut self, eval_ray: impl Fn(Vec3, Vec3) -> [f64; 3]) -> bool {
        self.capture_one_face_dyn(&eval_ray)
    }

    #[inline(never)]
    fn capture_one_face_dyn(&mut self, eval_ray: &dyn Fn(Vec3, Vec3) -> [f64; 3]) -> bool {
        if self.probes.is_empty() {
            return false;
        }
        let p_idx = self.next_probe % self.probes.len();
        let face = self.probes[p_idx].next_face;
        self.probes[p_idx].capture_face(face, eval_ray);
        let next_face = (face + 1) % 6;
        self.probes[p_idx].next_face = next_face;
        if next_face == 0 {
            self.next_probe = (p_idx + 1) % self.probes.len();
        }
        if self.probes[p_idx].is_ready() {
            self.prefilter_probe(p_idx);
            true
        } else {
            false
        }
    }

    /// Captures all 6 faces of every probe and prefilters each probe's GGX
    /// mip pyramid once (startup / preset-switch path).
    #[inline]
    pub fn capture_all(&mut self, eval_ray: impl Fn(Vec3, Vec3) -> [f64; 3]) {
        self.capture_all_dyn(&eval_ray);
    }

    #[inline(never)]
    fn capture_all_dyn(&mut self, eval_ray: &dyn Fn(Vec3, Vec3) -> [f64; 3]) {
        for p_idx in 0..self.probes.len() {
            for face in 0..6 {
                self.probes[p_idx].capture_face(face, eval_ray);
            }
            self.probes[p_idx].next_face = 0;
            self.prefilter_probe(p_idx);
        }
        self.next_probe = 0;
    }

    /// Evaluates the blended, box-parallax-corrected local reflection radiance
    /// (nits `cd/m²`) and total probe influence weight `∈ [0, 1]` at
    /// `world_pos` along reflection direction `refl_dir` and perceptual
    /// `roughness ∈ [0, 1]` (CPU twin of `pbr.frag` / `ssr.frag`).
    pub fn sample(&self, world_pos: Vec3, refl_dir: Vec3, roughness: f64) -> ([f64; 3], f64) {
        if self.probes.is_empty() || self.texels.is_empty() {
            return ([0.0; 3], 0.0);
        }
        let Some(r_unit) = refl_dir.normalize() else {
            return ([0.0; 3], 0.0);
        };
        let mut sum = [0.0f64; 3];
        let mut w_sum = 0.0f64;
        let mut max_cov = 0.0f64;

        for (i, p) in self.probes.iter().enumerate() {
            if !p.is_ready() {
                continue;
            }
            let s = p.spec;
            let outer = box_influence_weight(world_pos, s.box_min, s.box_max, s.blend_distance);
            if outer <= 1e-4 {
                continue;
            }
            if outer > max_cov {
                max_cov = outer;
            }
            let center = (s.box_min + s.box_max) * 0.5;
            let half = (s.box_max - s.box_min) * 0.5;
            let rx = float::abs(world_pos.x - center.x) / half.x.max(1e-4);
            let ry = float::abs(world_pos.y - center.y) / half.y.max(1e-4);
            let rz = float::abs(world_pos.z - center.z) / half.z.max(1e-4);
            let inner_prio = (1.0 - rx.max(ry).max(rz)).max(0.0) + 0.05;
            let w = outer * inner_prio;

            let dir = box_parallax_direction(world_pos, r_unit, s.box_min, s.box_max, s.position);
            let col = sample_oct_pyramid(
                &self.texels,
                self.atlas_width,
                (i as u32) * self.probe_height,
                self.mip_count,
                self.top_inner,
                dir,
                roughness,
            );
            sum[0] += col[0] * w;
            sum[1] += col[1] * w;
            sum[2] += col[2] * w;
            w_sum += w;
        }
        if w_sum > 1e-6 {
            (
                [sum[0] / w_sum, sum[1] / w_sum, sum[2] / w_sum],
                clamp_f64(max_cov, 0.0, 1.0),
            )
        } else {
            ([0.0; 3], 0.0)
        }
    }

    /// Packs the GPU uniform vectors into a [`ReflectionProbeUniforms`] bundle.
    pub fn uniforms(&self) -> ReflectionProbeUniforms {
        let mut pos = [[0.0f32; 4]; 4];
        let mut bmin = [[0.0f32; 4]; 4];
        let mut bmax = [[0.0f32; 4]; 4];
        let mut ready_count = 0u32;
        for (i, p) in self.probes.iter().take(MAX_REFL_PROBES).enumerate() {
            let ready = p.is_ready();
            if ready {
                ready_count += 1;
            }
            let s = p.spec;
            pos[i] = [
                s.position.x as f32,
                s.position.y as f32,
                s.position.z as f32,
                s.blend_distance.max(1e-3) as f32,
            ];
            bmin[i] = [
                s.box_min.x as f32,
                s.box_min.y as f32,
                s.box_min.z as f32,
                if ready { 1.0 } else { 0.0 },
            ];
            bmax[i] = [
                s.box_max.x as f32,
                s.box_max.y as f32,
                s.box_max.z as f32,
                0.0,
            ];
        }
        let params = [
            if ready_count > 0 {
                self.probes.len().min(MAX_REFL_PROBES) as f32
            } else {
                0.0
            },
            self.mip_count as f32,
            self.top_inner as f32,
            self.probe_height as f32,
        ];
        ReflectionProbeUniforms {
            params,
            pos,
            box_min: bmin,
            box_max: bmax,
        }
    }
}

/// Packed GPU uniform bundle for [`ReflectionProbes`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ReflectionProbeUniforms {
    /// `[active_count, mip_count, top_inner, probe_height]`.
    pub params: [f32; 4],
    /// Per-probe `[cx, cy, cz, blend_distance]`.
    pub pos: [[f32; 4]; 4],
    /// Per-probe `[min_x, min_y, min_z, ready_flag]`.
    pub box_min: [[f32; 4]; 4],
    /// Per-probe `[max_x, max_y, max_z, 0.0]`.
    pub box_max: [[f32; 4]; 4],
}
