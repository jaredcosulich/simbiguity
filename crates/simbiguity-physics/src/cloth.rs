//! Cloth and rope: curtains, tablecloths, flags and bell-pulls.
//!
//! A [`Cloth`] is a set of particles held together by XPBD distance
//! constraints ([`crate::xpbd`]). A rope is a single line of particles with
//! a stretch constraint between neighbours; a cloth is a grid of them with
//! stretch, shear and bend constraints. Both are pushed by gravity and by
//! air, and kept out of simple solid shapes ([`Collider`]).
//!
//! # Air drag per triangle
//!
//! A sheet of paper falls slowly when flat and quickly edge-on. The drag on
//! a flat plate depends on the area it presents to the air, so drag is
//! computed per triangle of the cloth: with `n` the triangle's unit normal,
//! `A` its area and `v` the air's velocity relative to it, the normal
//! component `v_n = v·n` gives the force
//!
//! ```text
//! F = −½ · ρ · C_d · A · v_n · |v_n| · n
//! ```
//!
//! shared equally between the triangle's three corners. Wind is just air
//! that moves, so `v = v_cloth − v_wind`: a breeze pushes a curtain the same
//! way a curtain moving through still air is held back.
//!
//! # Mass follows area
//!
//! Each particle of a cloth weighs a third of the triangles around it, so
//! the mass per unit area is the same everywhere, including at the edges.
//! That keeps a flat sheet flat as it falls: drag and weight are both
//! proportional to area at every particle.

pub use crate::cloth_collider::Collider;
use crate::energy::Energy;
use crate::error::PhysicsError;
use crate::xpbd::{ConstraintKind, DistanceConstraint, Pin};
use alloc::vec::Vec;
use simbiguity_math::float::{abs, sqrt};
use simbiguity_math::vec::Vec3;

/// A finite number above zero (so not NaN, not infinite).
fn positive(x: f64) -> bool {
    x.is_finite() && x > 0.0
}

/// How hard a cloth resists stretching, shearing and folding, as XPBD
/// compliances in metres per newton (the inverse of a stiffness; `0` is
/// rigid). The default is woven cloth like linen: its threads do not
/// stretch and the weave does not shear, but it folds easily. A bend
/// compliance of 0.1 m/N is a 10 N/m spring across each pair of cells,
/// stiff next to the few millinewtons each particle weighs, so the cloth
/// holds smooth curves rather than crumpling, yet soft enough to drape.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ClothMaterial {
    /// Along the threads.
    pub stretch: f64,
    /// Across the diagonals.
    pub shear: f64,
    /// Against folding.
    pub bend: f64,
}

impl Default for ClothMaterial {
    fn default() -> Self {
        Self {
            stretch: 0.0,
            shear: 0.0,
            bend: 0.1,
        }
    }
}

/// A rope or a sheet of cloth, simulated with XPBD.
#[derive(Debug, Clone)]
pub struct Cloth {
    /// Particle positions, metres.
    pub positions: Vec<Vec3>,
    /// Particle velocities, metres per second.
    pub velocities: Vec<Vec3>,
    /// Particle masses, kilograms.
    pub masses: Vec<f64>,
    /// `1/m` for free particles and `0` for pinned ones.
    pub inv_mass: Vec<f64>,
    /// The constraints, solved in this order.
    pub constraints: Vec<DistanceConstraint>,
    /// Particles held in place.
    pub pins: Vec<Pin>,
    /// The triangles the surface is drawn and dragged with (empty for a
    /// rope).
    pub triangles: Vec<[u32; 3]>,
    /// Particles across (a rope: its particle count).
    pub columns: usize,
    /// Particles down (a rope: 1).
    pub rows: usize,
    /// Substeps per [`Cloth::step`]. More substeps make stiff constraints
    /// converge better; they do not change how stiff the material is.
    pub substeps: u32,
    /// Velocity damping per second, a stand-in for internal friction.
    pub damping: f64,
    /// Drag coefficient `C_d` of the surface (a flat plate is about 1.28).
    pub drag_coefficient: f64,
    /// Air density `ρ`, kg/m³ (1.2 at room temperature).
    pub air_density: f64,
    /// The wind's velocity, m/s.
    pub wind: Vec3,
    /// Solids the cloth cannot pass through.
    pub colliders: Vec<Collider>,
    /// How far from a collider's surface particles are kept, metres: the
    /// cloth's thickness.
    pub thickness: f64,
    /// Fraction of sliding removed on contact (`0` ice, `1` velcro).
    pub friction: f64,
    /// Constraint passes per substep. Extra passes make rigid links hold
    /// their length better on long ropes; with XPBD they do not make a
    /// compliant material stiffer.
    pub iterations: u32,
    prev: Vec<Vec3>,
    forces: Vec<Vec3>,
    lambdas: Vec<f64>,
    chain: crate::xpbd::ChainScratch,
}

impl Cloth {
    fn empty(columns: usize, rows: usize) -> Self {
        Self {
            positions: Vec::new(),
            velocities: Vec::new(),
            masses: Vec::new(),
            inv_mass: Vec::new(),
            constraints: Vec::new(),
            pins: Vec::new(),
            triangles: Vec::new(),
            columns,
            rows,
            substeps: 16,
            damping: 0.0,
            drag_coefficient: 0.0,
            air_density: 1.2,
            wind: Vec3::ZERO,
            colliders: Vec::new(),
            thickness: 0.01,
            friction: 0.5,
            iterations: 2,
            prev: Vec::new(),
            forces: Vec::new(),
            lambdas: Vec::new(),
            chain: crate::xpbd::ChainScratch::default(),
        }
    }

    /// A rope of `length` metres and `mass` kilograms hung between two
    /// hooks at `start` and `end`, made of `segments` rigid links. Both
    /// ends are pinned. A rope longer than the gap starts hanging in a "V"
    /// (two straight halves meeting below the middle), so every link is
    /// exactly its own length from the first step.
    pub fn rope(
        start: Vec3,
        end: Vec3,
        length: f64,
        segments: usize,
        mass: f64,
    ) -> Result<Self, PhysicsError> {
        let span = (end - start).length();
        if segments == 0 || !positive(length) || !positive(mass) {
            return Err(PhysicsError::InvalidParameter);
        }
        if length < span {
            return Err(PhysicsError::InvalidParameter);
        }
        let n = segments + 1;
        let mut c = Cloth::empty(n, 1);
        // The bottom of the "V": below the midpoint by the depth that makes
        // each half exactly length/2 long (Pythagoras).
        let half = length / 2.0;
        let depth = sqrt((half * half - span * span / 4.0).max(0.0));
        let apex = (start + end) * 0.5 - Vec3::Y * depth;
        let link = length / segments as f64;
        let m = mass / segments as f64;
        for i in 0..n {
            let s = i as f64 * link;
            let p = if s <= half {
                start + (apex - start) * (s / half)
            } else {
                apex + (end - apex) * ((s - half) / half)
            };
            // End particles carry half a link each.
            let pm = if i == 0 || i == segments { m / 2.0 } else { m };
            c.push_particle(p, pm);
        }
        for i in 0..segments {
            c.constraints.push(DistanceConstraint::new(
                i,
                i + 1,
                link,
                0.0,
                ConstraintKind::Stretch,
            )?);
        }
        c.pin(0)?;
        c.pin(segments)?;
        Ok(c)
    }

    /// A rectangular sheet of `mass` kilograms, its corner at `origin` and
    /// its edges along `across` and `down` (their lengths are the sheet's
    /// size), divided into `columns × rows` cells. Nothing is pinned.
    pub fn grid(
        origin: Vec3,
        across: Vec3,
        down: Vec3,
        columns: usize,
        rows: usize,
        mass: f64,
        material: ClothMaterial,
    ) -> Result<Self, PhysicsError> {
        if columns == 0 || rows == 0 || !positive(mass) {
            return Err(PhysicsError::InvalidParameter);
        }
        let area = across.cross(down).length();
        if !positive(area) {
            return Err(PhysicsError::InvalidParameter);
        }
        let (nx, ny) = (columns + 1, rows + 1);
        let mut c = Cloth::empty(nx, ny);
        let du = across * (1.0 / columns as f64);
        let dv = down * (1.0 / rows as f64);
        // Each cell is two triangles; each triangle gives a third of its
        // mass to each corner.
        let tri_mass = mass / (2 * columns * rows) as f64;
        let mut masses = alloc::vec![0.0; nx * ny];
        for j in 0..rows {
            for i in 0..columns {
                let a = j * nx + i;
                let (b, cc, d) = (a + 1, a + nx, a + nx + 1);
                for t in [[a, b, cc], [b, d, cc]] {
                    c.triangles.push([t[0] as u32, t[1] as u32, t[2] as u32]);
                    for k in t {
                        masses[k] += tri_mass / 3.0;
                    }
                }
            }
        }
        for j in 0..ny {
            for i in 0..nx {
                c.push_particle(origin + du * i as f64 + dv * j as f64, masses[j * nx + i]);
            }
        }
        let idx = |i: usize, j: usize| j * nx + i;
        let mut link = |a: usize, b: usize, compliance: f64, kind| -> Result<(), PhysicsError> {
            let rest = (c.positions[a] - c.positions[b]).length();
            c.constraints
                .push(DistanceConstraint::new(a, b, rest, compliance, kind)?);
            Ok(())
        };
        for j in 0..ny {
            for i in 0..nx {
                if i + 1 < nx {
                    link(
                        idx(i, j),
                        idx(i + 1, j),
                        material.stretch,
                        ConstraintKind::Stretch,
                    )?;
                }
                if j + 1 < ny {
                    link(
                        idx(i, j),
                        idx(i, j + 1),
                        material.stretch,
                        ConstraintKind::Stretch,
                    )?;
                }
                if i + 1 < nx && j + 1 < ny {
                    link(
                        idx(i, j),
                        idx(i + 1, j + 1),
                        material.shear,
                        ConstraintKind::Shear,
                    )?;
                    link(
                        idx(i + 1, j),
                        idx(i, j + 1),
                        material.shear,
                        ConstraintKind::Shear,
                    )?;
                }
                if i + 2 < nx {
                    link(
                        idx(i, j),
                        idx(i + 2, j),
                        material.bend,
                        ConstraintKind::Bend,
                    )?;
                }
                if j + 2 < ny {
                    link(
                        idx(i, j),
                        idx(i, j + 2),
                        material.bend,
                        ConstraintKind::Bend,
                    )?;
                }
            }
        }
        Ok(c)
    }

    fn push_particle(&mut self, p: Vec3, m: f64) {
        self.positions.push(p);
        self.velocities.push(Vec3::ZERO);
        self.masses.push(m);
        self.inv_mass.push(1.0 / m);
        self.prev.push(p);
        self.forces.push(Vec3::ZERO);
    }

    /// The particle in column `i`, row `j` of a grid.
    pub fn index(&self, i: usize, j: usize) -> usize {
        j * self.columns + i
    }

    /// Pins particle `i` where it is now.
    pub fn pin(&mut self, i: usize) -> Result<(), PhysicsError> {
        let target = *self
            .positions
            .get(i)
            .ok_or(PhysicsError::IndexOutOfBounds)?;
        self.pin_to(i, target)
    }

    /// Pins particle `i` to `target`, or moves its pin there if it has one.
    pub fn pin_to(&mut self, i: usize, target: Vec3) -> Result<(), PhysicsError> {
        if i >= self.positions.len() {
            return Err(PhysicsError::IndexOutOfBounds);
        }
        self.inv_mass[i] = 0.0;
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

    /// Lets particle `i` go.
    pub fn unpin(&mut self, i: usize) -> Result<(), PhysicsError> {
        if i >= self.positions.len() {
            return Err(PhysicsError::IndexOutOfBounds);
        }
        self.pins.retain(|p| p.particle != i);
        self.inv_mass[i] = 1.0 / self.masses[i];
        Ok(())
    }

    /// Total mass, kilograms.
    pub fn mass(&self) -> f64 {
        self.masses.iter().sum()
    }

    /// The length of the rope or thread through particles `0, 1, … n−1`:
    /// the sum of the distances between consecutive particles.
    pub fn polyline_length(&self) -> f64 {
        self.positions
            .windows(2)
            .map(|w| (w[1] - w[0]).length())
            .sum()
    }

    /// Adds up the air drag on every triangle into `self.forces`.
    fn accumulate_drag(&mut self) {
        self.forces.fill(Vec3::ZERO);
        if self.drag_coefficient <= 0.0 || self.air_density <= 0.0 {
            return;
        }
        let k = 0.5 * self.air_density * self.drag_coefficient;
        for t in &self.triangles {
            let [a, b, c] = [t[0] as usize, t[1] as usize, t[2] as usize];
            let cross = (self.positions[b] - self.positions[a])
                .cross(self.positions[c] - self.positions[a]);
            let len = cross.length();
            if len <= 0.0 {
                continue;
            }
            let n = cross * (1.0 / len);
            let area = 0.5 * len;
            let v = (self.velocities[a] + self.velocities[b] + self.velocities[c]) * (1.0 / 3.0)
                - self.wind;
            let vn = v.dot(n);
            let f = n * (-k * area * vn * abs(vn) / 3.0);
            self.forces[a] += f;
            self.forces[b] += f;
            self.forces[c] += f;
        }
    }

    /// Advances the cloth `dt` seconds under `gravity` (m/s²), in
    /// [`Cloth::substeps`] XPBD substeps: predict, project the
    /// constraints, push out of colliders, then read velocities off the
    /// motion.
    pub fn step(&mut self, dt: f64, gravity: Vec3) -> Result<(), PhysicsError> {
        if !dt.is_finite() || dt <= 0.0 {
            return Err(PhysicsError::InvalidTimeStep);
        }
        let n = self.substeps.max(1);
        let h = dt / f64::from(n);
        let keep = 1.0 / (1.0 + self.damping * h);
        for _ in 0..n {
            self.accumulate_drag();
            for i in 0..self.positions.len() {
                self.prev[i] = self.positions[i];
                let w = self.inv_mass[i];
                if w > 0.0 {
                    let v = (self.velocities[i] + (gravity + self.forces[i] * w) * h) * keep;
                    self.velocities[i] = v;
                    self.positions[i] += v * h;
                }
            }
            for p in &self.pins {
                self.positions[p.particle] = p.target;
            }
            self.lambdas.clear();
            self.lambdas.resize(self.constraints.len(), 0.0);
            // Gauss–Seidel passes, always in the same order. (Alternating
            // the direction looks attractive but leaves the leftover error
            // at opposite ends on alternate substeps; reading velocity off
            // the positions turns that back-and-forth into motion and the
            // cloth gains energy.)
            for _ in 0..self.iterations.max(1) {
                if self.rows == 1 {
                    // A rope: its links form a chain, solved exactly.
                    crate::xpbd::project_chain(
                        &self.constraints,
                        &mut self.positions,
                        &self.inv_mass,
                        h,
                        &mut self.lambdas,
                        &mut self.chain,
                    );
                    continue;
                }
                for (c, lambda) in self.constraints.iter().zip(self.lambdas.iter_mut()) {
                    c.project(&mut self.positions, &self.inv_mass, h, lambda);
                }
            }
            self.collide();
            for i in 0..self.positions.len() {
                self.velocities[i] = (self.positions[i] - self.prev[i]) * (1.0 / h);
            }
        }
        Ok(())
    }

    /// Pushes every free particle at least [`Cloth::thickness`] out of
    /// every collider, and takes away part of its sliding along the
    /// surface (friction).
    fn collide(&mut self) {
        for i in 0..self.positions.len() {
            if self.inv_mass[i] <= 0.0 {
                continue;
            }
            for col in &self.colliders {
                let (d, n) = col.distance(self.positions[i]);
                if d < self.thickness {
                    self.positions[i] += n * (self.thickness - d);
                    let moved = self.positions[i] - self.prev[i];
                    let slide = moved - n * moved.dot(n);
                    self.positions[i] -= slide * self.friction.clamp(0.0, 1.0);
                }
            }
        }
    }

    /// Kinetic energy, gravitational potential energy (`−m·g·x`, zero at
    /// the origin) and the elastic energy stored in compliant constraints.
    pub fn energy(&self, gravity: Vec3) -> Energy {
        let mut e = Energy::default();
        for i in 0..self.positions.len() {
            if self.inv_mass[i] > 0.0 {
                let m = self.masses[i];
                e.kinetic += 0.5 * m * self.velocities[i].length_squared();
                e.potential_gravity -= m * gravity.dot(self.positions[i]);
            }
        }
        e.potential_spring = self
            .constraints
            .iter()
            .map(|c| c.potential(&self.positions))
            .sum();
        e
    }

    /// Interleaved position and normal floats (6 per particle), the layout
    /// a render mesh uses. Each normal is the area-weighted average of the
    /// triangles around the particle; a rope has none and gets `+y`.
    pub fn write_vertices(&self, out: &mut Vec<f32>) {
        out.clear();
        let mut normals = alloc::vec![Vec3::ZERO; self.positions.len()];
        for t in &self.triangles {
            let [a, b, c] = [t[0] as usize, t[1] as usize, t[2] as usize];
            let n = (self.positions[b] - self.positions[a])
                .cross(self.positions[c] - self.positions[a]);
            normals[a] += n;
            normals[b] += n;
            normals[c] += n;
        }
        for (p, n) in self.positions.iter().zip(&normals) {
            let n = n.normalize().unwrap_or(Vec3::Y);
            out.extend_from_slice(&[
                p.x as f32, p.y as f32, p.z as f32, n.x as f32, n.y as f32, n.z as f32,
            ]);
        }
    }
}
