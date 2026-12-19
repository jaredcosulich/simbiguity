//! Floating maritime navigation buoy dynamics and 3D scene mesh assembly.

use simbiguity_math::float::{atan2, sqrt};
use simbiguity_math::{Mat4, Quat, Vec3};
use simbiguity_render::{Material, Mesh, NodeId, Scene};
use simbiguity_waves::{OceanCascades, OceanCascades4F32, OceanCascadesF32, GRAVITY};

/// Maritime spar/can navigation buoy floating on the ocean surface.
///
/// Driven by multi-point Archimedes buoyancy sampled from
/// [`OceanCascades::height_at`] and [`OceanCascades::velocity_at`] at the
/// hull centre and four float-collar quadrants, with hydrodynamic drag and
/// a soft mooring tether so the buoy rides swells without drifting away.
#[derive(Debug, Clone)]
pub struct FloatingBuoy {
    /// World position of the buoy's hull centre (m).
    pub pos: Vec3,
    /// Linear velocity (m/s).
    pub vel: Vec3,
    /// Roll angle around Z (rad).
    pub roll: f64,
    /// Pitch angle around X (rad).
    pub pitch: f64,
    /// Angular velocity (roll_rate, pitch_rate) in rad/s.
    pub ang_vel: [f64; 2],
    /// Buoyant float collar radius (m).
    pub radius: f64,
    /// Hull draft / height (m).
    pub draft: f64,
}

impl FloatingBuoy {
    /// Creates a buoy moored near the world origin at initial surface height `h0`.
    pub fn new(h0: f64) -> FloatingBuoy {
        FloatingBuoy {
            pos: Vec3::new(0.0, h0, 0.0),
            vel: Vec3::ZERO,
            roll: 0.0,
            pitch: 0.0,
            ang_vel: [0.0, 0.0],
            radius: 1.05,
            draft: 1.4,
        }
    }

    /// Steps the floating buoy forward by `dt` seconds against `ocean`.
    pub fn step(&mut self, ocean: &OceanCascades, dt: f64) {
        self.step_surface(
            |x, z| ocean.height_at(x, z),
            |x, z| ocean.velocity_at(x, z),
            dt,
        );
    }

    /// Steps the floating buoy forward by `dt` seconds against a display-precision
    /// (`f32`) three-cascade ocean.
    #[allow(dead_code)]
    pub(crate) fn step_f32(&mut self, ocean: &OceanCascadesF32, dt: f64) {
        self.step_surface(
            |x, z| ocean.height_at(x, z),
            |x, z| ocean.velocity_at(x, z),
            dt,
        );
    }

    /// Steps the floating buoy forward by `dt` seconds against a four-cascade
    /// (`f32`) spectral ocean.
    pub(crate) fn step_4f32(&mut self, ocean: &OceanCascades4F32, dt: f64) {
        self.step_surface(
            |x, z| ocean.height_at(x, z),
            |x, z| ocean.velocity_at(x, z),
            dt,
        );
    }

    fn step_surface(
        &mut self,
        height_at: impl Fn(f64, f64) -> f64,
        velocity_at: impl Fn(f64, f64) -> Vec3,
        dt: f64,
    ) {
        let sub_steps = 4;
        let h_dt = (dt.clamp(0.0, 0.1)) / (sub_steps as f64);
        let r = self.radius;

        for _ in 0..sub_steps {
            let h_c = height_at(self.pos.x, self.pos.z);
            let v_w = velocity_at(self.pos.x, self.pos.z);

            // Four float-collar sample points for multi-point wave-slope torque.
            let h_px = height_at(self.pos.x + r, self.pos.z);
            let h_mx = height_at(self.pos.x - r, self.pos.z);
            let h_pz = height_at(self.pos.x, self.pos.z + r);
            let h_mz = height_at(self.pos.x, self.pos.z - r);
            let h_avg = 0.2 * (h_c + h_px + h_mx + h_pz + h_mz);

            // Archimedes heave: equilibrium draft is half the hull height.
            let submergence = simbiguity_math::clamp_f64(
                h_avg - (self.pos.y - 0.5 * self.draft),
                0.0,
                self.draft,
            );
            let eq_sub = 0.5 * self.draft;
            let buoy_accel_y = GRAVITY * (submergence / eq_sub - 1.0);
            let heave_drag = -2.4 * (self.vel.y - v_w.y);

            // Horizontal wave orbital surge + gentle mooring tether spring.
            let surge_x = 1.6 * (v_w.x - self.vel.x) - 0.35 * self.pos.x;
            let surge_z = 1.6 * (v_w.z - self.vel.z) - 0.35 * self.pos.z;

            self.vel.x += surge_x * h_dt;
            self.vel.y += (buoy_accel_y + heave_drag) * h_dt;
            self.vel.z += surge_z * h_dt;
            self.pos.x += self.vel.x * h_dt;
            self.pos.y += self.vel.y * h_dt;
            self.pos.z += self.vel.z * h_dt;

            // Target tilt aligns buoy mast with local water slope across float collar.
            let slope_x = (h_px - h_mx) / (2.0 * r);
            let slope_z = (h_pz - h_mz) / (2.0 * r);
            let target_roll = atan2(-slope_x, 1.0).clamp(-0.78, 0.78);
            let target_pitch = atan2(slope_z, 1.0).clamp(-0.78, 0.78);

            let k_rot = 14.0;
            let c_rot = 3.2;
            let a_roll = k_rot * (target_roll - self.roll) - c_rot * self.ang_vel[0];
            let a_pitch = k_rot * (target_pitch - self.pitch) - c_rot * self.ang_vel[1];
            self.ang_vel[0] += a_roll * h_dt;
            self.ang_vel[1] += a_pitch * h_dt;
            self.roll = (self.roll + self.ang_vel[0] * h_dt).clamp(-0.85, 0.85);
            self.pitch = (self.pitch + self.ang_vel[1] * h_dt).clamp(-0.85, 0.85);
        }
    }

    /// Orientation quaternion matching current `(pitch, roll)` tilt.
    pub fn orientation(&self) -> Quat {
        Quat::from_axis_angle(Vec3::Z, self.roll) * Quat::from_axis_angle(Vec3::X, self.pitch)
    }

    /// Total tilt from vertical in degrees.
    pub fn tilt_deg(&self) -> f64 {
        let up = self.orientation().rotate(Vec3::Y);
        let c = up.y.clamp(-1.0, 1.0);
        let s = sqrt((1.0 - c * c).max(0.0));
        atan2(s, c).to_degrees()
    }
}

#[cfg_attr(target_arch = "wasm32", inline(never))]
fn make_bevelled_cylinder(radius: f64, height: f64, bevel: f64, segments: u32, rings: u32) -> Mesh {
    Mesh::bevelled_cylinder(radius, height, bevel, segments, rings)
}

#[cfg_attr(target_arch = "wasm32", inline(never))]
fn make_cylinder(radius: f64, height: f64, segments: u32) -> Mesh {
    Mesh::cylinder(radius, height, segments)
}

#[cfg_attr(target_arch = "wasm32", inline(never))]
pub(crate) fn make_sphere(radius: f64, rings: u32, segments: u32) -> Mesh {
    Mesh::sphere(radius, rings, segments)
}

#[cfg_attr(target_arch = "wasm32", inline(never))]
pub(crate) fn make_catalog_mat(
    name: &str,
    tint: Option<[f32; 3]>,
    roughness: f32,
    seed: u64,
) -> Material {
    let mut mat =
        simbiguity_render::catalog_material(name, simbiguity_render::Finish::Raw, 0.0, seed)
            .with_roughness(roughness);
    if let Some(t) = tint {
        mat = mat.with_tint(t);
    }
    mat
}

/// Adds the five navigation-buoy meshes (hull, waterline stripe, steel mast,
/// radar reflector collar, glowing amber beacon lantern) to `scene`.
#[cfg_attr(target_arch = "wasm32", inline(never))]
pub(crate) fn add_buoy_meshes(scene: &mut Scene) -> [NodeId; 5] {
    let id = Mat4::IDENTITY;
    let hull_mesh = scene.add_mesh(make_bevelled_cylinder(1.05, 1.4, 0.03, 24, 2));
    let hull_mat = make_catalog_mat("lacquer", Some([0.85, 0.14, 0.11]), 0.32, 1);
    let hull = scene.add_node(hull_mesh, id, hull_mat);

    let stripe_mesh = scene.add_mesh(make_cylinder(1.09, 0.34, 24));
    let stripe_mat = make_catalog_mat("porcelain", None, 0.35, 2);
    let stripe = scene.add_node(stripe_mesh, id, stripe_mat);

    let mast_mesh = scene.add_mesh(make_cylinder(0.18, 2.2, 16));
    let mast_mat = make_catalog_mat("steel", Some([0.95, 0.22, 0.18]), 0.38, 3);
    let mast = scene.add_node(mast_mesh, id, mast_mat);

    let collar_mesh = scene.add_mesh(make_bevelled_cylinder(0.42, 0.42, 0.015, 8, 2));
    let collar_mat = make_catalog_mat("aluminium", None, 0.35, 4);
    let collar = scene.add_node(collar_mesh, id, collar_mat);

    let lamp_mesh = scene.add_mesh(make_sphere(0.24, 12, 16));
    let lamp_mat = Material::emissive([1.0, 0.78, 0.22], 0.15, 18.0);
    let lamp = scene.add_node(lamp_mesh, id, lamp_mat);

    [hull, stripe, mast, collar, lamp]
}

#[cfg_attr(target_arch = "wasm32", inline(never))]
fn set_buoy_part_transform(
    scene: &mut Scene,
    node_id: NodeId,
    base: Vec3,
    q: Quat,
    rot: Mat4,
    local_off: Vec3,
) {
    if let Some(node) = scene.nodes.get_mut(node_id.0) {
        let p = base + q.rotate(local_off);
        node.transform = Mat4::translation(p) * rot;
    }
}

/// Updates the five buoy scene-node transforms from `buoy`'s pose.
#[cfg_attr(target_arch = "wasm32", inline(never))]
pub(crate) fn sync_buoy_nodes(scene: &mut Scene, buoy: &FloatingBuoy, buoy_nodes: &[NodeId; 5]) {
    let q = buoy.orientation();
    let rot = Mat4::rotation(q);
    let base = buoy.pos;
    let offsets = [
        Vec3::new(0.0, 0.0, 0.0),  // hull
        Vec3::new(0.0, 0.32, 0.0), // stripe
        Vec3::new(0.0, 1.65, 0.0), // mast
        Vec3::new(0.0, 2.35, 0.0), // radar collar
        Vec3::new(0.0, 2.90, 0.0), // beacon lamp
    ];
    for (node_id, local_off) in buoy_nodes.as_slice().iter().zip(offsets.as_slice().iter()) {
        set_buoy_part_transform(scene, *node_id, base, q, rot, *local_off);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use simbiguity_waves::{OceanParams, DEFAULT_CASCADE_SIZES};

    /// Verifies multi-point Archimedes buoyancy keeps the buoy finite while
    /// tilting naturally on wind-driven ocean swells.
    #[test]
    fn floating_buoy_heaves_and_tilts_on_swell() {
        let mut ocean = OceanCascades::new(
            OceanParams::open_sea(11.0, 80.0, 250.0, 64, 42),
            DEFAULT_CASCADE_SIZES,
        )
        .expect("valid ocean");
        let mut buoy = FloatingBuoy::new(ocean.height_at(0.0, 0.0));
        let mut max_tilt = 0.0_f64;
        for step in 1..=60 {
            ocean.step(f64::from(step) * 0.1);
            buoy.step(&ocean, 0.1);
            max_tilt = max_tilt.max(buoy.tilt_deg());
        }
        assert!(buoy.pos.y.is_finite());
        assert!(
            max_tilt > 0.5 && max_tilt < 55.0,
            "unexpected tilt {max_tilt}"
        );
    }
}
