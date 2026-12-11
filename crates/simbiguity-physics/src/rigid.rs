//! Rigid bodies: solid objects that both move and spin, and never bend.

use crate::contacts::ConvexCore;
use crate::error::PhysicsError;
use crate::joint_rows::solve3;
use alloc::vec::Vec;
use core::f64::consts::PI;
use simbiguity_geometry::{Aabb, Ray};
use simbiguity_materials::{Finish, DEFAULT_KINETIC_RATIO};
use simbiguity_math::{Quat, Vec3};

/// The solid a rigid body is made of, in the body's own frame (centred on
/// its centre of mass).
#[derive(Debug, Clone, PartialEq)]
pub enum Shape {
    /// A ball of radius `r`.
    Sphere {
        /// Radius, in metres.
        r: f64,
    },
    /// A box reaching `half_extents` from its centre along each axis.
    Box {
        /// Half the box's width, height and depth along its own axes, in
        /// metres.
        half_extents: Vec3,
    },
    /// A capsule: every point within `r` of the segment from
    /// `(0, −half_height, 0)` to `(0, half_height, 0)`. Bottles, rolled
    /// rugs and table legs.
    Capsule {
        /// Half the length of the core segment along the body's Y axis, m
        /// (0 makes a sphere).
        half_height: f64,
        /// Radius around the segment, in metres.
        r: f64,
    },
    /// The convex hull of `points` (centred on their average). For props
    /// imported as meshes: a vase, a chair seat, a rock.
    Hull {
        /// The hull's corner points in the body's frame, in metres.
        points: Vec<Vec3>,
    },
}

impl Shape {
    /// The shape's core corners in its own frame and the radius around
    /// them (see [`ConvexCore`]).
    pub fn local_core(&self) -> (Vec<Vec3>, f64) {
        match self {
            Shape::Sphere { r } => (alloc::vec![Vec3::ZERO], *r),
            Shape::Box { half_extents: h } => {
                let mut pts = Vec::with_capacity(8);
                for x in [-1.0, 1.0] {
                    for y in [-1.0, 1.0] {
                        for z in [-1.0, 1.0] {
                            pts.push(Vec3::new(h.x * x, h.y * y, h.z * z));
                        }
                    }
                }
                (pts, 0.0)
            }
            Shape::Capsule { half_height, r } => (
                alloc::vec![
                    Vec3::new(0.0, -*half_height, 0.0),
                    Vec3::new(0.0, *half_height, 0.0)
                ],
                *r,
            ),
            Shape::Hull { points } => (points.clone(), 0.0),
        }
    }

    /// Volume, m³. A hull uses its bounding box (an overestimate; see the
    /// rigid-body contacts model card).
    pub fn volume(&self) -> f64 {
        match self {
            Shape::Sphere { r } => 4.0 / 3.0 * PI * r * r * r,
            Shape::Box { half_extents: h } => 8.0 * h.x * h.y * h.z,
            Shape::Capsule { half_height, r } => {
                PI * r * r * 2.0 * half_height + 4.0 / 3.0 * PI * r * r * r
            }
            Shape::Hull { points } => {
                let h = half_extents_of(points);
                8.0 * h.x * h.y * h.z
            }
        }
    }

    /// The half-size of the smallest box (in the body frame) around it.
    pub fn half_extents(&self) -> Vec3 {
        match self {
            Shape::Sphere { r } => Vec3::new(*r, *r, *r),
            Shape::Box { half_extents } => *half_extents,
            Shape::Capsule { half_height, r } => Vec3::new(*r, half_height + r, *r),
            Shape::Hull { points } => half_extents_of(points),
        }
    }

    /// The shape's thinnest dimension, metres: a sheet of paper's
    /// thickness, a coin's, a pin's diameter. Anything moving further than
    /// this in one step could pass through a sheet as thin as itself
    /// between two looks (see [`crate::ccd`]).
    pub fn thinnest(&self) -> f64 {
        let h = self.half_extents();
        2.0 * h.x.min(h.y).min(h.z)
    }

    /// The diagonal of the moment of inertia for a body of `mass`, kg·m².
    fn inertia(&self, mass: f64) -> Vec3 {
        match self {
            Shape::Sphere { r } => {
                let i = 0.4 * mass * r * r;
                Vec3::new(i, i, i)
            }
            Shape::Box { .. } | Shape::Hull { .. } => {
                // A hull is given the inertia of its bounding box.
                let d = self.half_extents() * 2.0;
                Vec3::new(
                    mass / 12.0 * (d.y * d.y + d.z * d.z),
                    mass / 12.0 * (d.x * d.x + d.z * d.z),
                    mass / 12.0 * (d.x * d.x + d.y * d.y),
                )
            }
            Shape::Capsule { half_height, r } => {
                // A cylinder of length 2h plus two hemispherical caps,
                // sharing the mass by volume.
                let (h, r) = (*half_height, *r);
                let vc = PI * r * r * 2.0 * h;
                let vs = 4.0 / 3.0 * PI * r * r * r;
                let mc = mass * vc / (vc + vs);
                let ms = mass - mc;
                let axial = mc * r * r / 2.0 + ms * 0.4 * r * r;
                let across =
                    mc * (h * h / 3.0 + r * r / 4.0) + ms * (0.4 * r * r + h * h + 0.75 * h * r);
                Vec3::new(across, axial, across)
            }
        }
    }
}

/// One step `h` (seconds) of a torque-free body's spin, ω̇ = −I⁻¹(ω × Iω),
/// in its own frame, where the inertia is diagonal (`inv` holds 1/I for
/// each axis). Returns the new body-frame ω.
///
/// **Why implicit.** The simple step ω += h·ω̇ evaluates the gyroscopic
/// term at the *old* ω. That always adds a little energy, and for a thin
/// body whose moments differ a lot (a key's are about 40 : 1) at a high
/// spin, the "little" is enough to double the spin every few steps: a
/// key spinning at 80 rad/s became NaN within a second. Implicit Euler
/// instead solves for the new ω that satisfies
///
/// f(ω₂) = I(ω₂ − ω₁) + h·ω₂ × Iω₂ = 0,
///
/// which never gains energy: dotting it with ω₂ gives ω₂·Iω₂ = ω₂·Iω₁,
/// and by Cauchy–Schwarz that is at most √(ω₂·Iω₂)·√(ω₁·Iω₁). It is
/// solved by Newton's method (Erin Catto, *Numerical Methods*, GDC 2015)
/// with the Jacobian J = I + h(\[ω\]ₓ·I − \[Iω\]ₓ), repeating
/// ω ← ω − J⁻¹·f(ω) until the correction vanishes. Catto stops after one
/// step; for a key that one step can still gain a few percent, so this
/// runs to convergence (at most [`GYRO_NEWTON_STEPS`], in a fixed order,
/// so the result is still deterministic).
///
/// A body with an axis that cannot turn (zero inverse inertia) has no
/// finite I to work with and keeps its ω.
pub fn implicit_gyroscopic(w: Vec3, inv: Vec3, h: f64) -> Vec3 {
    if inv.x <= 0.0 || inv.y <= 0.0 || inv.z <= 0.0 {
        return w;
    }
    let i = [1.0 / inv.x, 1.0 / inv.y, 1.0 / inv.z];
    let inertia = |v: Vec3| Vec3::new(i[0] * v.x, i[1] * v.y, i[2] * v.z);
    let w1 = w;
    let mut w2 = w;
    for _ in 0..GYRO_NEWTON_STEPS {
        let iw = inertia(w2);
        let f = inertia(w2 - w1) + w2.cross(iw) * h;
        // J = I + h(skew(ω)·I − skew(Iω)), written out column by column.
        let j = [
            Vec3::new(i[0], h * (w2.z * i[0] - iw.z), h * (-w2.y * i[0] + iw.y)),
            Vec3::new(h * (-w2.z * i[1] + iw.z), i[1], h * (w2.x * i[1] - iw.x)),
            Vec3::new(h * (w2.y * i[2] - iw.y), h * (-w2.x * i[2] + iw.x), i[2]),
        ];
        let Some(dw) = solve3(j, f) else {
            break;
        };
        w2 -= dw;
        if dw.length() <= 1e-14 * (1.0 + w2.length()) {
            break;
        }
    }
    w2
}

/// Most Newton steps [`implicit_gyroscopic`] takes. It converges
/// quadratically, so three or four are typical even for a tumbling key.
pub const GYRO_NEWTON_STEPS: usize = 8;

fn half_extents_of(points: &[Vec3]) -> Vec3 {
    let mut h = Vec3::ZERO;
    for p in points {
        h.x = h.x.max(p.x.abs());
        h.y = h.y.max(p.y.abs());
        h.z = h.z.max(p.z.abs());
    }
    h
}

/// Seconds a body must stay nearly still before it may fall asleep.
pub const TIME_TO_SLEEP: f64 = 0.5;

/// A solid object with mass, shape and orientation that translates and
/// rotates under forces and torques.
#[derive(Debug, Clone)]
pub struct RigidBody {
    /// Mass, in kilograms.
    pub mass: f64,
    /// 1 / mass, in 1/kg; stored because the solver divides by mass often.
    pub inv_mass: f64,
    /// Diagonal of the inverse inertia tensor in the body's own frame, in
    /// 1/(kg·m²). Larger means easier to spin about that axis.
    pub inv_inertia_body: Vec3, // Diagonal elements of the inverse inertia tensor
    /// The body's collision and inertia shape.
    pub shape: Shape,
    /// Position of the centre of mass, in metres.
    pub position: Vec3,
    /// Rotation from the body's frame to the world frame, as a unit
    /// quaternion.
    pub orientation: Quat,
    /// Velocity of the centre of mass, in m/s.
    pub linear_velocity: Vec3,
    /// Spin rate in the world frame, in rad/s; its direction is the spin axis.
    pub angular_velocity: Vec3,
    /// Net force accumulated for this step, in newtons.
    pub force: Vec3,
    /// Net torque accumulated for this step, in newton-metres.
    pub torque: Vec3,
    /// Bounciness (0 to 1), multiplied with the ground's on contact.
    pub restitution: f64,
    /// Representative dry static friction coefficient μs of this body's
    /// surface. A pair of surfaces combines theirs (see
    /// [`crate::solver::pair_friction`]).
    pub friction: f64,
    /// Representative dry kinetic (sliding) friction coefficient μk of this
    /// body's surface. Defaults to `0.75 × friction` (0.375 for the default
    /// `friction = 0.5`).
    pub friction_kinetic: f64,
    /// The catalog material this body is made of (`simbiguity-materials`
    /// id), if any: a measured friction pair then beats the combining rule.
    pub material: Option<&'static str>,
    /// How finish and wetness scale this surface's friction (1 = as the
    /// catalog describes it).
    pub friction_scale: f64,
    /// Moved by the program, not by forces: infinitely heavy to everything
    /// it touches (a walker's body, a lift, a door). It still pushes.
    pub kinematic: bool,
    /// Asleep: not moved and not collided until something wakes it.
    pub sleeping: bool,
    /// Small and fast: always use continuous collision for this body
    /// (keys, coins, pins), not only when it outruns its own thickness.
    /// See [`crate::ccd`].
    pub ccd: bool,
    /// How long it has been nearly still, seconds.
    pub still_time: f64,
    /// Opt-in brittle fracture configuration (`None` = unbreakable).
    #[cfg(feature = "fracture")]
    pub breakable: Option<crate::fracture::Breakable>,
}

impl RigidBody {
    /// A body of `mass` kg shaped `shape`, at rest at `position`.
    pub fn new(mass: f64, shape: Shape, position: Vec3) -> Result<Self, PhysicsError> {
        if !(mass > 0.0 && mass.is_finite()) {
            return Err(PhysicsError::InvalidParameter);
        }
        match &shape {
            Shape::Sphere { r } if r.is_nan() || *r <= 0.0 => {
                return Err(PhysicsError::InvalidParameter)
            }
            Shape::Box { half_extents: h } if !(h.x > 0.0 && h.y > 0.0 && h.z > 0.0) => {
                return Err(PhysicsError::InvalidParameter)
            }
            Shape::Capsule { half_height, r } if !(*half_height >= 0.0 && *r > 0.0) => {
                return Err(PhysicsError::InvalidParameter)
            }
            Shape::Hull { points } if points.len() < 4 => {
                return Err(PhysicsError::InvalidParameter)
            }
            _ => {}
        }
        let i = shape.inertia(mass);
        if !(i.x > 0.0 && i.y > 0.0 && i.z > 0.0) {
            return Err(PhysicsError::InvalidParameter);
        }
        Ok(Self {
            mass,
            inv_mass: 1.0 / mass,
            inv_inertia_body: Vec3::new(1.0 / i.x, 1.0 / i.y, 1.0 / i.z),
            shape,
            position,
            orientation: Quat::IDENTITY,
            linear_velocity: Vec3::ZERO,
            angular_velocity: Vec3::ZERO,
            force: Vec3::ZERO,
            torque: Vec3::ZERO,
            restitution: 0.5,
            friction: 0.5,
            friction_kinetic: 0.5 * DEFAULT_KINETIC_RATIO,
            material: None,
            friction_scale: 1.0,
            kinematic: false,
            sleeping: false,
            ccd: false,
            still_time: 0.0,
            #[cfg(feature = "fracture")]
            breakable: None,
        })
    }

    /// A capsule of `mass` kg (see [`Shape::Capsule`]).
    pub fn new_capsule(
        mass: f64,
        half_height: f64,
        r: f64,
        position: Vec3,
    ) -> Result<Self, PhysicsError> {
        Self::new(mass, Shape::Capsule { half_height, r }, position)
    }

    /// A convex hull of `mass` kg around `points` (body frame; they are
    /// re-centred on their average, which becomes `position`).
    pub fn new_hull(mass: f64, points: &[Vec3], position: Vec3) -> Result<Self, PhysicsError> {
        if points.is_empty() {
            return Err(PhysicsError::InvalidParameter);
        }
        let mut c = Vec3::ZERO;
        for &p in points {
            c += p;
        }
        c = c * (1.0 / points.len() as f64);
        let local = points.iter().map(|&p| p - c).collect();
        Self::new(mass, Shape::Hull { points: local }, position)
    }

    /// A kinematic body: moved only by setting its position and velocity,
    /// infinitely heavy to whatever it pushes.
    pub fn new_kinematic(shape: Shape, position: Vec3) -> Result<Self, PhysicsError> {
        let mut b = Self::new(1.0, shape, position)?;
        b.kinematic = true;
        b.inv_mass = 0.0;
        b.inv_inertia_body = Vec3::ZERO;
        Ok(b)
    }

    /// The same body made of catalog material `id`: its mass becomes
    /// density × volume, and its friction the material's, with `finish`
    /// and `wetness` (0 dry … 1 soaked) applied.
    pub fn made_of(mut self, id: &str, finish: Finish, wetness: f64) -> Result<Self, PhysicsError> {
        let (m, dry, dry_kinetic, friction_scale) =
            crate::surface::material_surface(id, finish, wetness)?;
        let mass = m.mechanics.density.value * self.shape.volume();
        if !self.kinematic {
            let scale = self.mass / mass;
            self.mass = mass;
            self.inv_mass = 1.0 / mass;
            self.inv_inertia_body = self.inv_inertia_body * scale;
        }
        self.friction = dry;
        self.friction_kinetic = dry_kinetic;
        self.friction_scale = friction_scale;
        self.material = Some(m.id);
        Ok(self)
    }

    /// The same body with its mass set to `mass` kg, its inertia scaled to
    /// match (a hollow crate, a prop whose real mass is known).
    pub fn with_mass(mut self, mass: f64) -> Result<Self, PhysicsError> {
        if !(mass > 0.0 && mass.is_finite()) {
            return Err(PhysicsError::InvalidParameter);
        }
        if !self.kinematic {
            let scale = self.mass / mass;
            self.mass = mass;
            self.inv_mass = 1.0 / mass;
            self.inv_inertia_body = self.inv_inertia_body * scale;
        }
        Ok(self)
    }

    /// Attaches opt-in brittle fracture configuration to this body so impacts
    /// exceeding its Griffith–Irwin / Weibull strength shatter it into convex
    /// Voronoi fragments.
    #[cfg(feature = "fracture")]
    pub fn breakable(mut self, breakable: crate::fracture::Breakable) -> Self {
        self.breakable = Some(breakable);
        self
    }

    /// Moves `p` from the body's frame into the world.
    pub fn to_world(&self, p: Vec3) -> Vec3 {
        self.position + self.orientation.rotate(p)
    }

    /// Moves `p` from the world into the body's frame.
    pub fn to_local(&self, p: Vec3) -> Vec3 {
        self.orientation.conjugate().rotate(p - self.position)
    }

    /// The body's collision core in world space.
    pub fn core(&self) -> ConvexCore {
        let (pts, radius) = self.shape.local_core();
        ConvexCore {
            points: pts.into_iter().map(|p| self.to_world(p)).collect(),
            radius,
        }
    }

    /// The world-space box around the body.
    pub fn bounds(&self) -> Aabb {
        let core = self.core();
        Aabb::around(core.points.iter().copied()).expanded(core.radius)
    }

    /// Velocity of the body's material at world point `p`.
    pub fn velocity_at(&self, p: Vec3) -> Vec3 {
        self.linear_velocity + self.angular_velocity.cross(p - self.position)
    }

    /// Wakes the body (it will be moved and collided again).
    pub fn wake(&mut self) {
        self.sleeping = false;
        self.still_time = 0.0;
    }

    /// Gives the body an impulse `j` (N·s) at world point `p`: its
    /// momentum jumps by `j`, and it starts spinning by `r × j`.
    pub fn apply_impulse(&mut self, j: Vec3, p: Vec3) {
        if self.kinematic {
            return;
        }
        self.wake();
        self.linear_velocity += j * self.inv_mass;
        self.angular_velocity += self.apply_inv_inertia_world((p - self.position).cross(j));
    }

    /// How far along `ray` its surface is, if the ray hits it.
    ///
    /// *Sphere tracing*: the distance from the ray's tip to the shape is a
    /// safe step (nothing of the shape is nearer), so step by it until it
    /// is under a tenth of a millimetre. It needs nothing but a distance,
    /// so it works for every shape.
    pub fn ray_cast(&self, ray: &Ray, max_distance: f64) -> Option<f64> {
        let core = self.core();
        let speed = ray.dir.length();
        if speed.is_nan() || speed <= 0.0 {
            return None;
        }
        let mut t = 0.0;
        for _ in 0..64 {
            let tip = ray.at(t);
            let gap = match crate::gjk::proximity(&core.points, core::slice::from_ref(&tip)) {
                crate::gjk::Proximity::Separated { distance, .. } => distance - core.radius,
                crate::gjk::Proximity::Overlapping { .. } => -core.radius,
            };
            if gap < 1e-4 {
                return Some(t);
            }
            t += gap / speed;
            if t * speed > max_distance {
                return None;
            }
        }
        None
    }

    /// Kinetic energy, joules: ½mv² + ½ω·Iω.
    pub fn kinetic_energy(&self) -> f64 {
        if self.kinematic {
            return 0.0;
        }
        0.5 * self.mass * self.linear_velocity.length_squared()
            + 0.5
                * self
                    .angular_velocity
                    .dot(self.apply_inertia_world(self.angular_velocity))
    }

    /// A solid sphere of `mass` kg and radius `r` m at `position`, at rest,
    /// with inertia I = (2/5)·m·r² about every axis.
    ///
    /// Returns [`PhysicsError::InvalidParameter`] if the mass or radius is
    /// not positive.
    pub fn new_sphere(mass: f64, r: f64, position: Vec3) -> Result<Self, PhysicsError> {
        Self::new(mass, Shape::Sphere { r }, position)
    }

    /// A solid box of `mass` kg reaching `half_extents` (m) from its centre
    /// at `position`, at rest, with inertia I_x = m·(h² + d²)/12 and so on.
    ///
    /// Returns [`PhysicsError::InvalidParameter`] if the mass or any
    /// half-extent is not positive.
    pub fn new_box(mass: f64, half_extents: Vec3, position: Vec3) -> Result<Self, PhysicsError> {
        Self::new(mass, Shape::Box { half_extents }, position)
    }

    /// Multiplies a world-frame vector by the inverse inertia tensor, I⁻¹·v,
    /// by rotating into the body frame, scaling, and rotating back. Turns a
    /// torque or angular impulse into a change in angular velocity.
    pub fn apply_inv_inertia_world(&self, v: Vec3) -> Vec3 {
        let v_body = self.orientation.conjugate().rotate(v);
        let i_inv_v_body = Vec3::new(
            self.inv_inertia_body.x * v_body.x,
            self.inv_inertia_body.y * v_body.y,
            self.inv_inertia_body.z * v_body.z,
        );
        self.orientation.rotate(i_inv_v_body)
    }

    /// Multiplies a world-frame vector by the inertia tensor, I·v. Applied to
    /// the angular velocity it gives the angular momentum, in kg·m²/s.
    pub fn apply_inertia_world(&self, v: Vec3) -> Vec3 {
        let v_body = self.orientation.conjugate().rotate(v);
        let i_v_body = Vec3::new(
            v_body.x / self.inv_inertia_body.x,
            v_body.y / self.inv_inertia_body.y,
            v_body.z / self.inv_inertia_body.z,
        );
        self.orientation.rotate(i_v_body)
    }

    /// Advances the angular velocity by `dt` seconds using Euler's rotation
    /// equations in the body frame, I·dω/dt = τ − ω × (I·ω). The gyroscopic
    /// ω × (I·ω) term is what makes a spinning racket flip; it is stepped
    /// implicitly ([`implicit_gyroscopic`]) so a thin spinning key cannot
    /// gain energy from it. Stores and returns the new world-frame ω.
    pub fn integrate_angular_velocity(&mut self, dt: f64) -> Vec3 {
        let w_body = self.orientation.conjugate().rotate(self.angular_velocity);
        let torque_body = self.orientation.conjugate().rotate(self.torque);
        let inv = self.inv_inertia_body;
        let spun = implicit_gyroscopic(w_body, inv, dt);
        let w_body_new = spun
            + Vec3::new(
                torque_body.x * inv.x,
                torque_body.y * inv.y,
                torque_body.z * inv.z,
            ) * dt;
        let w_new = self.orientation.rotate(w_body_new);
        self.angular_velocity = w_new;
        w_new
    }

    /// Advances the orientation by one step of the *world-frame* angular
    /// velocity `w`, using dq/dt = ½·(0, ω)·q.
    ///
    /// The order matters: a world-frame ω multiplies on the **left**. The
    /// right-multiplied form ½·q·(0, ω) is only correct when ω is measured in
    /// the body frame. Mixing them up turns the body about the wrong axis
    /// whenever it is already rotated, and that hides effects like the
    /// tennis-racket flip.
    pub fn integrate_orientation(&mut self, dt: f64, w: Vec3) {
        let q = self.orientation;
        let dq_w = -w.x * q.x - w.y * q.y - w.z * q.z;
        let dq_x = w.x * q.w + w.y * q.z - w.z * q.y;
        let dq_y = w.y * q.w + w.z * q.x - w.x * q.z;
        let dq_z = w.z * q.w + w.x * q.y - w.y * q.x;

        let new_q = Quat::new(
            self.orientation.w + dq_w * dt * 0.5,
            self.orientation.x + dq_x * dt * 0.5,
            self.orientation.y + dq_y * dt * 0.5,
            self.orientation.z + dq_z * dt * 0.5,
        );
        self.orientation = new_q.normalize();
    }
}
