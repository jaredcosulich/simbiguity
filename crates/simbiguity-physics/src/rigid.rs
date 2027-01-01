//! Rigid bodies: solid objects that both move and spin, and never bend.

mod free_top;
mod gyro;
mod ray_cast;
mod shape;

pub use free_top::{free_top_first_flip_time, free_top_flip_interval};
pub use gyro::{implicit_gyroscopic, GYRO_NEWTON_STEPS};
pub use shape::Shape;

use crate::contacts::ConvexCore;
use crate::error::PhysicsError;
use simbiguity_geometry::Aabb;
use simbiguity_materials::{Finish, DEFAULT_KINETIC_RATIO};
use simbiguity_math::{Quat, Vec3};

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
    #[cfg_attr(target_arch = "wasm32", inline(never))]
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
    #[cfg_attr(target_arch = "wasm32", inline(never))]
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
    #[cfg_attr(target_arch = "wasm32", inline(never))]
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
    #[cfg_attr(target_arch = "wasm32", inline(never))]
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

    /// Marks whether this body is "small and fast" and should always use
    /// continuous collision detection (see [`RigidBody::ccd`] and
    /// [`crate::ccd`]).
    pub fn with_ccd(mut self, ccd: bool) -> Self {
        self.ccd = ccd;
        self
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
    #[cfg_attr(target_arch = "wasm32", inline(never))]
    #[cfg_attr(not(target_arch = "wasm32"), inline)]
    pub fn to_world(&self, p: Vec3) -> Vec3 {
        crate::vec_inline::add(
            self.position,
            crate::vec_inline::quat_rotate(self.orientation, p),
        )
    }

    /// Moves `p` from the world into the body's frame.
    #[cfg_attr(target_arch = "wasm32", inline(never))]
    #[cfg_attr(not(target_arch = "wasm32"), inline)]
    pub fn to_local(&self, p: Vec3) -> Vec3 {
        let q = Quat::new(
            self.orientation.w,
            -self.orientation.x,
            -self.orientation.y,
            -self.orientation.z,
        );
        crate::vec_inline::quat_rotate(q, crate::vec_inline::sub(p, self.position))
    }

    /// The body's collision core in world space.
    #[cfg_attr(target_arch = "wasm32", inline(never))]
    pub fn core(&self) -> ConvexCore {
        let (pts, radius) = self.shape.local_core();
        ConvexCore {
            points: pts.into_iter().map(|p| self.to_world(p)).collect(),
            radius,
        }
    }

    /// The world-space box around the body.
    #[cfg_attr(target_arch = "wasm32", inline(never))]
    pub fn bounds(&self) -> Aabb {
        #[cfg(target_arch = "wasm32")]
        {
            let c = self.core();
            Aabb::around(c.points).expanded(c.radius)
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            use crate::vec_inline::{add, quat_rotate, sub};
            match &self.shape {
                Shape::Sphere { r } => {
                    let e = Vec3::new(*r, *r, *r);
                    Aabb {
                        min: sub(self.position, e),
                        max: add(self.position, e),
                    }
                }
                Shape::Box { half_extents: h } => {
                    let c0 = quat_rotate(self.orientation, Vec3::X);
                    let c1 = quat_rotate(self.orientation, Vec3::Y);
                    let c2 = quat_rotate(self.orientation, Vec3::Z);
                    let e = Vec3::new(
                        c0.x.abs() * h.x + c1.x.abs() * h.y + c2.x.abs() * h.z,
                        c0.y.abs() * h.x + c1.y.abs() * h.y + c2.y.abs() * h.z,
                        c0.z.abs() * h.x + c1.z.abs() * h.y + c2.z.abs() * h.z,
                    );
                    Aabb {
                        min: sub(self.position, e),
                        max: add(self.position, e),
                    }
                }
                Shape::Capsule { half_height, r } => {
                    let axis = quat_rotate(self.orientation, Vec3::new(0.0, *half_height, 0.0));
                    let e = Vec3::new(axis.x.abs() + *r, axis.y.abs() + *r, axis.z.abs() + *r);
                    Aabb {
                        min: sub(self.position, e),
                        max: add(self.position, e),
                    }
                }
                Shape::Hull { points } => Aabb::around(points.iter().map(|&p| self.to_world(p))),
            }
        }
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
    #[cfg_attr(target_arch = "wasm32", inline(never))]
    pub fn new_box(mass: f64, half_extents: Vec3, position: Vec3) -> Result<Self, PhysicsError> {
        Self::new(mass, Shape::Box { half_extents }, position)
    }

    /// Multiplies a world-frame vector by the inverse inertia tensor, I⁻¹·v,
    /// by rotating into the body frame, scaling, and rotating back. Turns a
    /// torque or angular impulse into a change in angular velocity.
    #[cfg_attr(target_arch = "wasm32", inline(never))]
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
    #[cfg_attr(target_arch = "wasm32", inline(never))]
    pub fn apply_inertia_world(&self, v: Vec3) -> Vec3 {
        let v_body = self.orientation.conjugate().rotate(v);
        let i_v_body = Vec3::new(
            v_body.x / self.inv_inertia_body.x,
            v_body.y / self.inv_inertia_body.y,
            v_body.z / self.inv_inertia_body.z,
        );
        self.orientation.rotate(i_v_body)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifies that the zero-allocation analytical `RigidBody::bounds()`
    /// matches `Aabb::around(core.points).expanded(core.radius)` across rotated
    /// spheres, boxes, capsules, and hulls.
    #[test]
    fn analytical_bounds_match_world_core_aabb() {
        let rot = Quat::from_axis_angle(Vec3::new(1.0, 2.0, -0.5).normalize().unwrap(), 0.73);
        let pos = Vec3::new(1.5, -0.4, 2.25);
        let shapes = [
            Shape::Sphere { r: 0.3 },
            Shape::Box {
                half_extents: Vec3::new(0.2, 0.05, 0.4),
            },
            Shape::Capsule {
                half_height: 0.35,
                r: 0.07,
            },
            Shape::Hull {
                points: alloc::vec![
                    Vec3::new(0.2, 0.1, 0.0),
                    Vec3::new(-0.2, 0.1, 0.1),
                    Vec3::new(0.0, -0.3, 0.2),
                    Vec3::new(0.0, 0.1, -0.25),
                ],
            },
        ];
        for shape in shapes {
            let mut b = RigidBody::new(1.0, shape, pos).unwrap();
            b.orientation = rot;
            let got = b.bounds();
            let core = b.core();
            let want = Aabb::around(core.points).expanded(core.radius);
            assert!((got.min - want.min).length() < 1e-12);
            assert!((got.max - want.max).length() < 1e-12);
        }
    }
}
