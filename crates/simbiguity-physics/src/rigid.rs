use crate::error::PhysicsError;
use simbiguity_math::{Quat, Vec3};

#[derive(Debug, Clone)]
pub enum Shape {
    Sphere { r: f64 },
    Box { half_extents: Vec3 },
}

#[derive(Debug, Clone)]
pub struct RigidBody {
    pub mass: f64,
    pub inv_mass: f64,
    pub inv_inertia_body: Vec3, // Diagonal elements of the inverse inertia tensor
    pub shape: Shape,
    pub position: Vec3,
    pub orientation: Quat,
    pub linear_velocity: Vec3,
    pub angular_velocity: Vec3,
    pub force: Vec3,
    pub torque: Vec3,
    pub restitution: f64,
    pub friction: f64,
}

impl RigidBody {
    pub fn new_sphere(mass: f64, r: f64, position: Vec3) -> Result<Self, PhysicsError> {
        if mass <= 0.0 || mass.is_nan() || r <= 0.0 || r.is_nan() {
            return Err(PhysicsError::InvalidParameter); // assuming InvalidParameter or NonPositiveMass
        }
        let i = (2.0 / 5.0) * mass * r * r;
        let inv_i = 1.0 / i;

        Ok(Self {
            mass,
            inv_mass: 1.0 / mass,
            inv_inertia_body: Vec3::new(inv_i, inv_i, inv_i),
            shape: Shape::Sphere { r },
            position,
            orientation: Quat::IDENTITY,
            linear_velocity: Vec3::ZERO,
            angular_velocity: Vec3::ZERO,
            force: Vec3::ZERO,
            torque: Vec3::ZERO,
            restitution: 0.5,
            friction: 0.5,
        })
    }

    pub fn new_box(mass: f64, half_extents: Vec3, position: Vec3) -> Result<Self, PhysicsError> {
        if mass <= 0.0
            || mass.is_nan()
            || half_extents.x <= 0.0
            || half_extents.y <= 0.0
            || half_extents.z <= 0.0
        {
            return Err(PhysicsError::InvalidParameter);
        }
        let h = half_extents;
        let d = Vec3::new(h.x * 2.0, h.y * 2.0, h.z * 2.0); // full extents
        let ix = (mass / 12.0) * (d.y * d.y + d.z * d.z);
        let iy = (mass / 12.0) * (d.x * d.x + d.z * d.z);
        let iz = (mass / 12.0) * (d.x * d.x + d.y * d.y);

        Ok(Self {
            mass,
            inv_mass: 1.0 / mass,
            inv_inertia_body: Vec3::new(1.0 / ix, 1.0 / iy, 1.0 / iz),
            shape: Shape::Box { half_extents },
            position,
            orientation: Quat::IDENTITY,
            linear_velocity: Vec3::ZERO,
            angular_velocity: Vec3::ZERO,
            force: Vec3::ZERO,
            torque: Vec3::ZERO,
            restitution: 0.5,
            friction: 0.5,
        })
    }

    pub fn apply_inv_inertia_world(&self, v: Vec3) -> Vec3 {
        let v_body = self.orientation.conjugate().rotate(v);
        let i_inv_v_body = Vec3::new(
            self.inv_inertia_body.x * v_body.x,
            self.inv_inertia_body.y * v_body.y,
            self.inv_inertia_body.z * v_body.z,
        );
        self.orientation.rotate(i_inv_v_body)
    }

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
