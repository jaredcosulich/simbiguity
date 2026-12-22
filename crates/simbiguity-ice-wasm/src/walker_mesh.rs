//! GPU-skinned winter walker mesh builder and shared smooth organic loft helper
//! for the frozen-lake showcase.

use std::vec;
use std::vec::Vec;

use simbiguity_locomotion::BodyPlan;
use simbiguity_math::float::{cos, sin};
use simbiguity_math::Vec3;
use simbiguity_render::{pack_skin_buffer, Mesh, SkinVertex};

/// One cross-section ring for lofted organic skinned meshes.
#[derive(Clone, Copy)]
pub(crate) struct LoftRing {
    pub center: Vec3,
    pub rx: f64,
    pub ry_top: f64,
    pub ry_bot: f64,
    pub skin: SkinVertex,
}

/// Smooth organic skinned mesh builder producing interleaved vertices, UV+tangent
/// surface attributes, and packed `[j0..j3, w0..w3]` GPU skin weights.
pub(crate) struct SkinnedLoftBuilder {
    positions: Vec<Vec3>,
    uvs: Vec<[f64; 2]>,
    tangents: Vec<Vec3>,
    skins: Vec<SkinVertex>,
    indices: Vec<u32>,
    seam_pairs: Vec<(usize, usize)>,
}

impl SkinnedLoftBuilder {
    pub(crate) fn new() -> Self {
        Self {
            positions: Vec::new(),
            uvs: Vec::new(),
            tangents: Vec::new(),
            skins: Vec::new(),
            indices: Vec::new(),
            seam_pairs: Vec::new(),
        }
    }

    #[cold]
    #[inline(never)]
    pub(crate) fn add_loft(&mut self, rings: &[LoftRing], segs: usize, up_hint: Vec3) {
        if rings.len() < 2 || segs < 4 {
            return;
        }
        let n_rings = rings.len();
        let stride = segs + 1;
        let base_v = self.positions.len() as u32;
        let mut arc_v = 0.0f64;

        for r in 0..n_rings {
            if r > 0 {
                arc_v += (rings[r].center - rings[r - 1].center).length() * 2.0;
            }
            let tang = if r == 0 {
                rings[1].center - rings[0].center
            } else if r + 1 == n_rings {
                rings[r].center - rings[r - 1].center
            } else {
                rings[r + 1].center - rings[r - 1].center
            }
            .normalize()
            .unwrap_or(Vec3::Y);

            let mut up = up_hint - tang * up_hint.dot(tang);
            if up.length() < 1e-6 {
                let alt = if tang.x.abs() < 0.9 { Vec3::X } else { Vec3::Z };
                up = alt - tang * alt.dot(tang);
            }
            let up = up.normalize().unwrap_or(Vec3::X);
            let right = tang.cross(up).normalize().unwrap_or(Vec3::Z);
            let up = right.cross(tang).normalize().unwrap_or(Vec3::X);

            let ring = rings[r];
            let row_start = self.positions.len();
            for k in 0..=segs {
                let u = k as f64 / segs as f64;
                let theta = u * core::f64::consts::TAU;
                let (c, s) = (cos(theta), sin(theta));
                let ry = if s >= 0.0 { ring.ry_top } else { ring.ry_bot };
                let p = ring.center + right * (ring.rx * c) + up * (ry * s);
                let dp_du = (right * (-ring.rx * s) + up * (ry * c))
                    .normalize()
                    .unwrap_or(right);
                self.positions.push(p);
                self.uvs.push([u, arc_v]);
                self.tangents.push(dp_du);
                self.skins.push(ring.skin);
            }
            self.seam_pairs.push((row_start, row_start + segs));
        }

        for r in 0..(n_rings - 1) {
            let row0 = base_v + (r * stride) as u32;
            let row1 = base_v + ((r + 1) * stride) as u32;
            for k in 0..(segs as u32) {
                let (a, b, c, d) = (row0 + k, row1 + k, row1 + k + 1, row0 + k + 1);
                self.indices.extend_from_slice(&[a, b, c, a, c, d]);
            }
        }

        let start_c = self.positions.len() as u32;
        self.positions.push(rings[0].center);
        self.uvs.push([0.5, 0.0]);
        self.tangents.push(Vec3::Z);
        self.skins.push(rings[0].skin);
        for k in 0..(segs as u32) {
            self.indices
                .extend_from_slice(&[start_c, base_v + k + 1, base_v + k]);
        }

        let end_c = self.positions.len() as u32;
        let last = rings[n_rings - 1];
        self.positions.push(last.center);
        self.uvs.push([0.5, arc_v]);
        self.tangents.push(Vec3::Z);
        self.skins.push(last.skin);
        let last_row = base_v + ((n_rings - 1) * stride) as u32;
        for k in 0..(segs as u32) {
            self.indices
                .extend_from_slice(&[end_c, last_row + k, last_row + k + 1]);
        }
    }

    /// Lofts a static rigid (`joint 0`) cross-section table `[x, y, z, rx, ry_top, ry_bot]`.
    #[cold]
    #[inline(never)]
    pub(crate) fn add_rigid_loft(
        &mut self,
        specs: &[[f32; 6]],
        offset: Vec3,
        segs: usize,
        up_hint: Vec3,
    ) {
        let s = SkinVertex::rigid(0);
        let rings: Vec<LoftRing> = specs
            .iter()
            .map(|r| LoftRing {
                center: offset + Vec3::new(f64::from(r[0]), f64::from(r[1]), f64::from(r[2])),
                rx: f64::from(r[3]),
                ry_top: f64::from(r[4]),
                ry_bot: f64::from(r[5]),
                skin: s,
            })
            .collect();
        self.add_loft(&rings, segs, up_hint);
    }

    /// Lofts a skinned cross-section table `([x, y, z, rx, ry_top, ry_bot], joint_a, joint_b, wb)`.
    #[cold]
    #[inline(never)]
    pub(crate) fn add_skinned_table(
        &mut self,
        specs: &[([f32; 6], u16, u16, f32)],
        offset: Vec3,
        segs: usize,
        up_hint: Vec3,
    ) {
        let rings: Vec<LoftRing> = specs
            .iter()
            .map(|&(r, ja, jb, wb)| LoftRing {
                center: offset + Vec3::new(f64::from(r[0]), f64::from(r[1]), f64::from(r[2])),
                rx: f64::from(r[3]),
                ry_top: f64::from(r[4]),
                ry_bot: f64::from(r[5]),
                skin: if wb == 0.0 {
                    SkinVertex::rigid(ja)
                } else {
                    SkinVertex::blend2(ja, jb, wb)
                },
            })
            .collect();
        self.add_loft(&rings, segs, up_hint);
    }

    #[cold]
    #[inline(never)]
    pub(crate) fn add_ellipsoid(
        &mut self,
        center: Vec3,
        rx: f64,
        ry: f64,
        rz: f64,
        skin: SkinVertex,
    ) {
        let mut rings = Vec::with_capacity(9);
        for i in 0..=8 {
            let t = i as f64 / 8.0;
            let phi = (t - 0.5) * core::f64::consts::PI;
            let x = center.x + rx * sin(phi);
            let radial = cos(phi).max(0.04);
            rings.push(LoftRing {
                center: Vec3::new(x, center.y, center.z),
                rx: rz * radial,
                ry_top: ry * radial,
                ry_bot: ry * radial,
                skin,
            });
        }
        self.add_loft(&rings, 14, Vec3::Y);
    }

    #[cold]
    #[inline(never)]
    pub(crate) fn finish(self) -> (Mesh, Vec<f32>) {
        let n = self.positions.len();
        let mut normals = vec![Vec3::ZERO; n];
        for tri in self.indices.chunks_exact(3) {
            let (i0, i1, i2) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
            let e1 = self.positions[i1] - self.positions[i0];
            let e2 = self.positions[i2] - self.positions[i0];
            let area_n = e1.cross(e2);
            normals[i0] += area_n;
            normals[i1] += area_n;
            normals[i2] += area_n;
        }
        for &(a, b) in &self.seam_pairs {
            let sum = normals[a] + normals[b];
            normals[a] = sum;
            normals[b] = sum;
        }
        let mut vertices = Vec::with_capacity(n * 6);
        let mut surface = Vec::with_capacity(n * 6);
        for (i, raw_n) in normals.iter().enumerate() {
            let p = self.positions[i];
            let nm = raw_n.normalize().unwrap_or(Vec3::Y);
            let uv = self.uvs[i];
            let t = (self.tangents[i] - nm * self.tangents[i].dot(nm))
                .normalize()
                .unwrap_or(Vec3::X);
            vertices.extend_from_slice(&[
                p.x as f32,
                p.y as f32,
                p.z as f32,
                nm.x as f32,
                nm.y as f32,
                nm.z as f32,
            ]);
            surface.extend_from_slice(&[
                uv[0] as f32,
                uv[1] as f32,
                t.x as f32,
                t.y as f32,
                t.z as f32,
                1.0,
            ]);
        }
        (
            Mesh {
                vertices,
                indices: self.indices,
                surface,
            },
            pack_skin_buffer(&self.skins),
        )
    }
}

/// GPU-skinned winter hiker mesh set in `Animal::human` COM-local bind pose:
/// parka + sleeves + backpack, insulated snow-pants + winter boots, and head + knit beanie.
pub(crate) struct SkinnedWalkerMeshes {
    pub parka: (Mesh, Vec<f32>),
    pub pants_boots: (Mesh, Vec<f32>),
    pub head_hat: (Mesh, Vec<f32>),
}

#[cold]
#[inline(never)]
fn add_walker_parka_and_arms(parka: &mut SkinnedLoftBuilder, pants: &mut SkinnedLoftBuilder) {
    const PARKA: &[([f32; 6], u16, u16, f32)] = &[
        ([0.0, -0.02, 0.0, 0.175, 0.135, 0.135], 0, 1, 0.35),
        ([0.0, 0.16, 0.0, 0.180, 0.145, 0.140], 0, 1, 0.80),
        ([0.005, 0.34, 0.0, 0.195, 0.150, 0.145], 1, 0, 0.0),
        ([0.008, 0.48, 0.0, 0.215, 0.135, 0.130], 1, 0, 0.0),
        ([0.005, 0.56, 0.0, 0.130, 0.105, 0.105], 1, 2, 0.55),
    ];
    parka.add_skinned_table(PARKA, Vec3::ZERO, 16, Vec3::X);

    const PACK: &[([f32; 6], u16, u16, f32)] = &[
        ([-0.18, 0.12, 0.0, 0.14, 0.085, 0.085], 1, 0, 0.0),
        ([-0.20, 0.30, 0.0, 0.15, 0.095, 0.095], 1, 0, 0.0),
        ([-0.18, 0.46, 0.0, 0.12, 0.070, 0.070], 1, 0, 0.0),
    ];
    parka.add_skinned_table(PACK, Vec3::ZERO, 12, Vec3::X);

    for &(z_side, up_b, lo_b) in &[(-0.20f64, 10u16, 11u16), (0.20, 12u16, 13u16)] {
        let sh = Vec3::new(0.01, 0.48, z_side);
        let dz = -(z_side.signum() as f32) * 0.03;
        let sleeve = [
            ([0.0, 0.02, dz, 0.075, 0.078, 0.078], 1, up_b, 0.45),
            ([0.0, -0.14, 0.0, 0.064, 0.066, 0.066], up_b, 0, 0.0),
            ([0.0, -0.30, 0.0, 0.056, 0.058, 0.058], up_b, lo_b, 0.50),
            ([0.0, -0.52, 0.0, 0.048, 0.048, 0.048], lo_b, 0, 0.0),
        ];
        parka.add_skinned_table(&sleeve, sh, 12, Vec3::X);
        pants.add_ellipsoid(
            sh + Vec3::new(0.0, -0.58, 0.0),
            0.045,
            0.052,
            0.038,
            SkinVertex::rigid(lo_b),
        );
    }
}

#[cold]
#[inline(never)]
fn add_walker_legs_and_head(
    pants: &mut SkinnedLoftBuilder,
    head: &mut SkinnedLoftBuilder,
    plan: &BodyPlan,
) {
    const PELVIS: &[([f32; 6], u16, u16, f32)] = &[
        ([0.0, -0.07, 0.0, 0.165, 0.120, 0.120], 0, 0, 0.0),
        ([0.0, 0.02, 0.0, 0.175, 0.125, 0.125], 0, 0, 0.0),
    ];
    pants.add_skinned_table(PELVIS, Vec3::ZERO, 14, Vec3::X);

    const BOOT_SHAPE: [[f32; 6]; 4] = [
        [-0.07, 0.048, 0.0, 0.052, 0.052, 0.048],
        [0.02, 0.050, 0.0, 0.056, 0.052, 0.050],
        [0.13, 0.038, 0.0, 0.054, 0.036, 0.038],
        [0.18, 0.026, 0.0, 0.036, 0.024, 0.026],
    ];

    let half_w = plan.hip_half_width_m;
    let upper = plan.upper_leg_m as f32;
    let total = (plan.upper_leg_m + plan.lower_leg_m) as f32;
    for &(z_side, up_b, lo_b, ft_b) in &[(-half_w, 4u16, 5u16, 6u16), (half_w, 7u16, 8u16, 9u16)] {
        let hip = Vec3::new(0.0, 0.0, z_side);
        let leg = [
            ([0.0, 0.03, 0.0, 0.095, 0.100, 0.100], 0, up_b, 0.50),
            ([0.0, -0.22, 0.0, 0.084, 0.088, 0.088], up_b, 0, 0.0),
            ([0.0, -upper, 0.0, 0.068, 0.072, 0.070], up_b, lo_b, 0.50),
            ([0.0, -upper - 0.20, 0.0, 0.066, 0.070, 0.068], lo_b, 0, 0.0),
            (
                [0.0, -total + 0.085, 0.0, 0.056, 0.060, 0.058],
                lo_b,
                ft_b,
                0.65,
            ),
        ];
        pants.add_skinned_table(&leg, hip, 12, Vec3::X);

        let foot = Vec3::new(0.0, -(plan.upper_leg_m + plan.lower_leg_m), z_side);
        let boot: [([f32; 6], u16, u16, f32); 4] = BOOT_SHAPE.map(|r| (r, ft_b, 0, 0.0));
        pants.add_skinned_table(&boot, foot, 12, Vec3::Y);
    }

    for &(x, y, rx, ry, rz) in &[
        (0.022, 0.72, 0.112, 0.122, 0.100),
        (0.008, 0.78, 0.118, 0.102, 0.108),
        (-0.015, 0.89, 0.040, 0.040, 0.040),
    ] {
        head.add_ellipsoid(Vec3::new(x, y, 0.0), rx, ry, rz, SkinVertex::rigid(3));
    }
}

/// Builds a sculpted, GPU-skinned winter walker matching `simbiguity_locomotion::Animal::human`
/// bone indices (`0..14`), ready to stride across the frozen lake.
#[cold]
#[inline(never)]
pub(crate) fn build_skinned_winter_walker(plan: &BodyPlan) -> SkinnedWalkerMeshes {
    let mut parka = SkinnedLoftBuilder::new();
    let mut pants = SkinnedLoftBuilder::new();
    let mut head = SkinnedLoftBuilder::new();

    add_walker_parka_and_arms(&mut parka, &mut pants);
    add_walker_legs_and_head(&mut pants, &mut head, plan);

    SkinnedWalkerMeshes {
        parka: parka.finish(),
        pants_boots: pants.finish(),
        head_hat: head.finish(),
    }
}
