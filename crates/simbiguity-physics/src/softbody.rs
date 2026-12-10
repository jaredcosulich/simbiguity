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

use simbiguity_geometry::tetmesh::write_smooth_vertices;
use simbiguity_geometry::{SurfaceEmbedding, TetMesh};
use simbiguity_materials::Material as CatalogMaterial;
use simbiguity_math::float::{exp, ln, sqrt};
use simbiguity_math::vec::Vec3;

use crate::cloth_collider::Collider;
use crate::constraints::Ground;
use crate::energy::Energy;
use crate::error::PhysicsError;
use crate::rigid::RigidBody;
use crate::solver::StaticBody;
use crate::xpbd::Pin;

mod contacts;
mod kernel;

use contacts::resolve_softbody_contacts;
pub(crate) use kernel::{graph_color_tets, project_neo_hookean_tet, symmetric_eigen_3x3, Mat3};

/// √6, used in the von Mises equivalent stress `σ_vm = √6 · μ · ‖e_dev‖`.
const SQRT_6: f64 = 2.449_489_742_783_178;
/// √(2/3), converting deviatoric strain norm to uniaxial equivalent plastic strain.
const SQRT_2_3: f64 = 0.816_496_580_927_726;

/// Material parameters driving a [`SoftBody`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SoftBodyMaterial {
    /// Density ρ, kg/m³.
    pub density: f64,
    /// Young's modulus `E`, Pa.
    pub youngs_modulus: f64,
    /// Poisson's ratio `ν`, in `[0, 0.4995]`.
    pub poisson_ratio: f64,
    /// Loss factor `η` (dimensionless damping hint).
    pub loss_factor: f64,
    /// Optional von Mises yield strength `σ_y`, Pa (`None` for purely elastic
    /// materials such as rubber).
    pub yield_strength: Option<f64>,
    /// Maximum accumulated equivalent plastic strain per tetrahedron (default `0.5`).
    pub max_plastic_strain: f64,
    /// Surface friction coefficient for contacts (`0..=1`).
    pub friction: f64,
}

impl SoftBodyMaterial {
    /// Constructs a custom soft-body material, checking all physical ranges.
    pub fn new(
        density: f64,
        youngs_modulus: f64,
        poisson_ratio: f64,
        loss_factor: f64,
        yield_strength: Option<f64>,
    ) -> Result<Self, PhysicsError> {
        if !positive(density) || !positive(youngs_modulus) {
            return Err(PhysicsError::InvalidParameter);
        }
        if !poisson_ratio.is_finite() || !(0.0..0.4999).contains(&poisson_ratio) {
            return Err(PhysicsError::InvalidParameter);
        }
        if !loss_factor.is_finite() || loss_factor < 0.0 {
            return Err(PhysicsError::InvalidParameter);
        }
        if let Some(sy) = yield_strength {
            if !positive(sy) {
                return Err(PhysicsError::InvalidParameter);
            }
        }
        Ok(Self {
            density,
            youngs_modulus,
            poisson_ratio,
            loss_factor,
            yield_strength,
            max_plastic_strain: 0.5,
            friction: 0.5,
        })
    }

    /// Reads density, Young's modulus, Poisson's ratio, loss factor, friction
    /// and optional yield strength from a catalog [`CatalogMaterial`].
    pub fn from_material(mat: &CatalogMaterial) -> Result<Self, PhysicsError> {
        let el = mat.mechanics.elastic.ok_or(PhysicsError::UnknownMaterial)?;
        let mut out = Self::new(
            mat.mechanics.density.value,
            el.youngs_modulus.value,
            el.poisson_ratio.value,
            el.loss_factor.value,
            el.yield_strength.map(|c| c.value),
        )?;
        if let Some(mu) = mat.mechanics.friction {
            out.friction = mu.value.clamp(0.0, 1.0);
        }
        Ok(out)
    }

    /// Looks up a catalog material by id (e.g. `"rubber"`, `"copper"`, `"steel"`).
    pub fn from_catalog(id: &str) -> Result<Self, PhysicsError> {
        let mat = simbiguity_materials::find(id).map_err(|_| PhysicsError::UnknownMaterial)?;
        Self::from_material(mat)
    }

    /// Shifted stable neo-Hookean shear modulus `μ_s = μ = E / (2(1 + ν))`.
    #[inline]
    pub fn mu(&self) -> f64 {
        self.youngs_modulus / (2.0 * (1.0 + self.poisson_ratio))
    }

    /// First Lamé parameter `λ = Eν / ((1 + ν)(1 − 2ν))`.
    #[inline]
    pub fn lambda(&self) -> f64 {
        self.youngs_modulus * self.poisson_ratio
            / ((1.0 + self.poisson_ratio) * (1.0 - 2.0 * self.poisson_ratio))
    }

    /// Shifted stable neo-Hookean first Lamé parameter `λ_s = λ + μ`.
    #[inline]
    pub fn lambda_stable(&self) -> f64 {
        self.lambda() + self.mu()
    }

    /// Hydrostatic rest offset `γ = 1 + μ / λ_s` so rest stress is zero.
    #[inline]
    pub fn gamma(&self) -> f64 {
        1.0 + self.mu() / self.lambda_stable()
    }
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
    /// Current inverse rest-shape matrix `Q = Q₀ · F_p⁻¹` per tetrahedron.
    inv_rest: Vec<Mat3>,
    /// Initial inverse rest-shape matrix `Q₀` per tetrahedron.
    initial_inv_rest: Vec<Mat3>,
    /// Deterministic graph-coloured tet order.
    color_order: Vec<usize>,
    /// Batch boundaries into `color_order` (`color_offsets.len() == num_colors + 1`).
    color_offsets: Vec<usize>,
    /// Reusable substep buffers.
    prev: Vec<Vec3>,
    lambda_dev: Vec<f64>,
    lambda_hyd: Vec<f64>,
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

        let (color_order, color_offsets) = graph_color_tets(n_verts, &tet_mesh.tets);
        let surface_vertices = tet_mesh.surface_vertices();
        let initial_inv_rest = inv_rest.clone();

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
            inv_rest,
            initial_inv_rest,
            color_order,
            color_offsets,
            prev: vec![Vec3::ZERO; n_verts],
            lambda_dev: vec![0.0; n_tets],
            lambda_hyd: vec![0.0; n_tets],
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
        self.inv_rest.copy_from_slice(&self.initial_inv_rest);
        self.plastic_strains.fill(0.0);
    }

    /// Total mass of the soft body, kg.
    pub fn mass(&self) -> f64 {
        self.masses.iter().sum()
    }

    /// Total rest volume of the soft body, m³.
    pub fn rest_volume(&self) -> f64 {
        self.rest_volumes.iter().sum()
    }

    /// Current total signed volume of all tetrahedra, m³.
    pub fn current_volume(&self) -> f64 {
        let mut total = 0.0;
        for t in &self.tets {
            total += TetMesh::tet_volume(
                self.positions[t[0] as usize],
                self.positions[t[1] as usize],
                self.positions[t[2] as usize],
                self.positions[t[3] as usize],
            );
        }
        total
    }

    /// Mass-weighted centre of mass, metres.
    pub fn centroid(&self) -> Vec3 {
        let mut sum = Vec3::ZERO;
        let mut m_tot = 0.0;
        for (&p, &m) in self.positions.iter().zip(&self.masses) {
            sum += p * m;
            m_tot += m;
        }
        if m_tot > 0.0 {
            sum * (1.0 / m_tot)
        } else {
            Vec3::ZERO
        }
    }

    /// Maximum accumulated equivalent plastic strain across all tetrahedra.
    pub fn max_plastic_strain(&self) -> f64 {
        self.plastic_strains.iter().copied().fold(0.0_f64, f64::max)
    }

    /// Advances the soft body by `dt` seconds under uniform `gravity`, colliding
    /// only against `self.colliders`.
    pub fn step(&mut self, dt: f64, gravity: Vec3) -> Result<(), PhysicsError> {
        self.step_in_world(dt, gravity, None, &[], &mut [])
    }

    /// Advances the soft body by `dt` seconds inside a [`crate::World`], solving
    /// neo-Hookean constraints, plastic yield, and contacts against `ground`,
    /// static [`StaticBody`] meshes, [`RigidBody`] solids and `self.colliders`.
    pub fn step_in_world(
        &mut self,
        dt: f64,
        gravity: Vec3,
        ground: Option<&Ground>,
        statics: &[StaticBody],
        bodies: &mut [RigidBody],
    ) -> Result<(), PhysicsError> {
        if !dt.is_finite() || dt <= 0.0 {
            return Err(PhysicsError::InvalidTimeStep);
        }
        let n = self.substeps.max(1);
        let h = dt / f64::from(n);
        let inv_h = 1.0 / h;
        let inv_h2 = inv_h * inv_h;
        let keep = 1.0 / (1.0 + self.damping.max(0.0) * h);
        let mu = self.material.mu();
        let lam = self.material.lambda();
        let iters = self.iterations.max(1);

        for _ in 0..n {
            // 1. Predict vertex positions under gravity + external forces.
            for i in 0..self.positions.len() {
                self.prev[i] = self.positions[i];
                let w = self.inv_mass[i];
                if w > 0.0 {
                    let accel = gravity + self.external_forces[i] * w;
                    let v = self.velocities[i] * keep + accel * h;
                    self.velocities[i] = v;
                    self.positions[i] += v * h;
                }
            }
            for pin in &self.pins {
                self.positions[pin.particle] = pin.target;
            }

            // 2. Pre-projection contact pass so kinematic pushers distribute
            //    their motion smoothly through the elastic cross-section.
            self.resolve_contacts(ground, statics, bodies, h);
            for pin in &self.pins {
                self.positions[pin.particle] = pin.target;
            }

            // 3. Coupled zero-at-rest stable neo-Hookean XPBD projection in
            //    deterministic graph-coloured batches.
            self.lambda_dev.fill(0.0);
            self.lambda_hyd.fill(0.0);
            for _ in 0..iters {
                for batch in 0..self.color_batch_count() {
                    let start = self.color_offsets[batch];
                    let end = self.color_offsets[batch + 1];
                    for k in start..end {
                        let ti = self.color_order[k];
                        project_neo_hookean_tet(
                            self.tets[ti],
                            self.inv_rest[ti],
                            self.rest_volumes[ti],
                            mu,
                            lam,
                            inv_h2,
                            &mut self.positions,
                            &self.inv_mass,
                            &mut self.lambda_dev[ti],
                            &mut self.lambda_hyd[ti],
                        );
                    }
                }
                for pin in &self.pins {
                    self.positions[pin.particle] = pin.target;
                }
            }

            // 4. Post-projection contact & pin enforcement.
            self.resolve_contacts(ground, statics, bodies, h);
            for pin in &self.pins {
                self.positions[pin.particle] = pin.target;
            }

            // 5. Von Mises plastic yield & volume-preserving rest-shape update.
            if let Some(sigma_y) = self.material.yield_strength {
                self.apply_plasticity(mu, sigma_y);
            }

            // 6. Recover velocities from actual position deltas.
            for i in 0..self.positions.len() {
                if self.inv_mass[i] > 0.0 {
                    self.velocities[i] = (self.positions[i] - self.prev[i]) * inv_h;
                } else {
                    self.velocities[i] = Vec3::ZERO;
                }
            }
        }
        Ok(())
    }

    /// Evaluates von Mises stress per tetrahedron and flows excess deviatoric
    /// strain permanently into `inv_rest` (`Q ← Q · ΔF_p⁻¹`).
    fn apply_plasticity(&mut self, mu: f64, sigma_y: f64) {
        let max_p = self.material.max_plastic_strain;
        let yield_dev_strain = sigma_y / (SQRT_6 * mu);
        // Conservative rotation-invariant pre-check on ||dev(C_e)||² before running 3×3 Jacobi.
        // For C_e = F_eᵀ F_e, ||dev(C_e)|| ≈ 2 ||e_dev|| near identity; a 0.25 factor keeps
        // a wide safety margin even under large compressive strains.
        let fast_thresh_sq = (0.25 * yield_dev_strain) * (0.25 * yield_dev_strain);
        for ti in 0..self.tets.len() {
            let remaining = (max_p - self.plastic_strains[ti]).max(0.0);
            if remaining <= 0.0 {
                continue;
            }
            let t = self.tets[ti];
            let p0 = self.positions[t[0] as usize];
            let ds = Mat3::from_cols(
                self.positions[t[1] as usize] - p0,
                self.positions[t[2] as usize] - p0,
                self.positions[t[3] as usize] - p0,
            );
            let q = self.inv_rest[ti];
            let f_e = ds.mul(q);
            let c_e = f_e.transpose_self_mul();
            let mean_c = (c_e[0] + c_e[1] + c_e[2]) / 3.0;
            let dc0 = c_e[0] - mean_c;
            let dc1 = c_e[1] - mean_c;
            let dc2 = c_e[2] - mean_c;
            let dev_c_sq = dc0 * dc0
                + dc1 * dc1
                + dc2 * dc2
                + 2.0 * (c_e[3] * c_e[3] + c_e[4] * c_e[4] + c_e[5] * c_e[5]);
            if dev_c_sq < fast_thresh_sq && mean_c > 0.5 {
                continue;
            }
            let (eigs, v) = symmetric_eigen_3x3(c_e);
            let e = [
                0.5 * ln(eigs[0].max(1e-12)),
                0.5 * ln(eigs[1].max(1e-12)),
                0.5 * ln(eigs[2].max(1e-12)),
            ];
            let e_mean = (e[0] + e[1] + e[2]) / 3.0;
            let ed = [e[0] - e_mean, e[1] - e_mean, e[2] - e_mean];
            let ed_norm = sqrt(ed[0] * ed[0] + ed[1] * ed[1] + ed[2] * ed[2]);
            let sigma_vm = SQRT_6 * mu * ed_norm;
            if sigma_vm <= sigma_y || ed_norm <= 1e-15 {
                continue;
            }
            let flow_frac = 1.0 - sigma_y / sigma_vm;
            let d_eq = SQRT_2_3 * flow_frac * ed_norm;
            let ratio = if d_eq > remaining {
                remaining / d_eq
            } else {
                1.0
            };
            let actual = flow_frac * ratio;
            self.plastic_strains[ti] += d_eq * ratio;

            let inv_d = [
                exp(-actual * ed[0]),
                exp(-actual * ed[1]),
                exp(-actual * ed[2]),
            ];
            // ΔF_p⁻¹ = V · diag(inv_d) · Vᵀ
            let v_scaled = Mat3::from_cols(v.c0 * inv_d[0], v.c1 * inv_d[1], v.c2 * inv_d[2]);
            let df_p_inv = Mat3::from_cols(
                v_scaled.c0 * v.c0.x + v_scaled.c1 * v.c1.x + v_scaled.c2 * v.c2.x,
                v_scaled.c0 * v.c0.y + v_scaled.c1 * v.c1.y + v_scaled.c2 * v.c2.y,
                v_scaled.c0 * v.c0.z + v_scaled.c1 * v.c1.z + v_scaled.c2 * v.c2.z,
            );
            self.inv_rest[ti] = q.mul(df_p_inv);
        }
    }

    /// Resolves contacts of surface vertices against analytical colliders,
    /// ground plane, static triangle meshes, and rigid bodies.
    fn resolve_contacts(
        &mut self,
        ground: Option<&Ground>,
        statics: &[StaticBody],
        bodies: &mut [RigidBody],
        h: f64,
    ) {
        resolve_softbody_contacts(
            &mut self.positions,
            &self.prev,
            &self.inv_mass,
            &self.surface_vertices,
            &self.colliders,
            self.material.friction,
            self.thickness,
            ground,
            statics,
            bodies,
            h,
        );
    }

    /// Kinetic, gravitational potential and neo-Hookean elastic energy, joules.
    pub fn energy(&self, gravity: Vec3) -> Energy {
        let mut e = Energy::default();
        for i in 0..self.positions.len() {
            if self.inv_mass[i] > 0.0 {
                let m = self.masses[i];
                e.kinetic += 0.5 * m * self.velocities[i].length_squared();
                e.potential_gravity -= m * gravity.dot(self.positions[i]);
            }
        }
        let mu = self.material.mu();
        let lam = self.material.lambda();
        for ti in 0..self.tets.len() {
            let t = self.tets[ti];
            let p0 = self.positions[t[0] as usize];
            let ds = Mat3::from_cols(
                self.positions[t[1] as usize] - p0,
                self.positions[t[2] as usize] - p0,
                self.positions[t[3] as usize] - p0,
            );
            let f = ds.mul(self.inv_rest[ti]);
            let i_c = f.frobenius_sq();
            let j = f.det();
            let phi_d = (i_c + j * j - 4.0 * j).max(0.0);
            let psi = 0.5 * mu * phi_d + 0.5 * lam * (j - 1.0) * (j - 1.0);
            e.potential_spring += self.rest_volumes[ti] * psi;
        }
        e
    }

    /// Writes interleaved `[px, py, pz, nx, ny, nz]` `f32` vertices for rendering.
    ///
    /// Uses [`Self::surface_embedding`] if attached, otherwise the tet mesh's
    /// own boundary triangles.
    pub fn write_vertices(&self, out: &mut Vec<f32>) {
        if let Some(emb) = &self.surface_embedding {
            emb.write_vertices(&self.positions, &self.tets, out);
        } else {
            write_smooth_vertices(&self.positions, &self.surface_triangles, out);
        }
    }

    /// Surface triangle indices matching [`Self::write_vertices`].
    pub fn render_triangles(&self) -> &[[u32; 3]] {
        if let Some(emb) = &self.surface_embedding {
            &emb.triangles
        } else {
            &self.surface_triangles
        }
    }

    /// Deterministic 64-bit FNV-1a hash of all vertex positions, velocities and
    /// plastic strains, used to verify native vs WASM bit-identity.
    pub fn state_hash(&self) -> u64 {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        let mut feed = |v: f64| {
            // Canonicalize -0.0 to +0.0 before hashing raw IEEE-754 bits.
            let bits = if v == 0.0 { 0u64 } else { v.to_bits() };
            for b in bits.to_le_bytes() {
                h ^= u64::from(b);
                h = h.wrapping_mul(0x0100_0000_01b3);
            }
        };
        for p in &self.positions {
            feed(p.x);
            feed(p.y);
            feed(p.z);
        }
        for v in &self.velocities {
            feed(v.x);
            feed(v.y);
            feed(v.z);
        }
        for &ps in &self.plastic_strains {
            feed(ps);
        }
        h
    }
}

#[inline]
fn positive(x: f64) -> bool {
    x.is_finite() && x > 0.0
}
