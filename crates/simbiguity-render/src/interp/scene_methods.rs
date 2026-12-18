//! Inherent fixed-step interpolation methods on [`Node`] and [`Scene`].
//!
//! Kept alongside [`crate::interp::StepTransforms`] so `scene.rs` remains
//! focused on core scene data definitions while callers still use
//! `node.set_pose(...)` and `scene.interpolate(alpha)` directly.

use simbiguity_geometry::Transform;
use simbiguity_math::Mat4;

use crate::interp::StepTransforms;
use crate::scene::{Node, NodeId, Scene};

impl Node {
    /// Model → world transform for this node at interpolation fraction `alpha`
    /// (`0.0` = previous fixed step, `1.0` = current fixed step), or
    /// [`Self::transform`] when the node does not track fixed-step poses.
    pub fn interpolated_transform(&self, alpha: f64) -> Mat4 {
        self.step_transforms
            .map_or(self.transform, |st| st.interpolate(alpha))
    }

    /// Copies the current fixed-step transform into the previous step slot
    /// before advancing the simulation by one fixed step.
    pub fn begin_step(&mut self) {
        if let Some(st) = self.step_transforms.as_mut() {
            st.begin_step();
        }
    }

    /// Places this node at `pose` with no interpolation history or motion
    /// vector (use on spawn or teleport so the first frame does not streak).
    #[inline(never)]
    pub fn reset_pose(&mut self, pose: Transform) {
        self.transform = pose.to_mat4();
        self.prev_transform = None;
        self.step_transforms = Some(StepTransforms::from_pose(pose));
    }

    /// Updates this node's current fixed-step pose while preserving the
    /// previous step pose captured by [`Self::begin_step`]. Initializes both
    /// slots to `pose` on first call.
    #[inline(never)]
    pub fn set_pose(&mut self, pose: Transform) {
        match self.step_transforms.as_mut() {
            Some(st) => st.set_current_pose(pose),
            None => self.reset_pose(pose),
        }
    }

    /// Advances one fixed step to `next` (`previous = current`, `current = next`).
    #[inline(never)]
    pub fn advance_pose(&mut self, next: Transform) {
        match self.step_transforms.as_mut() {
            Some(st) => st.push_pose(next),
            None => self.reset_pose(next),
        }
    }

    /// Places this node at matrix `transform` with no interpolation history or
    /// motion vector (use on spawn or teleport).
    #[inline(never)]
    pub fn reset_step_transform(&mut self, transform: Mat4) {
        self.transform = transform;
        self.prev_transform = None;
        self.step_transforms = Some(StepTransforms::from_mat4(transform));
    }

    /// Updates this node's current fixed-step matrix while preserving the
    /// previous step matrix captured by [`Self::begin_step`]. Initializes both
    /// slots to `transform` on first call.
    #[inline(never)]
    pub fn set_step_transform(&mut self, transform: Mat4) {
        match self.step_transforms.as_mut() {
            Some(st) => st.set_current_mat4(transform),
            None => self.reset_step_transform(transform),
        }
    }

    /// Advances one fixed step to matrix `next` (`previous = current`, `current = next`).
    #[inline(never)]
    pub fn advance_step_transform(&mut self, next: Mat4) {
        match self.step_transforms.as_mut() {
            Some(st) => st.push_mat4(next),
            None => self.reset_step_transform(next),
        }
    }

    /// Evaluates the interpolated transform at `alpha`, stores the previously
    /// rendered [`Self::transform`] into [`Self::prev_transform`] for velocity
    /// reprojection (TAA and motion blur), and writes the new transform into
    /// [`Self::transform`]. Static nodes (`step_transforms == None`) are left
    /// untouched.
    pub fn apply_interpolation(&mut self, alpha: f64) {
        if let Some(st) = self.step_transforms {
            let prev_drawn = self.transform;
            self.transform = st.interpolate(alpha);
            self.prev_transform = Some(prev_drawn);
        }
    }
}

impl Scene {
    /// Snapshots every interpolated node's current fixed-step transform into
    /// its previous slot before running the next fixed simulation step.
    #[inline(never)]
    pub fn begin_step(&mut self) {
        for node in &mut self.nodes {
            node.begin_step();
        }
    }

    /// Interpolates every node carrying [`Node::step_transforms`] to `alpha`
    /// (`0.0` = previous fixed step, `1.0` = current fixed step), updating
    /// [`Node::transform`] in place and recording the previous rendered
    /// transform in [`Node::prev_transform`] for TAA and motion-blur velocity
    /// vectors. Static nodes are untouched.
    #[inline(never)]
    pub fn interpolate(&mut self, alpha: f64) {
        for node in &mut self.nodes {
            node.apply_interpolation(alpha);
        }
    }

    /// Resets node `id` to `pose` with no interpolation history or velocity.
    pub fn reset_node_pose(&mut self, id: NodeId, pose: Transform) {
        self.nodes[id.0].reset_pose(pose);
    }

    /// Updates node `id`'s current fixed-step pose (preserving its previous
    /// step pose from [`Scene::begin_step`]).
    pub fn set_node_pose(&mut self, id: NodeId, pose: Transform) {
        self.nodes[id.0].set_pose(pose);
    }

    /// Resets node `id` to matrix `transform` with no interpolation history or
    /// velocity.
    pub fn reset_node_transform(&mut self, id: NodeId, transform: Mat4) {
        self.nodes[id.0].reset_step_transform(transform);
    }

    /// Updates node `id`'s current fixed-step matrix (preserving its previous
    /// step matrix from [`Scene::begin_step`]).
    pub fn set_node_transform(&mut self, id: NodeId, transform: Mat4) {
        self.nodes[id.0].set_step_transform(transform);
    }
}

#[cfg(test)]
mod tests {
    use simbiguity_math::{Quat, Vec3};

    use super::*;
    use crate::mesh::Mesh;
    use crate::scene::Material;

    fn pose_at(x: f64) -> Transform {
        Transform {
            position: Vec3::new(x, 0.0, 0.0),
            rotation: Quat::IDENTITY,
            scale: Vec3::new(1.0, 1.0, 1.0),
        }
    }

    fn single_node_scene() -> (Scene, NodeId) {
        let mut scene = Scene::new();
        let mesh = scene.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0)));
        let id = scene.add_node(mesh, Mat4::IDENTITY, Material::lit([1.0; 3]));
        (scene, id)
    }

    /// Static nodes without `step_transforms` are unaffected by `begin_step`
    /// and `apply_interpolation`, and `interpolated_transform` returns their
    /// static `transform` unchanged.
    #[test]
    fn static_node_ignores_step_interpolation() {
        let (mut scene, id) = single_node_scene();
        let fixed = Mat4::translation(Vec3::new(5.0, 1.0, -2.0));
        scene.node_mut(id).transform = fixed;

        scene.node_mut(id).begin_step();
        scene.node_mut(id).apply_interpolation(0.5);
        assert_eq!(scene.node(id).transform, fixed);
        assert_eq!(scene.node(id).prev_transform, None);
        assert_eq!(scene.node(id).interpolated_transform(0.25), fixed);
    }

    /// `Node` pose methods (`reset_pose`, `set_pose`, `advance_pose`,
    /// `begin_step`, `interpolated_transform`, `apply_interpolation`) track
    /// sub-step poses and record the previously *rendered* transform into
    /// `prev_transform` across multiple display frames per fixed step.
    #[test]
    fn node_pose_methods_interpolate_and_track_rendered_velocity() {
        let (mut scene, id) = single_node_scene();
        let node = scene.node_mut(id);

        // First `set_pose` initializes both previous and current slots at rest.
        node.set_pose(pose_at(1.0));
        assert_eq!(node.prev_transform, None);
        assert_eq!(node.interpolated_transform(0.5).m[12], 1.0);

        // `begin_step` + `set_pose` records previous = 1.0, current = 3.0.
        node.begin_step();
        node.set_pose(pose_at(3.0));
        assert!((node.interpolated_transform(0.0).m[12] - 1.0).abs() < 1e-12);
        assert!((node.interpolated_transform(0.5).m[12] - 2.0).abs() < 1e-12);
        assert!((node.interpolated_transform(1.0).m[12] - 3.0).abs() < 1e-12);

        // Two sub-frames within the same step: frame 2's `prev_transform` is
        // frame 1's rendered alpha=0.25 pose (1.5), not the step start (1.0).
        node.apply_interpolation(0.25);
        assert!((node.transform.m[12] - 1.5).abs() < 1e-12);
        assert!((node.prev_transform.unwrap().m[12] - 1.0).abs() < 1e-12);

        node.apply_interpolation(0.75);
        assert!((node.transform.m[12] - 2.5).abs() < 1e-12);
        assert!((node.prev_transform.unwrap().m[12] - 1.5).abs() < 1e-12);

        // `advance_pose` shifts current (3.0) -> previous, sets current = 5.0.
        node.advance_pose(pose_at(5.0));
        assert!((node.interpolated_transform(0.5).m[12] - 4.0).abs() < 1e-12);

        // `reset_pose` teleports cleanly and clears velocity history.
        node.reset_pose(pose_at(10.0));
        assert_eq!(node.prev_transform, None);
        assert_eq!(node.transform.m[12], 10.0);
        assert_eq!(node.interpolated_transform(0.0).m[12], 10.0);
    }

    /// `Node` matrix methods (`reset_step_transform`, `set_step_transform`,
    /// `advance_step_transform`) initialize on first call, slerp rigid
    /// rotations, and clear velocity on reset.
    #[test]
    fn node_matrix_methods_track_and_reset_transforms() {
        let (mut scene, id) = single_node_scene();
        let node = scene.node_mut(id);

        let m0 = Mat4::translation(Vec3::new(0.0, 2.0, 0.0));
        let m1 = Mat4::translation(Vec3::new(4.0, 2.0, 0.0));
        let m2 = Mat4::translation(Vec3::new(8.0, 2.0, 0.0));

        node.advance_step_transform(m0);
        assert_eq!(node.transform, m0);
        assert_eq!(node.prev_transform, None);

        node.begin_step();
        node.set_step_transform(m1);
        node.apply_interpolation(0.5);
        assert!((node.transform.m[12] - 2.0).abs() < 1e-12);
        assert_eq!(node.prev_transform, Some(m0));

        node.advance_step_transform(m2);
        assert!((node.interpolated_transform(0.5).m[12] - 6.0).abs() < 1e-12);

        node.reset_step_transform(Mat4::IDENTITY);
        assert_eq!(node.transform, Mat4::IDENTITY);
        assert_eq!(node.prev_transform, None);
    }

    /// `Scene` batch helpers (`begin_step`, `interpolate`, `reset_node_pose`,
    /// `set_node_pose`, `reset_node_transform`, `set_node_transform`) advance
    /// and interpolate moving pose and matrix nodes while leaving static nodes
    /// untouched.
    #[test]
    fn scene_batch_interpolation_updates_only_tracked_nodes() {
        let mut scene = Scene::new();
        let mesh = scene.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0)));
        let static_id = scene.add_node(
            mesh,
            Mat4::translation(Vec3::new(0.0, 5.0, 0.0)),
            Material::lit([0.5; 3]),
        );
        let pose_id = scene.add_node(mesh, Mat4::IDENTITY, Material::lit([1.0; 3]));
        let mat_id = scene.add_node(mesh, Mat4::IDENTITY, Material::lit([0.8; 3]));

        scene.reset_node_pose(pose_id, pose_at(2.0));
        scene.reset_node_transform(mat_id, Mat4::translation(Vec3::new(0.0, 0.0, 10.0)));

        scene.begin_step();
        scene.set_node_pose(pose_id, pose_at(6.0));
        scene.set_node_transform(mat_id, Mat4::translation(Vec3::new(0.0, 0.0, 14.0)));

        scene.interpolate(0.25);
        assert_eq!(scene.node(static_id).prev_transform, None);
        assert_eq!(scene.node(static_id).transform.m[13], 5.0);
        assert!((scene.node(pose_id).transform.m[12] - 3.0).abs() < 1e-12);
        assert!((scene.node(pose_id).prev_transform.unwrap().m[12] - 2.0).abs() < 1e-12);
        assert!((scene.node(mat_id).transform.m[14] - 11.0).abs() < 1e-12);
        assert!((scene.node(mat_id).prev_transform.unwrap().m[14] - 10.0).abs() < 1e-12);

        scene.interpolate(0.75);
        assert_eq!(scene.node(static_id).prev_transform, None);
        assert!((scene.node(pose_id).transform.m[12] - 5.0).abs() < 1e-12);
        assert!((scene.node(pose_id).prev_transform.unwrap().m[12] - 3.0).abs() < 1e-12);
        assert!((scene.node(mat_id).transform.m[14] - 13.0).abs() < 1e-12);
        assert!((scene.node(mat_id).prev_transform.unwrap().m[14] - 11.0).abs() < 1e-12);
    }
}
