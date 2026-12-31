//! Read-only geometric, energetic, rendering, and deterministic hashing
//! queries on [`super::SoftBody`].

use alloc::vec::Vec;

use simbiguity_geometry::tetmesh::write_smooth_vertices;
use simbiguity_geometry::TetMesh;
use simbiguity_math::vec::Vec3;

use super::mat3::Mat3;
use super::SoftBody;
use crate::energy::Energy;

impl SoftBody {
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
        for tet in &self.tet_cache {
            let t = tet.t;
            let p0 = self.positions[t[0] as usize];
            let ds = Mat3::from_cols(
                self.positions[t[1] as usize] - p0,
                self.positions[t[2] as usize] - p0,
                self.positions[t[3] as usize] - p0,
            );
            let f = ds.mul(tet.q);
            let i_c = f.frobenius_sq();
            let j = f.det();
            let phi_d = (i_c + j * j - 4.0 * j).max(0.0);
            let psi = 0.5 * mu * phi_d + 0.5 * lam * (j - 1.0) * (j - 1.0);
            e.potential_spring += tet.vol * psi;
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
