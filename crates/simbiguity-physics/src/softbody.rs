//! Volumetric deformable soft bodies solved with stable neo-Hookean XPBD and
//! von Mises plasticity.
//!
//! # Stable neo-Hookean XPBD (Macklin & Müller 2021)
//!
//! Each tetrahedron stores the inverse of its rest-shape matrix `Q = D_m⁻¹`,
//! so its deformation gradient is `F = D_s · Q` where `D_s = [x₁−x₀, x₂−x₀, x₃−x₀]`.
//! From Young's modulus `E` and Poisson's ratio `ν`, the Lamé parameters are
//! `μ = E / (2(1 + ν))` and `λ = Eν / ((1 + ν)(1 − 2ν))`. Using the shifted
//! stable neo-Hookean parameters `μ_s = μ`, `λ_s = λ + μ` and `γ = 1 + μ_s / λ_s`
//! (Smith et al. 2018) matches small-strain linear elasticity exactly while
//! remaining smooth and well-behaved under inversion (`det(F) ≤ 0`) and near
//! incompressibility (`ν → 0.5`).
//!
//! The elastic energy of a tetrahedron of rest volume `V` splits into two
//! constraints solved together as a coupled 2×2 XPBD system per tetrahedron:
//! - Deviatoric: `C_D(F) = ‖F‖_F`, compliance `α_D = 1 / (μ_s · V)`
//! - Hydrostatic: `C_H(F) = det(F) − γ`, compliance `α_H = 1 / (λ_s · V)`
//!
//! Solving `(C_D, C_H)` together makes the rest state `F = I` an exact fixed
//! point (`Δx = 0` on the very first pass) and prevents locking as `ν → 0.5`.
//! Tetrahedra are grouped into deterministic graph-coloured batches so no two
//! tetrahedra in the same batch share a vertex.
//!
//! # Plasticity (Müller & Gross 2004; O'Brien et al. 2002)
//!
//! When a material has a von Mises yield strength `σ_y`, the right Cauchy–Green
//! tensor `C_e = F_eᵀ F_e` is eigendecomposed into principal stretches `s_i`
//! and logarithmic (Hencky) strains `e_i = ln(s_i)`. Whenever the von Mises
//! stress `σ_vm = √6 · μ · ‖dev(e)‖` exceeds `σ_y`, the excess deviatoric
//! strain flows permanently into the rest shape (`Q ← Q · ΔF_p⁻¹`), which is
//! strictly volume-preserving (`det(ΔF_p) = 1`) and capped by
//! [`SoftBodyMaterial::max_plastic_strain`].

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_geometry::{SurfaceEmbedding, TetMesh};
use simbiguity_math::vec::Vec3;

use crate::cloth_collider::Collider;
use crate::error::PhysicsError;
use crate::xpbd::Pin;

mod color_batches;
mod contacts;
mod kernel;
#[cfg(not(target_arch = "wasm32"))]
mod kernel_x2;
mod mat3;
mod material;
mod plasticity;
mod queries;
mod step;

use color_batches::build_tet_cache;
#[cfg(not(target_arch = "wasm32"))]
use color_batches::TetColorBatches;
use material::positive;
pub use material::SoftBodyMaterial;

#[cfg(test)]
pub(crate) use color_batches::TetPair;
#[cfg(test)]
pub(crate) use contacts::resolve_softbody_contacts;
#[cfg(test)]
pub(crate) use kernel::{graph_color_tets, project_neo_hookean_tet, symmetric_eigen_3x3};
#[cfg(test)]
pub(crate) use kernel_x2::project_neo_hookean_pair;
#[cfg(test)]
pub(crate) use mat3::Mat3;
#[cfg(not(test))]
use mat3::Mat3;

/// Contiguous per-tetrahedron solver state laid out in graph-coloured order.
#[derive(Debug, Clone, Copy)]
pub(crate) struct TetSolveData {
    pub(crate) t: [u32; 4],
    pub(crate) orig_idx: u32,
    pub(crate) q: Mat3,
    pub(crate) vol: f64,
    pub(crate) alpha_d: f64,
    pub(crate) alpha_h: f64,
    pub(crate) lambda_d: f64,
    pub(crate) lambda_h: f64,
}

/// A volumetric deformable solid simulated with stable neo-Hookean XPBD.
#[derive(Debug, Clone)]
pub struct SoftBody {
    /// Current vertex positions, metres.
    pub positions: Vec<Vec3>,
    /// Rest vertex positions, metres.
    pub rest_positions: Vec<Vec3>,
    /// Current vertex velocities, m/s.
    pub velocities: Vec<Vec3>,
    /// Lumped vertex masses, kg (each tet gives a quarter of its mass to each corner).
    pub masses: Vec<f64>,
    /// Inverse vertex masses (`0` for pinned vertices).
    pub inv_mass: Vec<f64>,
    /// Per-vertex external forces applied on every substep, newtons.
    pub external_forces: Vec<Vec3>,
    /// Tetrahedral connectivity `[v0, v1, v2, v3]`.
    pub tets: Vec<[u32; 4]>,
    /// Rest volumes of each tetrahedron, m³.
    pub rest_volumes: Vec<f64>,
    /// Boundary surface triangles for rendering when no embedded mesh is attached.
    pub surface_triangles: Vec<[u32; 3]>,
    /// Surface vertex indices used for contact checks.
    pub surface_vertices: Vec<usize>,
    /// Optional high-resolution render mesh skinned to this tet mesh.
    pub surface_embedding: Option<SurfaceEmbedding>,
    /// Material properties (modulus, Poisson's ratio, yield strength).
    pub material: SoftBodyMaterial,
    /// Pinned vertices held at fixed targets.
    pub pins: Vec<Pin>,
    /// Extra analytical colliders (reusing `cloth_collider::Collider`).
    pub colliders: Vec<Collider>,
    /// Contact thickness offset, metres.
    pub thickness: f64,
    /// Number of XPBD substeps per [`SoftBody::step`].
    pub substeps: u32,
    /// Number of constraint sweeps per substep.
    pub iterations: u32,
    /// Linear velocity damping rate (1/s).
    pub damping: f64,
    /// Accumulated equivalent plastic strain per tetrahedron.
    pub plastic_strains: Vec<f64>,
    /// Initial inverse rest-shape matrix `Q₀` per tetrahedron (original order).
    initial_inv_rest: Vec<Mat3>,
    /// Batch boundaries into the graph-coloured tet order (`color_offsets.len() == num_colors + 1`).
    color_offsets: Vec<usize>,
    /// Graph-coloured per-tet solver data (connectivity, `Q`, volume, cached compliances, lambdas).
    tet_cache: Vec<TetSolveData>,
    /// Pre-packed 2-wide SoA colour batches matching `tet_cache` and `color_offsets`.
    #[cfg(not(target_arch = "wasm32"))]
    color_batches: TetColorBatches,
    /// Cache key `(inv_h2_bits, mu_bits, lam_bits)` for `tet_cache[..].alpha_*`.
    cached_compliance_key: (u64, u64, u64),
    /// Reusable substep buffer.
    prev: Vec<Vec3>,
}

impl SoftBody {
    /// Creates a soft body from a validated [`TetMesh`] and [`SoftBodyMaterial`].
    pub fn new(tet_mesh: TetMesh, material: SoftBodyMaterial) -> Result<Self, PhysicsError> {
        if tet_mesh.tets.is_empty() || tet_mesh.vertices.is_empty() {
            return Err(PhysicsError::InvalidMesh);
        }
        let n_verts = tet_mesh.vertices.len();
        let n_tets = tet_mesh.tets.len();

        let mut masses = vec![0.0; n_verts];
        let mut inv_rest = Vec::with_capacity(n_tets);

        for (t, &vol) in tet_mesh.tets.iter().zip(&tet_mesh.rest_volumes) {
            let p0 = tet_mesh.vertices[t[0] as usize];
            let p1 = tet_mesh.vertices[t[1] as usize];
            let p2 = tet_mesh.vertices[t[2] as usize];
            let p3 = tet_mesh.vertices[t[3] as usize];
            let dm = Mat3::from_cols(p1 - p0, p2 - p0, p3 - p0);
            let q = dm.inverse().ok_or(PhysicsError::InvalidMesh)?;
            inv_rest.push(q);

            let tet_mass = material.density * vol;
            if !positive(tet_mass) {
                return Err(PhysicsError::NonPositiveMass);
            }
            let corner_mass = tet_mass * 0.25;
            for &vi in t {
                masses[vi as usize] += corner_mass;
            }
        }

        let mut inv_mass = vec![0.0; n_verts];
        for i in 0..n_verts {
            if masses[i] > 0.0 {
                inv_mass[i] = 1.0 / masses[i];
            }
        }

        let (tet_cache, color_offsets) =
            build_tet_cache(n_verts, &tet_mesh.tets, &tet_mesh.rest_volumes, &inv_rest);
        #[cfg(not(target_arch = "wasm32"))]
        let color_batches = TetColorBatches::from_tet_cache(&tet_cache, &color_offsets);
        let surface_vertices = tet_mesh.surface_vertices();

        Ok(Self {
            rest_positions: tet_mesh.vertices.clone(),
            positions: tet_mesh.vertices,
            velocities: vec![Vec3::ZERO; n_verts],
            masses,
            inv_mass,
            external_forces: vec![Vec3::ZERO; n_verts],
            tets: tet_mesh.tets,
            rest_volumes: tet_mesh.rest_volumes,
            surface_triangles: tet_mesh.surface_triangles,
            surface_vertices,
            surface_embedding: None,
            material,
            pins: Vec::new(),
            colliders: Vec::new(),
            thickness: 0.002,
            substeps: 8,
            iterations: 1,
            damping: 0.0,
            plastic_strains: vec![0.0; n_tets],
            initial_inv_rest: inv_rest,
            color_offsets,
            tet_cache,
            #[cfg(not(target_arch = "wasm32"))]
            color_batches,
            cached_compliance_key: (0, 0, 0),
            prev: vec![Vec3::ZERO; n_verts],
        })
    }

    /// Number of independent graph-colour constraint batches.
    pub fn color_batch_count(&self) -> usize {
        self.color_offsets.len().saturating_sub(1)
    }

    /// Attaches a barycentrically embedded render surface mesh.
    pub fn attach_surface(&mut self, embedding: SurfaceEmbedding) {
        self.surface_embedding = Some(embedding);
    }

    /// Pins vertex `i` at its current position.
    pub fn pin(&mut self, i: usize) -> Result<(), PhysicsError> {
        let target = *self
            .positions
            .get(i)
            .ok_or(PhysicsError::IndexOutOfBounds)?;
        self.pin_to(i, target)
    }

    /// Pins vertex `i` to `target`, or updates its pin target if already pinned.
    pub fn pin_to(&mut self, i: usize, target: Vec3) -> Result<(), PhysicsError> {
        if i >= self.positions.len() {
            return Err(PhysicsError::IndexOutOfBounds);
        }
        self.inv_mass[i] = 0.0;
        self.positions[i] = target;
        self.velocities[i] = Vec3::ZERO;
        if let Some(p) = self.pins.iter_mut().find(|p| p.particle == i) {
            p.target = target;
        } else {
            self.pins.push(Pin {
                particle: i,
                target,
            });
        }
        Ok(())
    }

    /// Releases vertex `i` from its pin.
    pub fn unpin(&mut self, i: usize) -> Result<(), PhysicsError> {
        if i >= self.positions.len() {
            return Err(PhysicsError::IndexOutOfBounds);
        }
        self.pins.retain(|p| p.particle != i);
        if self.masses[i] > 0.0 {
            self.inv_mass[i] = 1.0 / self.masses[i];
        }
        Ok(())
    }

    /// Sets an external force (newtons) on vertex `i`.
    pub fn set_external_force(&mut self, i: usize, force: Vec3) -> Result<(), PhysicsError> {
        let slot = self
            .external_forces
            .get_mut(i)
            .ok_or(PhysicsError::IndexOutOfBounds)?;
        *slot = force;
        Ok(())
    }

    /// Zeroes all external vertex forces.
    pub fn clear_external_forces(&mut self) {
        self.external_forces.fill(Vec3::ZERO);
    }

    /// Translates the entire soft body (positions, rest positions and pins) by `offset`.
    pub fn translate(&mut self, offset: Vec3) {
        for p in &mut self.positions {
            *p += offset;
        }
        for p in &mut self.rest_positions {
            *p += offset;
        }
        for pin in &mut self.pins {
            pin.target += offset;
        }
    }

    /// Sets uniform initial velocity on all unpinned vertices.
    pub fn set_velocity(&mut self, v: Vec3) {
        for (vel, &w) in self.velocities.iter_mut().zip(&self.inv_mass) {
            if w > 0.0 {
                *vel = v;
            }
        }
    }

    /// Resets plastic deformation back to the original rest shape.
    pub fn reset_plasticity(&mut self) {
        for tet in &mut self.tet_cache {
            tet.q = self.initial_inv_rest[tet.orig_idx as usize];
        }
        #[cfg(not(target_arch = "wasm32"))]
        self.color_batches.sync_q(&self.tet_cache);
        self.plastic_strains.fill(0.0);
    }
}
