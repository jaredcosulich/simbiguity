//! Discrete minimal surfaces by triangle-mesh area-gradient flow, analytic
//! catenoid solutions, pinch-off collapse, and the Goldschmidt switch to two
//! flat discs.
//!
//! Each relaxation step moves free vertices down the exact triangle-area
//! gradient `∇_v A = ½ ∑_tri (n × e_opp) / |n|` (mathematically equivalent to
//! the cotangent Laplacian, while remaining non-singular on non-manifold
//! Plateau junctions where three films meet along one border).

use alloc::vec;
use alloc::vec::Vec;
use core::f64::consts::PI;

use simbiguity_core::{Seconds, Simulation, Snapshot};
use simbiguity_math::{float, Vec3};

use crate::catenoid::{build_cylinder_mesh, build_two_discs_mesh};
pub use crate::catenoid::{
    catenoid_area, catenoid_neck_radius, critical_separation_ratio, goldschmidt_ratio,
    two_discs_area,
};
use crate::error::{check_non_negative, check_positive, FilmsError};

/// Internal mesh topology metadata distinguishing a catenoid between coaxial
/// rings from a general wire-frame minimal surface (such as a tetrahedral
/// Plateau frame).
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum SoapMeshKind {
    /// Coaxial rings of radius `ring_radius` at `z = ±separation/2` with
    /// `n_theta` circumferential and `n_z` axial segments.
    Catenoid {
        ring_radius: f64,
        separation: f64,
        n_theta: usize,
        n_z: usize,
    },
    /// Regular tetrahedral wire frame with `4` internal Plateau borders meeting
    /// at a central junction vertex.
    TetrahedralFrame {
        edge_length: f64,
        center_vertex: usize,
        border_polylines: [Vec<usize>; 4],
    },
    /// Arbitrary user-supplied minimal-surface mesh.
    Custom,
}

/// Observable state of [`SoapMesh`].
#[derive(Debug, Clone, PartialEq)]
pub struct SoapMeshState {
    /// Vertex positions in 3-D space.
    pub vertices: Vec<Vec3>,
    /// Triangle index triples `[i0, i1, i2]`.
    pub triangles: Vec<[usize; 3]>,
    /// Whether each vertex is pinned to a boundary wire (`true` = fixed).
    pub fixed: Vec<bool>,
    /// Whether a catenoid neck has pinched off and switched to two flat discs.
    pub pinched: bool,
    /// Elapsed simulation time (s).
    pub time_s: f64,
    /// Total relaxation steps completed.
    pub steps: u64,
}

/// External inputs accepted by [`SoapMesh`] via [`Simulation::apply`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SoapMeshInput {
    /// Updates the coaxial ring separation `h` for a catenoid mesh (re-seeding
    /// the cylinder if previously pinched below critical separation).
    SetSeparation(f64),
    /// Sets the per-step area-gradient relaxation factor (`0 < ω <= 0.85`).
    SetRelaxationFactor(f64),
}

/// Complete serialisable snapshot of [`SoapMesh`].
#[derive(Debug, Clone, PartialEq)]
pub struct SoapMeshSnapshot {
    state: SoapMeshState,
    kind: SoapMeshKind,
    relaxation_factor: f64,
    max_step_fraction: f64,
    vel: Vec<Vec3>,
}

/// Triangle-mesh minimal surface relaxed by area-gradient flow, implementing
/// [`Simulation`] and [`Snapshot`].
#[derive(Debug, Clone, PartialEq)]
pub struct SoapMesh {
    pub(crate) state: SoapMeshState,
    pub(crate) kind: SoapMeshKind,
    relaxation_factor: f64,
    max_step_fraction: f64,
    pub(crate) vel: Vec<Vec3>,
    pub(crate) grad_scratch: Vec<Vec3>,
    pub(crate) stiff_scratch: Vec<f64>,
}

impl SoapMesh {
    /// Builds a cylindrical soap film between two coaxial wire rings of radius
    /// `ring_radius` at `z = ±separation / 2`, ready to relax into a catenoid
    /// (or pinch off into two flat discs past `h / R ≈ 1.3255`).
    ///
    /// `resolution = (n_theta, n_z)` sets the circumferential and axial
    /// subdivisions (`n_theta >= 12`, `n_z >= 4`).
    pub fn catenoid_between_rings(
        ring_radius: f64,
        separation: f64,
        resolution: (usize, usize),
    ) -> Result<Self, FilmsError> {
        let r = check_positive("ring_radius", ring_radius)?;
        let h = check_non_negative("separation", separation)?;
        let (n_theta, n_z) = resolution;
        if n_theta < 12 {
            return Err(FilmsError::InvalidGeometry {
                name: "n_theta",
                value: n_theta,
            });
        }
        if n_z < 4 {
            return Err(FilmsError::InvalidGeometry {
                name: "n_z",
                value: n_z,
            });
        }

        let (vertices, triangles, fixed) = build_cylinder_mesh(r, h, n_theta, n_z);
        Ok(Self::from_internal(
            vertices,
            triangles,
            fixed,
            SoapMeshKind::Catenoid {
                ring_radius: r,
                separation: h,
                n_theta,
                n_z,
            },
        ))
    }

    /// Constructs a `SoapMesh` from custom vertices, triangle indices, and
    /// fixed-vertex boundary flags.
    pub fn from_parts(
        vertices: Vec<Vec3>,
        triangles: Vec<[usize; 3]>,
        fixed: Vec<bool>,
    ) -> Result<Self, FilmsError> {
        if vertices.len() < 3 || vertices.len() != fixed.len() {
            return Err(FilmsError::InvalidGeometry {
                name: "vertices",
                value: vertices.len(),
            });
        }
        for tri in &triangles {
            if tri[0] >= vertices.len() || tri[1] >= vertices.len() || tri[2] >= vertices.len() {
                return Err(FilmsError::InvalidGeometry {
                    name: "triangle_index",
                    value: tri[0].max(tri[1]).max(tri[2]),
                });
            }
        }
        Ok(Self::from_internal(
            vertices,
            triangles,
            fixed,
            SoapMeshKind::Custom,
        ))
    }

    pub(crate) fn from_internal(
        vertices: Vec<Vec3>,
        triangles: Vec<[usize; 3]>,
        fixed: Vec<bool>,
        kind: SoapMeshKind,
    ) -> Self {
        let n_verts = vertices.len();
        Self {
            state: SoapMeshState {
                vertices,
                triangles,
                fixed,
                pinched: false,
                time_s: 0.0,
                steps: 0,
            },
            kind,
            relaxation_factor: 0.65,
            max_step_fraction: 0.35,
            vel: vec![Vec3::ZERO; n_verts],
            grad_scratch: vec![Vec3::ZERO; n_verts],
            stiff_scratch: vec![0.0; n_verts],
        }
    }

    /// Vertex positions.
    pub fn vertices(&self) -> &[Vec3] {
        &self.state.vertices
    }

    /// Triangle indices.
    pub fn triangles(&self) -> &[[usize; 3]] {
        &self.state.triangles
    }

    /// Boundary-pinned vertex flags.
    pub fn fixed(&self) -> &[bool] {
        &self.state.fixed
    }

    /// Whether a catenoid mesh has pinched off into two flat discs.
    pub fn pinched(&self) -> bool {
        self.state.pinched
    }

    /// For a catenoid mesh, returns `(ring_radius, separation)`.
    pub fn ring_dimensions(&self) -> Option<(f64, f64)> {
        match self.kind {
            SoapMeshKind::Catenoid {
                ring_radius,
                separation,
                ..
            } => Some((ring_radius, separation)),
            _ => None,
        }
    }

    /// Updates ring separation `new_separation` on a catenoid mesh, smoothly
    /// stretching the fixed boundary rings (or rebuilding a smooth film if the
    /// rings are brought back together after a snap).
    pub fn set_separation(&mut self, new_separation: f64) -> Result<(), FilmsError> {
        let h_new = check_non_negative("separation", new_separation)?;
        let SoapMeshKind::Catenoid {
            ring_radius,
            separation: h_old,
            n_theta,
            n_z,
        } = self.kind
        else {
            return Ok(());
        };

        if self.state.pinched {
            if h_new <= ring_radius * critical_separation_ratio() * 0.99 {
                let (v, t, f) = build_cylinder_mesh(ring_radius, h_new, n_theta, n_z);
                self.reset_mesh_topology(v, t, f, false);
            } else {
                let (v, t, f) = build_two_discs_mesh(ring_radius, h_new, n_theta);
                self.reset_mesh_topology(v, t, f, true);
            }
        } else if h_old > 1e-12 {
            let scale_z = h_new / h_old;
            for v in &mut self.state.vertices {
                v.z *= scale_z;
            }
            self.vel.fill(Vec3::ZERO);
        } else {
            let (v, t, f) = build_cylinder_mesh(ring_radius, h_new, n_theta, n_z);
            self.reset_mesh_topology(v, t, f, false);
        }

        self.kind = SoapMeshKind::Catenoid {
            ring_radius,
            separation: h_new,
            n_theta,
            n_z,
        };
        Ok(())
    }

    /// Total surface area `∑ ½ |(p₁ − p₀) × (p₂ − p₀)|` of all triangles.
    pub fn area(&self) -> f64 {
        let mut total = 0.0;
        for &[i0, i1, i2] in &self.state.triangles {
            let p0 = self.state.vertices[i0];
            let p1 = self.state.vertices[i1];
            let p2 = self.state.vertices[i2];
            total += 0.5 * (p1 - p0).cross(p2 - p0).length();
        }
        total
    }

    /// Minimum cylindrical radius `√(x² + y²)` across interior rings of a
    /// catenoid mesh (`0.0` once pinched into two flat discs).
    pub fn neck_radius(&self) -> f64 {
        if self.state.pinched {
            return 0.0;
        }
        match self.kind {
            SoapMeshKind::Catenoid { n_theta, n_z, .. } => {
                let mut min_r = f64::INFINITY;
                for iz in 1..n_z {
                    let mut ring_sum = 0.0;
                    for it in 0..n_theta {
                        let v = self.state.vertices[iz * n_theta + it];
                        ring_sum += float::sqrt(v.x * v.x + v.y * v.y);
                    }
                    let ring_r = ring_sum / n_theta as f64;
                    if ring_r < min_r {
                        min_r = ring_r;
                    }
                }
                if min_r.is_finite() {
                    min_r
                } else {
                    0.0
                }
            }
            _ => self
                .state
                .vertices
                .iter()
                .map(|v| float::sqrt(v.x * v.x + v.y * v.y))
                .fold(f64::INFINITY, f64::min),
        }
    }

    /// Runs `steps` iterations of Jacobi-preconditioned triangle-area gradient
    /// flow, checking for catenoid pinch-off and re-equalising axial rings
    /// periodically so triangles stay well-shaped.
    pub fn relax(&mut self, steps: usize) {
        if self.state.pinched || steps == 0 {
            return;
        }
        let n_verts = self.state.vertices.len();
        if self.vel.len() != n_verts {
            self.vel.resize(n_verts, Vec3::ZERO);
        }
        if self.grad_scratch.len() != n_verts {
            self.grad_scratch.resize(n_verts, Vec3::ZERO);
            self.stiff_scratch.resize(n_verts, 0.0);
        }

        let char_len = match self.kind {
            SoapMeshKind::Catenoid {
                ring_radius,
                separation,
                n_theta,
                n_z,
            } => {
                let dtheta = (2.0 * PI * ring_radius) / n_theta as f64;
                let dz = (separation / n_z as f64).max(1e-6);
                dtheta.min(dz)
            }
            SoapMeshKind::TetrahedralFrame { edge_length, .. } => edge_length * 0.14,
            SoapMeshKind::Custom => 0.1,
        };
        let max_disp = (char_len * self.max_step_fraction).max(1e-6);
        let omega = self.relaxation_factor;
        let beta = match self.kind {
            SoapMeshKind::TetrahedralFrame { .. } => 0.80_f64,
            _ => 0.84_f64,
        };

        for s in 0..steps {
            self.accumulate_area_gradient();

            // O'Donoghue–Candès adaptive restart: reset momentum whenever
            // aggregate velocity opposes the descent direction.
            let mut g_dot_v = 0.0;
            for i in 0..n_verts {
                if !self.state.fixed[i] {
                    g_dot_v += self.grad_scratch[i].dot(self.vel[i]);
                }
            }
            let use_beta = if g_dot_v > 0.0 { 0.0 } else { beta };

            for i in 0..n_verts {
                if self.state.fixed[i] {
                    continue;
                }
                let k = self.stiff_scratch[i];
                if k <= 1e-18 {
                    continue;
                }
                let raw = self.grad_scratch[i] * (-omega / k);
                let mut delta = self.vel[i] * use_beta + raw;
                let len = delta.length();
                if len > max_disp {
                    delta = delta * (max_disp / len);
                }
                self.vel[i] = delta;
                self.state.vertices[i] += delta;
            }

            self.state.steps += 1;

            match self.kind {
                SoapMeshKind::Catenoid {
                    ring_radius,
                    separation,
                    n_theta,
                    n_z,
                } => {
                    if (s + 1) % 8 == 0 {
                        self.equalise_catenoid_rings(n_theta, n_z);
                    }
                    let cell_size = (2.0 * PI * ring_radius / n_theta as f64)
                        .min((separation / n_z as f64).max(1e-6));
                    let pinch_threshold = (2.0 * cell_size).min(0.22 * ring_radius);
                    if self.neck_radius() < pinch_threshold {
                        let (v, t, f) = build_two_discs_mesh(ring_radius, separation, n_theta);
                        self.reset_mesh_topology(v, t, f, true);
                        break;
                    }
                }
                SoapMeshKind::TetrahedralFrame { .. } => {
                    if (s + 1) % 8 == 0 && s + 64 < steps {
                        self.equalise_tetra_borders();
                    }
                }
                SoapMeshKind::Custom => {}
            }
        }
    }

    /// Deterministic 64-bit FNV-1a fingerprint of the mesh state.
    pub fn fingerprint(&self) -> u64 {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        let mix = |hash: &mut u64, word: u64| {
            for b in word.to_le_bytes() {
                *hash ^= u64::from(b);
                *hash = hash.wrapping_mul(0x0100_0000_01b3);
            }
        };
        mix(&mut h, self.state.time_s.to_bits());
        mix(&mut h, self.state.steps);
        mix(&mut h, u64::from(self.state.pinched));
        mix(&mut h, self.state.vertices.len() as u64);
        for v in &self.state.vertices {
            mix(&mut h, v.x.to_bits());
            mix(&mut h, v.y.to_bits());
            mix(&mut h, v.z.to_bits());
        }
        h
    }
}

impl Simulation for SoapMesh {
    type State = SoapMeshState;
    type Input = SoapMeshInput;

    fn step(&mut self, dt: Seconds) {
        let dt_s = dt.get();
        if !dt_s.is_finite() || dt_s <= 0.0 {
            return;
        }
        let sub = (float::round(dt_s * 60.0) as usize).clamp(1, 200);
        self.relax(sub);
        self.state.time_s += dt_s;
    }

    fn apply(&mut self, input: Self::Input) {
        match input {
            SoapMeshInput::SetSeparation(h) => {
                let _ = self.set_separation(h);
            }
            SoapMeshInput::SetRelaxationFactor(w) if w.is_finite() && w > 0.0 && w <= 0.85 => {
                self.relaxation_factor = w;
            }
            _ => {}
        }
    }

    fn state(&self) -> &Self::State {
        &self.state
    }
}

impl Snapshot for SoapMesh {
    type Snapshot = SoapMeshSnapshot;

    fn snapshot(&self) -> Self::Snapshot {
        SoapMeshSnapshot {
            state: self.state.clone(),
            kind: self.kind.clone(),
            relaxation_factor: self.relaxation_factor,
            max_step_fraction: self.max_step_fraction,
            vel: self.vel.clone(),
        }
    }

    fn restore(&mut self, snapshot: &Self::Snapshot) {
        self.state = snapshot.state.clone();
        self.kind = snapshot.kind.clone();
        self.relaxation_factor = snapshot.relaxation_factor;
        self.max_step_fraction = snapshot.max_step_fraction;
        self.vel = snapshot.vel.clone();
        self.grad_scratch
            .resize(self.state.vertices.len(), Vec3::ZERO);
        self.stiff_scratch.resize(self.state.vertices.len(), 0.0);
    }
}
