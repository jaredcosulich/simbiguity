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
use crate::xpbd::{
    cloth_normalize, cloth_sqrt, color_constraints, ConstraintKind, DistanceConstraint, Pin,
};
use crate::xpbd_grid::build_grid_batches;
#[cfg(not(all(target_arch = "wasm32", not(target_feature = "simd128"))))]
use crate::xpbd_packed::PackedStepScratch;
use alloc::vec::Vec;
use simbiguity_math::float::{abs, sqrt};
use simbiguity_math::vec::Vec3;
#[cfg(not(all(target_arch = "wasm32", not(target_feature = "simd128"))))]
use simbiguity_math::F64x2;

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
    /// `(start, end)` ranges of independent graph-coloured batches inside
    /// `constraints` (populated when `rows > 1`).
    batch_ranges: Vec<(usize, usize)>,
    /// Length of `constraints` when `batch_ranges` was built, so external
    /// mutations trigger a fresh colouring.
    colored_len: usize,
    /// Reusable contiguous SoA buffer (`9 * p_count`: `[px, py, pz, prev_x, prev_y, prev_z, vx, vy, vz]`)
    /// for SIMD XPBD substeps.
    #[cfg(not(all(target_arch = "wasm32", not(target_feature = "simd128"))))]
    soa: Vec<f64>,
    /// Precomputed per-step packed SIMD batch scratch.
    #[cfg(not(all(target_arch = "wasm32", not(target_feature = "simd128"))))]
    packed: alloc::boxed::Box<PackedStepScratch>,
    /// Bumped whenever `inv_mass` or `batch_ranges` changes so `packed` knows
    /// when to refresh.
    inv_mass_version: u64,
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
            batch_ranges: Vec::new(),
            colored_len: 0,
            #[cfg(not(all(target_arch = "wasm32", not(target_feature = "simd128"))))]
            soa: Vec::new(),
            #[cfg(not(all(target_arch = "wasm32", not(target_feature = "simd128"))))]
            packed: alloc::boxed::Box::new(PackedStepScratch::default()),
            inv_mass_version: 0,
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
    #[cold]
    #[inline(never)]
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
        let batches = build_grid_batches(&c.positions, columns, rows, material)?;
        c.constraints = batches.constraints;
        c.batch_ranges = batches.ranges;
        c.colored_len = c.constraints.len();
        Ok(c)
    }

    /// Reorders `constraints` into independent graph-coloured batches so each
    /// batch can be projected two constraints at a time with [`F64x2`].
    fn rebuild_batches(&mut self) {
        if self.rows <= 1 || self.constraints.is_empty() {
            self.batch_ranges.clear();
            self.colored_len = self.constraints.len();
            return;
        }
        let batches = color_constraints(&self.constraints, self.positions.len());
        self.constraints = batches.constraints;
        self.batch_ranges = batches.ranges;
        self.colored_len = self.constraints.len();
        self.inv_mass_version = self.inv_mass_version.wrapping_add(1);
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
        self.inv_mass_version = self.inv_mass_version.wrapping_add(1);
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
        self.inv_mass_version = self.inv_mass_version.wrapping_add(1);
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
            let len = cloth_sqrt(cross.length_squared());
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
    /// constraints (using [`F64x2`] SIMD over independent graph-coloured
    /// batches), push out of colliders, then read velocities off the motion.
    /// Bit-identical to [`Self::step_scalar`].
    pub fn step(&mut self, dt: f64, gravity: Vec3) -> Result<(), PhysicsError> {
        if !dt.is_finite() || dt <= 0.0 {
            return Err(PhysicsError::InvalidTimeStep);
        }
        if self.rows > 1 && self.colored_len != self.constraints.len() {
            self.rebuild_batches();
        }
        let n = self.substeps.max(1);
        let h = dt / f64::from(n);
        let inv_h = 1.0 / h;
        let keep = 1.0 / (1.0 + self.damping * h);
        #[cfg(not(all(target_arch = "wasm32", not(target_feature = "simd128"))))]
        if self.rows > 1 && !self.batch_ranges.is_empty() {
            self.step_simd_soa(n, h, inv_h, keep, gravity);
            return Ok(());
        }
        let _ = inv_h;
        self.step_substeps_scalar(n, h, keep, gravity);
        Ok(())
    }

    /// Copies AoS `positions` and `velocities` into reusable SoA buffers.
    #[cfg(not(all(target_arch = "wasm32", not(target_feature = "simd128"))))]
    #[inline]
    fn sync_aos_to_soa(&mut self) {
        let n = self.positions.len();
        #[cfg(not(target_arch = "wasm32"))]
        self.soa.resize(n * 12, 0.0);
        #[cfg(target_arch = "wasm32")]
        self.soa.resize(n * 9, 0.0);
        for i in 0..n {
            let p = self.positions[i];
            let v = self.velocities[i];
            self.soa[i] = p.x;
            self.soa[n + i] = p.y;
            self.soa[2 * n + i] = p.z;
            self.soa[6 * n + i] = v.x;
            self.soa[7 * n + i] = v.y;
            self.soa[8 * n + i] = v.z;
        }
    }

    /// Writes SoA `positions`, `prev` and `velocities` back to the AoS fields.
    #[cfg(not(all(target_arch = "wasm32", not(target_feature = "simd128"))))]
    #[inline]
    fn sync_soa_to_aos(&mut self) {
        let n = self.positions.len();
        for i in 0..n {
            self.positions[i] = Vec3::new(self.soa[i], self.soa[n + i], self.soa[2 * n + i]);
            self.prev[i] = Vec3::new(
                self.soa[3 * n + i],
                self.soa[4 * n + i],
                self.soa[5 * n + i],
            );
            self.velocities[i] = Vec3::new(
                self.soa[6 * n + i],
                self.soa[7 * n + i],
                self.soa[8 * n + i],
            );
        }
    }

    /// Returns `true` when `self.triangles` matches the canonical `Cloth::grid`
    /// triangulation (`[a, a+1, a+nx]`, `[a+1, a+nx+1, a+nx]` per cell) so
    /// [`Self::accumulate_drag_grid_soa`] can load adjacent triangles with
    /// contiguous [`F64x2::load`]s and zero gathers.
    #[cfg(not(target_arch = "wasm32"))]
    fn has_canonical_grid_triangles(&self) -> bool {
        let nx = self.columns;
        let ny = self.rows;
        if nx < 2 || ny < 2 || self.positions.len() != nx * ny {
            return false;
        }
        let cols = nx - 1;
        let rows = ny - 1;
        if self.triangles.len() != 2 * cols * rows {
            return false;
        }
        let mut ti = 0usize;
        for j in 0..rows {
            for i in 0..cols {
                let a = (j * nx + i) as u32;
                let nx_u = nx as u32;
                if self.triangles[ti] != [a, a + 1, a + nx_u]
                    || self.triangles[ti + 1] != [a + 1, a + nx_u + 1, a + nx_u]
                {
                    return false;
                }
                ti += 2;
            }
        }
        true
    }

    /// Evaluates aerodynamic drag over a canonical `Cloth::grid` mesh directly
    /// into SoA `(fx, fy, fz)` (`self.soa[9*n..12*n]`) using contiguous
    /// [`F64x2::load`]s across pairs of adjacent cells (4 triangles per iteration)
    /// while preserving exact left-to-right floating-point accumulation order.
    #[cfg(not(target_arch = "wasm32"))]
    #[inline]
    fn accumulate_drag_grid_soa(&mut self) {
        let n = self.positions.len();
        let nx = self.columns;
        let cols = nx - 1;
        let rows = self.rows - 1;
        let (pos_buf, rest) = self.soa.split_at_mut(3 * n);
        let (_, rest) = rest.split_at_mut(3 * n);
        let (vel_buf, force_buf) = rest.split_at_mut(3 * n);
        force_buf.fill(0.0);

        let (px, pos_yz) = pos_buf.split_at(n);
        let (py, pz) = pos_yz.split_at(n);
        let (vx, vel_yz) = vel_buf.split_at(n);
        let (vy, vz) = vel_yz.split_at(n);
        let (fx, force_yz) = force_buf.split_at_mut(n);
        let (fy, fz) = force_yz.split_at_mut(n);

        let k = 0.5 * self.air_density * self.drag_coefficient;
        let zero = F64x2::splat(0.0);
        let one = F64x2::splat(1.0);
        let half = F64x2::splat(0.5);
        let third = F64x2::splat(1.0 / 3.0);
        let three = F64x2::splat(3.0);
        let neg_k = F64x2::splat(-k);
        let wx = F64x2::splat(self.wind.x);
        let wy = F64x2::splat(self.wind.y);
        let wz = F64x2::splat(self.wind.z);

        let row_len = cols + 1;
        for j in 0..rows {
            let r0 = j * nx;
            let r1 = r0 + nx;
            let (px0, px1) = (&px[r0..r0 + row_len], &px[r1..r1 + row_len]);
            let (py0, py1) = (&py[r0..r0 + row_len], &py[r1..r1 + row_len]);
            let (pz0, pz1) = (&pz[r0..r0 + row_len], &pz[r1..r1 + row_len]);
            let (vx0, vx1) = (&vx[r0..r0 + row_len], &vx[r1..r1 + row_len]);
            let (vy0, vy1) = (&vy[r0..r0 + row_len], &vy[r1..r1 + row_len]);
            let (vz0, vz1) = (&vz[r0..r0 + row_len], &vz[r1..r1 + row_len]);
            let (fx0, fx1) = fx[r0..r1 + row_len].split_at_mut(nx);
            let (fy0, fy1) = fy[r0..r1 + row_len].split_at_mut(nx);
            let (fz0, fz1) = fz[r0..r1 + row_len].split_at_mut(nx);
            let (fx0, fx1) = (&mut fx0[..row_len], &mut fx1[..row_len]);
            let (fy0, fy1) = (&mut fy0[..row_len], &mut fy1[..row_len]);
            let (fz0, fz1) = (&mut fz0[..row_len], &mut fz1[..row_len]);

            let mut i = 0;
            while i + 2 < row_len {
                let s0 = &px0[i..i + 3];
                let s1 = &px1[i..i + 3];
                let pax = F64x2::load(&s0[0..2]);
                let pbx = F64x2::load(&s0[1..3]);
                let pcx = F64x2::load(&s1[0..2]);
                let pdx = F64x2::load(&s1[1..3]);

                let s0 = &py0[i..i + 3];
                let s1 = &py1[i..i + 3];
                let pay = F64x2::load(&s0[0..2]);
                let pby = F64x2::load(&s0[1..3]);
                let pcy = F64x2::load(&s1[0..2]);
                let pdy = F64x2::load(&s1[1..3]);

                let s0 = &pz0[i..i + 3];
                let s1 = &pz1[i..i + 3];
                let paz = F64x2::load(&s0[0..2]);
                let pbz = F64x2::load(&s0[1..3]);
                let pcz = F64x2::load(&s1[0..2]);
                let pdz = F64x2::load(&s1[1..3]);

                // Both tri0s and both tri1s computed in parallel (2 independent F64x2 chains).
                let abx0 = pbx - pax;
                let aby0 = pby - pay;
                let abz0 = pbz - paz;
                let acx0 = pcx - pax;
                let acy0 = pcy - pay;
                let acz0 = pcz - paz;
                let crx0 = aby0 * acz0 - abz0 * acy0;
                let cry0 = abz0 * acx0 - abx0 * acz0;
                let crz0 = abx0 * acy0 - aby0 * acx0;
                let len0 = ((crx0 * crx0) + (cry0 * cry0) + (crz0 * crz0)).sqrt();

                let bdx1 = pdx - pbx;
                let bdy1 = pdy - pby;
                let bdz1 = pdz - pbz;
                let bcx1 = pcx - pbx;
                let bcy1 = pcy - pby;
                let bcz1 = pcz - pbz;
                let crx1 = bdy1 * bcz1 - bdz1 * bcy1;
                let cry1 = bdz1 * bcx1 - bdx1 * bcz1;
                let crz1 = bdx1 * bcy1 - bdy1 * bcx1;
                let len1 = ((crx1 * crx1) + (cry1 * cry1) + (crz1 * crz1)).sqrt();

                let act0 = len0.gt(zero);
                let act1 = len1.gt(zero);

                let (t0x, t0y, t0z, t1x, t1y, t1z) = if (act0 & act1).all() {
                    let inv0 = one / len0;
                    let inv1 = one / len1;
                    let s0 = &vx0[i..i + 3];
                    let s1 = &vx1[i..i + 3];
                    let vax = F64x2::load(&s0[0..2]);
                    let vbx = F64x2::load(&s0[1..3]);
                    let vcx = F64x2::load(&s1[0..2]);
                    let vdx = F64x2::load(&s1[1..3]);

                    let s0 = &vy0[i..i + 3];
                    let s1 = &vy1[i..i + 3];
                    let vay = F64x2::load(&s0[0..2]);
                    let vby = F64x2::load(&s0[1..3]);
                    let vcy = F64x2::load(&s1[0..2]);
                    let vdy = F64x2::load(&s1[1..3]);

                    let s0 = &vz0[i..i + 3];
                    let s1 = &vz1[i..i + 3];
                    let vaz = F64x2::load(&s0[0..2]);
                    let vbz = F64x2::load(&s0[1..3]);
                    let vcz = F64x2::load(&s1[0..2]);
                    let vdz = F64x2::load(&s1[1..3]);

                    let nx0 = crx0 * inv0;
                    let ny0 = cry0 * inv0;
                    let nz0 = crz0 * inv0;
                    let nx1 = crx1 * inv1;
                    let ny1 = cry1 * inv1;
                    let nz1 = crz1 * inv1;

                    let vmx0 = ((vax + vbx) + vcx) * third - wx;
                    let vmy0 = ((vay + vby) + vcy) * third - wy;
                    let vmz0 = ((vaz + vbz) + vcz) * third - wz;
                    let vmx1 = ((vbx + vdx) + vcx) * third - wx;
                    let vmy1 = ((vby + vdy) + vcy) * third - wy;
                    let vmz1 = ((vbz + vdz) + vcz) * third - wz;

                    let vn0 = (vmx0 * nx0) + (vmy0 * ny0) + (vmz0 * nz0);
                    let vn1 = (vmx1 * nx1) + (vmy1 * ny1) + (vmz1 * nz1);
                    let sc0 = (((neg_k * (half * len0)) * vn0) * vn0.abs()) / three;
                    let sc1 = (((neg_k * (half * len1)) * vn1) * vn1.abs()) / three;
                    (
                        (nx0 * sc0).to_array(),
                        (ny0 * sc0).to_array(),
                        (nz0 * sc0).to_array(),
                        (nx1 * sc1).to_array(),
                        (ny1 * sc1).to_array(),
                        (nz1 * sc1).to_array(),
                    )
                } else {
                    let vax = F64x2::load(&vx0[i..]);
                    let vbx = F64x2::load(&vx0[i + 1..]);
                    let vcx = F64x2::load(&vx1[i..]);
                    let vdx = F64x2::load(&vx1[i + 1..]);
                    let vay = F64x2::load(&vy0[i..]);
                    let vby = F64x2::load(&vy0[i + 1..]);
                    let vcy = F64x2::load(&vy1[i..]);
                    let vdy = F64x2::load(&vy1[i + 1..]);
                    let vaz = F64x2::load(&vz0[i..]);
                    let vbz = F64x2::load(&vz0[i + 1..]);
                    let vcz = F64x2::load(&vz1[i..]);
                    let vdz = F64x2::load(&vz1[i + 1..]);
                    let (t0x, t0y, t0z) = if act0.any() {
                        let inv0 = one / len0;
                        let nx0 = crx0 * inv0;
                        let ny0 = cry0 * inv0;
                        let nz0 = crz0 * inv0;
                        let vmx0 = ((vax + vbx) + vcx) * third - wx;
                        let vmy0 = ((vay + vby) + vcy) * third - wy;
                        let vmz0 = ((vaz + vbz) + vcz) * third - wz;
                        let vn0 = (vmx0 * nx0) + (vmy0 * ny0) + (vmz0 * nz0);
                        let sc0 = (((neg_k * (half * len0)) * vn0) * vn0.abs()) / three;
                        (
                            F64x2::select(act0, nx0 * sc0, zero).to_array(),
                            F64x2::select(act0, ny0 * sc0, zero).to_array(),
                            F64x2::select(act0, nz0 * sc0, zero).to_array(),
                        )
                    } else {
                        ([0.0, 0.0], [0.0, 0.0], [0.0, 0.0])
                    };
                    let (t1x, t1y, t1z) = if act1.any() {
                        let inv1 = one / len1;
                        let nx1 = crx1 * inv1;
                        let ny1 = cry1 * inv1;
                        let nz1 = crz1 * inv1;
                        let vmx1 = ((vbx + vdx) + vcx) * third - wx;
                        let vmy1 = ((vby + vdy) + vcy) * third - wy;
                        let vmz1 = ((vbz + vdz) + vcz) * third - wz;
                        let vn1 = (vmx1 * nx1) + (vmy1 * ny1) + (vmz1 * nz1);
                        let sc1 = (((neg_k * (half * len1)) * vn1) * vn1.abs()) / three;
                        (
                            F64x2::select(act1, nx1 * sc1, zero).to_array(),
                            F64x2::select(act1, ny1 * sc1, zero).to_array(),
                            F64x2::select(act1, nz1 * sc1, zero).to_array(),
                        )
                    } else {
                        ([0.0, 0.0], [0.0, 0.0], [0.0, 0.0])
                    };
                    (t0x, t0y, t0z, t1x, t1y, t1z)
                };

                // Exact left-to-right accumulation order via 3-element slice windows.
                let a = &mut fx0[i..i + 3];
                a[0] += t0x[0];
                a[1] = ((a[1] + t0x[0]) + t1x[0]) + t0x[1];
                a[2] = (a[2] + t0x[1]) + t1x[1];
                let b = &mut fx1[i..i + 3];
                b[0] = (b[0] + t0x[0]) + t1x[0];
                b[1] = ((b[1] + t1x[0]) + t0x[1]) + t1x[1];
                b[2] += t1x[1];

                let a = &mut fy0[i..i + 3];
                a[0] += t0y[0];
                a[1] = ((a[1] + t0y[0]) + t1y[0]) + t0y[1];
                a[2] = (a[2] + t0y[1]) + t1y[1];
                let b = &mut fy1[i..i + 3];
                b[0] = (b[0] + t0y[0]) + t1y[0];
                b[1] = ((b[1] + t1y[0]) + t0y[1]) + t1y[1];
                b[2] += t1y[1];

                let a = &mut fz0[i..i + 3];
                a[0] += t0z[0];
                a[1] = ((a[1] + t0z[0]) + t1z[0]) + t0z[1];
                a[2] = (a[2] + t0z[1]) + t1z[1];
                let b = &mut fz1[i..i + 3];
                b[0] = (b[0] + t0z[0]) + t1z[0];
                b[1] = ((b[1] + t1z[0]) + t0z[1]) + t1z[1];
                b[2] += t1z[1];

                i += 2;
            }
            if i < cols {
                let pa = Vec3::new(px0[i], py0[i], pz0[i]);
                let pb = Vec3::new(px0[i + 1], py0[i + 1], pz0[i + 1]);
                let pc = Vec3::new(px1[i], py1[i], pz1[i]);
                let pd = Vec3::new(px1[i + 1], py1[i + 1], pz1[i + 1]);
                let va = Vec3::new(vx0[i], vy0[i], vz0[i]);
                let vb = Vec3::new(vx0[i + 1], vy0[i + 1], vz0[i + 1]);
                let vc = Vec3::new(vx1[i], vy1[i], vz1[i]);
                let vd = Vec3::new(vx1[i + 1], vy1[i + 1], vz1[i + 1]);
                let cross0 = (pb - pa).cross(pc - pa);
                let len0 = cloth_sqrt(cross0.length_squared());
                if len0 > 0.0 {
                    let n0 = cross0 * (1.0 / len0);
                    let v0 = (va + vb + vc) * (1.0 / 3.0) - self.wind;
                    let vn0 = v0.dot(n0);
                    let f0 = n0 * (-k * (0.5 * len0) * vn0 * abs(vn0) / 3.0);
                    fx0[i] += f0.x;
                    fx0[i + 1] += f0.x;
                    fx1[i] += f0.x;
                    fy0[i] += f0.y;
                    fy0[i + 1] += f0.y;
                    fy1[i] += f0.y;
                    fz0[i] += f0.z;
                    fz0[i + 1] += f0.z;
                    fz1[i] += f0.z;
                }
                let cross1 = (pd - pb).cross(pc - pb);
                let len1 = cloth_sqrt(cross1.length_squared());
                if len1 > 0.0 {
                    let n1 = cross1 * (1.0 / len1);
                    let v1 = (vb + vd + vc) * (1.0 / 3.0) - self.wind;
                    let vn1 = v1.dot(n1);
                    let f1 = n1 * (-k * (0.5 * len1) * vn1 * abs(vn1) / 3.0);
                    fx0[i + 1] += f1.x;
                    fx1[i + 1] += f1.x;
                    fx1[i] += f1.x;
                    fy0[i + 1] += f1.y;
                    fy1[i + 1] += f1.y;
                    fy1[i] += f1.y;
                    fz0[i + 1] += f1.z;
                    fz1[i + 1] += f1.z;
                    fz1[i] += f1.z;
                }
            }
        }
    }

    /// Adds up aerodynamic drag across all cloth triangles directly from the
    /// SoA position/velocity buffers, bit-identical to [`Self::accumulate_drag`]
    /// with zero per-substep SoA→AoS copies. Uses [`F64x2`] pairs on native
    /// targets and a compact direct-SoA loop on `wasm32` to stay within the
    /// tight `.simd.wasm` byte budget.
    #[cfg(not(all(target_arch = "wasm32", not(target_feature = "simd128"))))]
    #[inline(never)]
    fn accumulate_drag_soa(&mut self) {
        self.forces.fill(Vec3::ZERO);
        let p_count = self.positions.len();
        let (pos_buf, rest) = self.soa.split_at(3 * p_count);
        let (_, vel_buf) = rest.split_at(3 * p_count);
        let (px, pos_yz) = pos_buf.split_at(p_count);
        let (py, pz) = pos_yz.split_at(p_count);
        let (vx, vel_yz) = vel_buf.split_at(p_count);
        let (vy, vz) = vel_yz.split_at(p_count);

        let k = 0.5 * self.air_density * self.drag_coefficient;
        let tris = &self.triangles;
        let mut ti = 0;

        #[cfg(not(target_arch = "wasm32"))]
        {
            let zero = F64x2::splat(0.0);
            let one = F64x2::splat(1.0);
            let half = F64x2::splat(0.5);
            let third = F64x2::splat(1.0 / 3.0);
            let three = F64x2::splat(3.0);
            let neg_k = F64x2::splat(-k);
            let wx = F64x2::splat(self.wind.x);
            let wy = F64x2::splat(self.wind.y);
            let wz = F64x2::splat(self.wind.z);

            while ti + 2 <= tris.len() {
                let [a0, b0, c0] = [
                    tris[ti][0] as usize,
                    tris[ti][1] as usize,
                    tris[ti][2] as usize,
                ];
                let [a1, b1, c1] = [
                    tris[ti + 1][0] as usize,
                    tris[ti + 1][1] as usize,
                    tris[ti + 1][2] as usize,
                ];
                let pax = F64x2::new(px[a0], px[a1]);
                let pay = F64x2::new(py[a0], py[a1]);
                let paz = F64x2::new(pz[a0], pz[a1]);
                let abx = F64x2::new(px[b0], px[b1]) - pax;
                let aby = F64x2::new(py[b0], py[b1]) - pay;
                let abz = F64x2::new(pz[b0], pz[b1]) - paz;
                let acx = F64x2::new(px[c0], px[c1]) - pax;
                let acy = F64x2::new(py[c0], py[c1]) - pay;
                let acz = F64x2::new(pz[c0], pz[c1]) - paz;

                let crx = aby * acz - abz * acy;
                let cry = abz * acx - abx * acz;
                let crz = abx * acy - aby * acx;
                let len = ((crx * crx) + (cry * cry) + (crz * crz)).sqrt();
                let active = len.gt(zero);
                if active.any() {
                    let inv_len = one / len;
                    let nx = crx * inv_len;
                    let ny = cry * inv_len;
                    let nz = crz * inv_len;
                    let area = half * len;
                    let vmx = ((F64x2::new(vx[a0], vx[a1]) + F64x2::new(vx[b0], vx[b1]))
                        + F64x2::new(vx[c0], vx[c1]))
                        * third
                        - wx;
                    let vmy = ((F64x2::new(vy[a0], vy[a1]) + F64x2::new(vy[b0], vy[b1]))
                        + F64x2::new(vy[c0], vy[c1]))
                        * third
                        - wy;
                    let vmz = ((F64x2::new(vz[a0], vz[a1]) + F64x2::new(vz[b0], vz[b1]))
                        + F64x2::new(vz[c0], vz[c1]))
                        * third
                        - wz;
                    let vn = (vmx * nx) + (vmy * ny) + (vmz * nz);
                    let scale = (((neg_k * area) * vn) * vn.abs()) / three;
                    let [fx0, fx1] = (nx * scale).to_array();
                    let [fy0, fy1] = (ny * scale).to_array();
                    let [fz0, fz1] = (nz * scale).to_array();
                    let [l0, l1] = len.to_array();
                    if l0 > 0.0 {
                        let f0 = Vec3::new(fx0, fy0, fz0);
                        self.forces[a0] += f0;
                        self.forces[b0] += f0;
                        self.forces[c0] += f0;
                    }
                    if l1 > 0.0 {
                        let f1 = Vec3::new(fx1, fy1, fz1);
                        self.forces[a1] += f1;
                        self.forces[b1] += f1;
                        self.forces[c1] += f1;
                    }
                }
                ti += 2;
            }
        }
        while ti < tris.len() {
            let [a, b, c] = [
                tris[ti][0] as usize,
                tris[ti][1] as usize,
                tris[ti][2] as usize,
            ];
            let pa = Vec3::new(px[a], py[a], pz[a]);
            let pb = Vec3::new(px[b], py[b], pz[b]);
            let pc = Vec3::new(px[c], py[c], pz[c]);
            let cross = (pb - pa).cross(pc - pa);
            let len = cloth_sqrt(cross.length_squared());
            if len > 0.0 {
                let n = cross * (1.0 / len);
                let area = 0.5 * len;
                let va = Vec3::new(vx[a], vy[a], vz[a]);
                let vb = Vec3::new(vx[b], vy[b], vz[b]);
                let vc = Vec3::new(vx[c], vy[c], vz[c]);
                let v = (va + vb + vc) * (1.0 / 3.0) - self.wind;
                let vn = v.dot(n);
                let f = n * (-k * area * vn * abs(vn) / 3.0);
                self.forces[a] += f;
                self.forces[b] += f;
                self.forces[c] += f;
            }
            ti += 1;
        }
    }

    /// Saves `prev`, integrates velocities and predicted positions over SoA
    /// buffers using [`F64x2`], and applies pin targets.
    #[cfg(not(all(target_arch = "wasm32", not(target_feature = "simd128"))))]
    #[inline]
    fn predict_soa(&mut self, h: f64, keep: f64, gravity: Vec3, has_drag: bool, grid_tris: bool) {
        let p_count = self.positions.len();
        #[cfg(not(target_arch = "wasm32"))]
        let use_soa_forces = has_drag && grid_tris;
        #[cfg(target_arch = "wasm32")]
        let _ = grid_tris;
        if has_drag {
            #[cfg(not(target_arch = "wasm32"))]
            if use_soa_forces {
                self.accumulate_drag_grid_soa();
            } else {
                self.accumulate_drag_soa();
            }
            #[cfg(target_arch = "wasm32")]
            self.accumulate_drag_soa();
        }
        let (pos_buf, rest) = self.soa.split_at_mut(3 * p_count);
        let (prev_buf, rest) = rest.split_at_mut(3 * p_count);
        let (vel_buf, force_buf) = rest.split_at_mut(3 * p_count);
        let _ = force_buf;
        let (px, pos_yz) = pos_buf.split_at_mut(p_count);
        let (py, pz) = pos_yz.split_at_mut(p_count);
        let (prev_x, prev_yz) = prev_buf.split_at_mut(p_count);
        let (prev_y, prev_z) = prev_yz.split_at_mut(p_count);
        let (vx, vel_yz) = vel_buf.split_at_mut(p_count);
        let (vy, vz) = vel_yz.split_at_mut(p_count);
        let hv = F64x2::splat(h);
        let keepv = F64x2::splat(keep);
        let gx = F64x2::splat(gravity.x);
        let gy = F64x2::splat(gravity.y);
        let gz = F64x2::splat(gravity.z);
        let zero = F64x2::splat(0.0);
        let mut i = 0;
        while i + 2 <= p_count {
            let opx = F64x2::load(&px[i..]);
            let opy = F64x2::load(&py[i..]);
            let opz = F64x2::load(&pz[i..]);
            opx.store(&mut prev_x[i..i + 2]);
            opy.store(&mut prev_y[i..i + 2]);
            opz.store(&mut prev_z[i..i + 2]);
            let wv = F64x2::load(&self.inv_mass[i..]);
            let active = wv.gt(zero);
            if active.any() {
                let (fx, fy, fz) = if has_drag {
                    #[cfg(not(target_arch = "wasm32"))]
                    if use_soa_forces {
                        (
                            F64x2::load(&force_buf[i..]) * wv,
                            F64x2::load(&force_buf[p_count + i..]) * wv,
                            F64x2::load(&force_buf[2 * p_count + i..]) * wv,
                        )
                    } else {
                        let f0 = self.forces[i];
                        let f1 = self.forces[i + 1];
                        (
                            F64x2::new(f0.x, f1.x) * wv,
                            F64x2::new(f0.y, f1.y) * wv,
                            F64x2::new(f0.z, f1.z) * wv,
                        )
                    }
                    #[cfg(target_arch = "wasm32")]
                    {
                        let f0 = self.forces[i];
                        let f1 = self.forces[i + 1];
                        (
                            F64x2::new(f0.x, f1.x) * wv,
                            F64x2::new(f0.y, f1.y) * wv,
                            F64x2::new(f0.z, f1.z) * wv,
                        )
                    }
                } else {
                    (zero * wv, zero * wv, zero * wv)
                };
                let ovx = F64x2::load(&vx[i..]);
                let ovy = F64x2::load(&vy[i..]);
                let ovz = F64x2::load(&vz[i..]);
                let nvx = (ovx + (gx + fx) * hv) * keepv;
                let nvy = (ovy + (gy + fy) * hv) * keepv;
                let nvz = (ovz + (gz + fz) * hv) * keepv;
                let npx = opx + nvx * hv;
                let npy = opy + nvy * hv;
                let npz = opz + nvz * hv;
                F64x2::select(active, nvx, ovx).store(&mut vx[i..i + 2]);
                F64x2::select(active, nvy, ovy).store(&mut vy[i..i + 2]);
                F64x2::select(active, nvz, ovz).store(&mut vz[i..i + 2]);
                F64x2::select(active, npx, opx).store(&mut px[i..i + 2]);
                F64x2::select(active, npy, opy).store(&mut py[i..i + 2]);
                F64x2::select(active, npz, opz).store(&mut pz[i..i + 2]);
            }
            i += 2;
        }
        while i < p_count {
            prev_x[i] = px[i];
            prev_y[i] = py[i];
            prev_z[i] = pz[i];
            let w = self.inv_mass[i];
            if w > 0.0 {
                let (fx, fy, fz) = if has_drag {
                    #[cfg(not(target_arch = "wasm32"))]
                    if use_soa_forces {
                        (
                            force_buf[i],
                            force_buf[p_count + i],
                            force_buf[2 * p_count + i],
                        )
                    } else {
                        let f = self.forces[i];
                        (f.x, f.y, f.z)
                    }
                    #[cfg(target_arch = "wasm32")]
                    {
                        let f = self.forces[i];
                        (f.x, f.y, f.z)
                    }
                } else {
                    (0.0, 0.0, 0.0)
                };
                let nvx = (vx[i] + (gravity.x + fx * w) * h) * keep;
                let nvy = (vy[i] + (gravity.y + fy * w) * h) * keep;
                let nvz = (vz[i] + (gravity.z + fz * w) * h) * keep;
                vx[i] = nvx;
                vy[i] = nvy;
                vz[i] = nvz;
                px[i] += nvx * h;
                py[i] += nvy * h;
                pz[i] += nvz * h;
            }
            i += 1;
        }
        for p in &self.pins {
            px[p.particle] = p.target.x;
            py[p.particle] = p.target.y;
            pz[p.particle] = p.target.z;
        }
    }

    /// Pushes one free SoA particle out of `col` if closer than `thickness`.
    #[cfg(not(all(target_arch = "wasm32", not(target_feature = "simd128"))))]
    #[inline(never)]
    #[allow(clippy::too_many_arguments)]
    fn resolve_soa_particle(
        col: &Collider,
        k: usize,
        thickness: f64,
        friction: f64,
        px: &mut [f64],
        py: &mut [f64],
        pz: &mut [f64],
        prev_x: &[f64],
        prev_y: &[f64],
        prev_z: &[f64],
    ) {
        let p = Vec3::new(px[k], py[k], pz[k]);
        let (dk, nn) = col.distance(p);
        if dk < thickness {
            let mut np = p + nn * (thickness - dk);
            let moved = np - Vec3::new(prev_x[k], prev_y[k], prev_z[k]);
            let slide = moved - nn * moved.dot(nn);
            np -= slide * friction;
            px[k] = np.x;
            py[k] = np.y;
            pz[k] = np.z;
        }
    }

    /// Resolves solid collider contacts directly against the SoA buffers
    /// without per-substep AoS copies, bit-identical to [`Self::collide`].
    #[cfg(not(all(target_arch = "wasm32", not(target_feature = "simd128"))))]
    #[inline(never)]
    fn collide_soa(&mut self) {
        let n = self.positions.len();
        let thickness = self.thickness;
        let friction = self.friction.clamp(0.0, 1.0);
        let (pos_buf, rest) = self.soa.split_at_mut(3 * n);
        let (prev_buf, _) = rest.split_at_mut(3 * n);
        let (px, pos_yz) = pos_buf.split_at_mut(n);
        let (py, pz) = pos_yz.split_at_mut(n);
        let (prev_x, prev_yz) = prev_buf.split_at(n);
        let (prev_y, prev_z) = prev_yz.split_at(n);

        for col in &self.colliders {
            #[cfg(not(target_arch = "wasm32"))]
            if let Collider::Plane { normal, offset } = *col {
                let zero = F64x2::splat(0.0);
                let thick_v = F64x2::splat(thickness);
                let nx = F64x2::splat(normal.x);
                let ny = F64x2::splat(normal.y);
                let nz = F64x2::splat(normal.z);
                let off_v = F64x2::splat(offset);
                let mut i = 0;
                while i + 2 <= n {
                    if F64x2::load(&self.inv_mass[i..]).gt(zero).any() {
                        let d = ((nx * F64x2::load(&px[i..]))
                            + (ny * F64x2::load(&py[i..]))
                            + (nz * F64x2::load(&pz[i..])))
                            - off_v;
                        if d.lt(thick_v).any() {
                            for k in i..i + 2 {
                                if self.inv_mass[k] > 0.0 {
                                    Self::resolve_soa_particle(
                                        col, k, thickness, friction, px, py, pz, prev_x, prev_y,
                                        prev_z,
                                    );
                                }
                            }
                        }
                    }
                    i += 2;
                }
                if i < n && self.inv_mass[i] > 0.0 {
                    Self::resolve_soa_particle(
                        col, i, thickness, friction, px, py, pz, prev_x, prev_y, prev_z,
                    );
                }
                continue;
            }
            for i in 0..n {
                if self.inv_mass[i] > 0.0 {
                    Self::resolve_soa_particle(
                        col, i, thickness, friction, px, py, pz, prev_x, prev_y, prev_z,
                    );
                }
            }
        }
    }

    /// Recovers post-projection velocities `(p - prev) * inv_h` in [`F64x2`].
    #[cfg(not(all(target_arch = "wasm32", not(target_feature = "simd128"))))]
    #[inline]
    fn recover_velocities_soa(&mut self, inv_h: f64) {
        let p_count = self.positions.len();
        let inv_hv = F64x2::splat(inv_h);
        let (pos_buf, rest) = self.soa.split_at_mut(3 * p_count);
        let (prev_buf, vel_buf) = rest.split_at_mut(3 * p_count);
        let (px, pos_yz) = pos_buf.split_at(p_count);
        let (py, pz) = pos_yz.split_at(p_count);
        let (prev_x, prev_yz) = prev_buf.split_at(p_count);
        let (prev_y, prev_z) = prev_yz.split_at(p_count);
        let (vx, vel_yz) = vel_buf.split_at_mut(p_count);
        let (vy, vz) = vel_yz.split_at_mut(p_count);
        let mut j = 0;
        while j + 2 <= p_count {
            ((F64x2::load(&px[j..]) - F64x2::load(&prev_x[j..])) * inv_hv).store(&mut vx[j..j + 2]);
            ((F64x2::load(&py[j..]) - F64x2::load(&prev_y[j..])) * inv_hv).store(&mut vy[j..j + 2]);
            ((F64x2::load(&pz[j..]) - F64x2::load(&prev_z[j..])) * inv_hv).store(&mut vz[j..j + 2]);
            j += 2;
        }
        while j < p_count {
            vx[j] = (px[j] - prev_x[j]) * inv_h;
            vy[j] = (py[j] - prev_y[j]) * inv_h;
            vz[j] = (pz[j] - prev_z[j]) * inv_h;
            j += 1;
        }
    }

    /// Runs all XPBD substeps over contiguous SoA position and velocity arrays
    /// so predict, batch projection, and velocity recovery run in [`F64x2`]
    /// without per-substep AoS/SoA copies.
    #[cfg(not(all(target_arch = "wasm32", not(target_feature = "simd128"))))]
    fn step_simd_soa(&mut self, n: u32, h: f64, inv_h: f64, keep: f64, gravity: Vec3) {
        self.sync_aos_to_soa();
        self.packed.prepare(
            &self.constraints,
            &self.batch_ranges,
            &self.inv_mass,
            h,
            self.inv_mass_version,
        );
        let p_count = self.positions.len();
        let has_drag = self.drag_coefficient > 0.0 && self.air_density > 0.0;
        let has_colliders = !self.colliders.is_empty();
        #[cfg(not(target_arch = "wasm32"))]
        let grid_tris = has_drag && self.has_canonical_grid_triangles();
        #[cfg(target_arch = "wasm32")]
        let grid_tris = false;
        for _ in 0..n {
            self.predict_soa(h, keep, gravity, has_drag, grid_tris);
            #[cfg(target_arch = "wasm32")]
            self.packed.reset_lambdas();
            let iters = self.iterations.max(1);
            for iter in 0..iters {
                let (pos_buf, _) = self.soa.split_at_mut(3 * p_count);
                let (px, pos_yz) = pos_buf.split_at_mut(p_count);
                let (py, pz) = pos_yz.split_at_mut(p_count);
                self.packed.project_all(px, py, pz, iter == 0);
            }
            if has_colliders {
                self.collide_soa();
            }
            self.recover_velocities_soa(inv_h);
        }
        self.sync_soa_to_aos();
    }

    /// Runs `n` XPBD substeps sequentially in AoS layout (used for ropes and by
    /// [`Self::step_scalar`]).
    fn step_substeps_scalar(&mut self, n: u32, h: f64, keep: f64, gravity: Vec3) {
        let inv_h = 1.0 / h;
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
            for _ in 0..self.iterations.max(1) {
                if self.rows == 1 {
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
                self.velocities[i] = (self.positions[i] - self.prev[i]) * inv_h;
            }
        }
    }

    /// Scalar reference twin of [`Self::step`], projecting the same coloured
    /// constraints one by one. Used by determinism tests and SIMD-vs-scalar
    /// benchmarks.
    pub fn step_scalar(&mut self, dt: f64, gravity: Vec3) -> Result<(), PhysicsError> {
        if !dt.is_finite() || dt <= 0.0 {
            return Err(PhysicsError::InvalidTimeStep);
        }
        if self.rows > 1 && self.colored_len != self.constraints.len() {
            self.rebuild_batches();
        }
        let n = self.substeps.max(1);
        let h = dt / f64::from(n);
        let keep = 1.0 / (1.0 + self.damping * h);
        self.step_substeps_scalar(n, h, keep, gravity);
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
            let n = cloth_normalize(*n).unwrap_or(Vec3::Y);
            out.extend_from_slice(&[
                p.x as f32, p.y as f32, p.z as f32, n.x as f32, n.y as f32, n.z as f32,
            ]);
        }
    }
}
