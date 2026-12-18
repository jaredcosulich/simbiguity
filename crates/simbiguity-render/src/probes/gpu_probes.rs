//! GPU triangle-traced irradiance probe parameters and geometry mode selection.

use crate::probes::gi_scene::GiScene;
use crate::probes::Probes;
use crate::scene::Scene;

/// Geometry representation used when tracing irradiance probe rays.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GiGeometryMode {
    /// Axis-aligned box proxies per opaque PBR node (fast CPU fallback for WebGL2).
    Boxes,
    /// Exact world-space mesh triangles (GPU compute probes and high-accuracy tracing).
    Triangles,
}

/// Packed uniform parameters describing an irradiance probe grid for GPU
/// compute probe tracing (`restir_gi.wgsl::probe_trace`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GpuProbeGridParams {
    /// Grid origin `(x, y, z)` and surface normal bias `w` (metres).
    pub origin_bias: [f32; 4],
    /// Grid spacing `(dx, dy, dz)` and atlas tile columns `w`.
    pub spacing_cols: [f32; 4],
    /// Grid probe counts `(nx, ny, nz)` and active flag `w` (`1.0` when active).
    pub counts_active: [f32; 4],
    /// `(hysteresis, max_distance, rays_per_probe, frame_index)`.
    pub config: [f32; 4],
}

impl GpuProbeGridParams {
    /// Packs probe grid geometry and update settings from `probes` for GPU dispatch.
    pub fn from_probes(probes: &Probes, frame_index: u32) -> Self {
        let u = probes.uniforms();
        Self {
            origin_bias: u[0],
            spacing_cols: u[1],
            counts_active: u[2],
            config: [
                probes.settings.hysteresis as f32,
                probes.settings.max_distance as f32,
                probes.settings.rays_per_probe.max(1) as f32,
                frame_index as f32,
            ],
        }
    }

    /// Flattens the 4 uniform vectors into 16 contiguous `f32` scalars.
    pub fn as_f32_array(&self) -> [f32; 16] {
        let mut out = [0.0f32; 16];
        out[0..4].copy_from_slice(&self.origin_bias);
        out[4..8].copy_from_slice(&self.spacing_cols);
        out[8..12].copy_from_slice(&self.counts_active);
        out[12..16].copy_from_slice(&self.config);
        out
    }
}

impl GiScene {
    /// Builds a [`GiScene`] using the requested [`GiGeometryMode`]: exact
    /// triangles for GPU/high-accuracy probe tracing, or box proxies only for
    /// lightweight WebGL2 CPU probe updates.
    pub fn from_scene_with_mode(scene: &Scene, mode: GiGeometryMode) -> GiScene {
        match mode {
            GiGeometryMode::Boxes => Self::build_from_scene(scene, false, false),
            GiGeometryMode::Triangles => Self::build_from_scene(scene, false, true),
        }
    }

    /// Box-proxy-only [`GiScene`] for lightweight WebGL2 CPU probe tracing
    /// (keeps only per-node bounding boxes, omitting mesh triangle expansion).
    pub fn from_scene_boxes(scene: &Scene) -> GiScene {
        Self::build_from_scene(scene, false, false)
    }

    /// Whether this [`GiScene`] traces probe rays against real mesh triangles
    /// (`true`) rather than axis-aligned box proxies (`false`).
    pub fn uses_triangles(&self) -> bool {
        !self.triangles.is_empty()
    }

    /// Number of exact mesh triangles stored for ray tracing (`0` in box-proxy mode).
    pub fn triangle_count(&self) -> usize {
        self.triangles.len()
    }
}

#[cfg(test)]
mod tests {
    use simbiguity_geometry::Aabb;
    use simbiguity_math::{Mat4, Vec3};

    use super::*;
    use crate::mesh::Mesh;
    use crate::probes::{ProbeGrid, ProbeSettings};
    use crate::scene::{Material, Scene};

    /// GiGeometryMode::Boxes builds box proxies only with zero triangles while
    /// GiGeometryMode::Triangles preserves exact mesh triangles.
    #[test]
    fn gi_scene_geometry_modes_separate_boxes_from_triangles() {
        let mut scene = Scene::new();
        let sphere = scene.add_mesh(Mesh::sphere(0.5, 8, 12));
        scene.add_node(
            sphere,
            Mat4::translation(Vec3::new(0.0, 1.0, 0.0)),
            Material::pbr([0.7, 0.3, 0.2], 0.8, 0.0),
        );

        let boxes_only = GiScene::from_scene_boxes(&scene);
        let via_mode_boxes = GiScene::from_scene_with_mode(&scene, GiGeometryMode::Boxes);
        let via_mode_tris = GiScene::from_scene_with_mode(&scene, GiGeometryMode::Triangles);

        assert_eq!(boxes_only, via_mode_boxes);
        assert!(!boxes_only.uses_triangles());
        assert_eq!(boxes_only.triangle_count(), 0);
        assert_eq!(boxes_only.boxes.len(), 1);

        assert!(via_mode_tris.uses_triangles());
        assert!(via_mode_tris.triangle_count() > 20);
    }

    /// GpuProbeGridParams mirrors Probes::uniforms and packs 16 contiguous f32
    /// scalars with hysteresis, max_distance, rays_per_probe, and frame index.
    #[test]
    fn gpu_probe_grid_params_packs_uniforms_and_settings() {
        let grid = ProbeGrid::in_cell(
            &Aabb {
                min: Vec3::new(0.0, 0.0, -4.0),
                max: Vec3::new(4.0, 3.0, 0.0),
            },
            1.5,
        );
        let settings = ProbeSettings {
            rays_per_probe: 64,
            hysteresis: 0.85,
            max_distance: 12.0,
            normal_bias: 0.15,
            ..ProbeSettings::default()
        };
        let probes = Probes::new(grid, settings);
        let params = GpuProbeGridParams::from_probes(&probes, 7);
        let raw = params.as_f32_array();
        let u = probes.uniforms();
        assert_eq!(&raw[0..4], &u[0]);
        assert_eq!(&raw[4..8], &u[1]);
        assert_eq!(&raw[8..12], &u[2]);
        assert!((raw[12] - 0.85).abs() < 1e-6);
        assert!((raw[13] - 12.0).abs() < 1e-6);
        assert!((raw[14] - 64.0).abs() < 1e-6);
        assert!((raw[15] - 7.0).abs() < 1e-6);
    }
}
