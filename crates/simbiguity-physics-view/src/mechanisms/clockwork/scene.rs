//! Per-frame 3D scene placement for the four moving clockwork mechanisms.

use core::f64::consts::{FRAC_PI_2, TAU};

use simbiguity_math::{Mat4, Quat, Vec3};
use simbiguity_physics::escapement::seconds_pendulum_length;
use simbiguity_physics::mechanism_scenes::G;
use simbiguity_render::{catalog_material, Finish, Material, MeshId, Scene};

use super::meshes::{ClockworkMeshes, BENCH_TOP_Y, BENCH_Z};
use super::{ClockworkBench, LockKey};

#[inline(never)]
fn add_part(scene: &mut Scene, mesh: MeshId, pos: Vec3, ang: f64, scale: Vec3, mat: Material) {
    let t = Mat4::translation(pos)
        * Mat4::rotation(Quat::from_axis_angle(Vec3::Z, ang))
        * Mat4::scale(scale);
    scene.add_node(mesh, t, mat);
}

#[inline(never)]
fn add_local_box(
    scene: &mut Scene,
    cuboid: MeshId,
    parent: Mat4,
    offset: Vec3,
    scale: Vec3,
    mat: Material,
) {
    scene.add_node(
        cuboid,
        parent * Mat4::translation(offset) * Mat4::scale(scale),
        mat,
    );
}

#[inline(never)]
fn place_key(
    scene: &mut Scene,
    meshes: &ClockworkMeshes,
    xf: Mat4,
    bow_mat: Material,
    bit_mat: Material,
) {
    scene.add_node(meshes.key_bow, xf, bow_mat);
    scene.add_node(
        meshes.cuboid,
        xf * Mat4::translation(Vec3::new(0.0, 0.045, 0.0))
            * Mat4::scale(Vec3::new(0.012, 0.068, 0.010)),
        bit_mat,
    );
    scene.add_node(
        meshes.cuboid,
        xf * Mat4::translation(Vec3::new(0.016, 0.062, 0.0))
            * Mat4::scale(Vec3::new(0.024, 0.028, 0.008)),
        bow_mat,
    );
}

impl ClockworkBench {
    /// Places every moving clockwork mesh into `scene` at its current physics
    /// coordinates.
    #[inline(never)]
    pub fn place(&self, scene: &mut Scene) {
        let brass = catalog_material("brass", Finish::Polished, 0.0, 41).with_roughness(0.24);
        let copper = catalog_material("copper", Finish::Polished, 0.0, 42).with_roughness(0.28);
        let steel = catalog_material("steel", Finish::Raw, 0.0, 43).with_roughness(0.32);
        let iron = catalog_material("cast-iron", Finish::Raw, 0.0, 44).with_roughness(0.45);
        let red = catalog_material("lacquer", Finish::Raw, 0.0, 45)
            .with_tint([0.88, 0.16, 0.10])
            .with_roughness(0.32);
        let cord = catalog_material("linen", Finish::Raw, 0.0, 46).with_roughness(0.8);

        self.place_gears(scene, brass, copper, red);
        self.place_ratchet(scene, steel, copper, brass, red, cord);
        self.place_lock(scene, brass, copper, steel, iron, red);
        self.place_clock(scene, brass, steel, red);
    }

    #[inline(never)]
    fn place_gears(&self, scene: &mut Scene, brass: Material, copper: Material, red: Material) {
        let gc = &self.gear_world.couplings[self.gear_coupling.index()];
        let d_ang = gc.coordinate(self.gear_driver).unwrap_or(0.0);
        let f_ang = gc.coordinate(self.gear_follower).unwrap_or(0.0);
        let d_pos = Vec3::new(-0.88, BENCH_TOP_Y + 0.25, BENCH_Z + 0.02);
        let f_pos = Vec3::new(-0.88 + 0.215, BENCH_TOP_Y + 0.25, BENCH_Z + 0.02);

        let d_xf = Mat4::translation(d_pos) * Mat4::rotation(Quat::from_axis_angle(Vec3::Z, d_ang));
        scene.add_node(self.meshes.gear_21, d_xf, brass);
        add_local_box(
            scene,
            self.meshes.cuboid,
            d_xf,
            Vec3::new(0.055, 0.0, 0.024),
            Vec3::new(0.11, 0.022, 0.012),
            copper,
        );
        add_local_box(
            scene,
            self.meshes.cuboid,
            d_xf,
            Vec3::new(0.105, 0.0, 0.048),
            Vec3::new(0.024, 0.024, 0.048),
            red,
        );

        let f_xf = Mat4::translation(f_pos) * Mat4::rotation(Quat::from_axis_angle(Vec3::Z, f_ang));
        scene.add_node(self.meshes.gear_9, f_xf, copper);
        add_local_box(
            scene,
            self.meshes.cuboid,
            f_xf,
            Vec3::new(0.032, 0.0, 0.022),
            Vec3::new(0.068, 0.016, 0.010),
            red,
        );
    }

    #[inline(never)]
    fn place_ratchet(
        &self,
        scene: &mut Scene,
        steel: Material,
        copper: Material,
        brass: Material,
        red: Material,
        cord: Material,
    ) {
        let rc = &self.ratchet_world.couplings[self.ratchet_coupling.index()];
        let w_ang = rc.coordinate(self.ratchet_wheel).unwrap_or(0.0);
        let centre = Vec3::new(-0.18, BENCH_TOP_Y + 0.25, BENCH_Z + 0.02);
        let w_xf =
            Mat4::translation(centre) * Mat4::rotation(Quat::from_axis_angle(Vec3::Z, w_ang));
        scene.add_node(self.meshes.ratchet_20, w_xf, steel);
        add_local_box(
            scene,
            self.meshes.cuboid,
            w_xf,
            Vec3::new(0.055, 0.0, 0.020),
            Vec3::new(0.105, 0.016, 0.010),
            brass,
        );

        let pawl_pivot = centre + Vec3::new(0.11, 0.175, 0.014);
        let pawl_ang = if self.ratchet_pawl_engaged {
            -0.42
        } else {
            0.44
        };
        let pawl_xf = Mat4::translation(pawl_pivot)
            * Mat4::rotation(Quat::from_axis_angle(Vec3::Z, pawl_ang));
        add_local_box(
            scene,
            self.meshes.cuboid,
            pawl_xf,
            Vec3::new(-0.070, 0.0, 0.0),
            Vec3::new(0.145, 0.028, 0.024),
            if self.ratchet_pawl_engaged {
                copper
            } else {
                red
            },
        );

        let drop = (0.14 - (w_ang / TAU).clamp(-0.5, 1.5) * 0.07).clamp(0.04, 0.19);
        let rope_top = centre + Vec3::new(-0.115, 0.0, -0.01);
        add_part(
            scene,
            self.meshes.cuboid,
            rope_top - Vec3::new(0.0, drop * 0.5, 0.0),
            0.0,
            Vec3::new(0.008, drop, 0.008),
            cord,
        );
        add_part(
            scene,
            self.meshes.cuboid,
            rope_top - Vec3::new(0.0, drop + 0.03, 0.0),
            0.0,
            Vec3::new(0.042, 0.056, 0.042),
            brass,
        );
    }

    #[inline(never)]
    fn place_lock(
        &self,
        scene: &mut Scene,
        brass: Material,
        copper: Material,
        steel: Material,
        iron: Material,
        red: Material,
    ) {
        let base = Vec3::new(0.44, BENCH_TOP_Y + 0.18, BENCH_Z + 0.01);
        let lifts = self.lock.lever_lifts(&self.lock_world);
        let bolt_m = self.lock.bolt_travel(&self.lock_world);
        let key_ang = self.lock.key_angle(&self.lock_world);
        let thrown = self.lock.bolt_thrown(&self.lock_world);
        let (blocked_lever, _) = self.blocking_lever(thrown);

        for (i, &lift) in lifts.iter().enumerate() {
            let z_off = -0.032 + (i as f64) * 0.018;
            let mat = if blocked_lever == i + 1 {
                red
            } else if i % 2 == 0 {
                brass
            } else {
                copper
            };
            add_part(
                scene,
                self.meshes.cuboid,
                base + Vec3::new(0.02, -0.02 + lift * 14.0, z_off),
                0.0,
                Vec3::new(0.22, 0.024, 0.010),
                mat,
            );
        }

        let bolt_pos = base + Vec3::new(-0.08 - bolt_m * 8.5, 0.055, 0.01);
        add_part(
            scene,
            self.meshes.cuboid,
            bolt_pos,
            0.0,
            Vec3::new(0.22, 0.042, 0.032),
            steel,
        );
        add_part(
            scene,
            self.meshes.cuboid,
            bolt_pos + Vec3::new(0.085, 0.0, 0.036),
            0.0,
            Vec3::new(0.022, 0.022, 0.045),
            if thrown { brass } else { red },
        );

        let key_at = base + Vec3::new(0.01, -0.075, 0.085);
        let key_xf =
            Mat4::translation(key_at) * Mat4::rotation(Quat::from_axis_angle(Vec3::Z, key_ang));
        let (active_mat, spare_mat) = match self.lock_key {
            LockKey::Wrong => (red, brass),
            LockKey::Right | LockKey::None => (brass, red),
        };
        place_key(scene, &self.meshes, key_xf, active_mat, iron);

        let spare_xf = Mat4::translation(Vec3::new(0.44, BENCH_TOP_Y + 0.02, BENCH_Z + 0.18))
            * Mat4::rotation(Quat::from_axis_angle(Vec3::X, FRAC_PI_2));
        place_key(scene, &self.meshes, spare_xf, spare_mat, iron);
    }

    #[inline(never)]
    fn place_clock(&self, scene: &mut Scene, brass: Material, steel: Material, red: Material) {
        let pivot = Vec3::new(1.08, BENCH_TOP_Y + 1.07, BENCH_Z - 0.01);
        let wheel_at = pivot + Vec3::new(0.0, -0.17, 0.03);
        let w_ang = self.clock_world.joint_coordinate(self.clock.wheel);
        let phi = self.clock.swing(&self.clock_world);
        let len = seconds_pendulum_length(G);

        let w_xf =
            Mat4::translation(wheel_at) * Mat4::rotation(Quat::from_axis_angle(Vec3::Z, w_ang));
        scene.add_node(self.meshes.escape_30, w_xf, brass);
        add_local_box(
            scene,
            self.meshes.cuboid,
            w_xf,
            Vec3::new(0.0, 0.048, 0.016),
            Vec3::new(0.010, 0.095, 0.008),
            red,
        );

        let anc_xf = Mat4::translation(pivot + Vec3::new(0.0, 0.0, 0.035))
            * Mat4::rotation(Quat::from_axis_angle(Vec3::Z, phi * 2.4));
        for side in [-1.0, 1.0] {
            let arm_xf = anc_xf * Mat4::rotation(Quat::from_axis_angle(Vec3::Z, side * 0.58));
            add_local_box(
                scene,
                self.meshes.cuboid,
                arm_xf,
                Vec3::new(side * 0.045, -0.048, 0.0),
                Vec3::new(0.016, 0.095, 0.014),
                steel,
            );
        }

        let pend_xf =
            Mat4::translation(pivot) * Mat4::rotation(Quat::from_axis_angle(Vec3::Z, phi));
        add_local_box(
            scene,
            self.meshes.cuboid,
            pend_xf,
            Vec3::new(0.0, -len * 0.5, 0.0),
            Vec3::new(0.012, len, 0.010),
            steel,
        );
        scene.add_node(
            self.meshes.bob,
            pend_xf * Mat4::translation(Vec3::new(0.0, -len, 0.0)),
            brass,
        );
    }
}
