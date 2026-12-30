//! Volumetric billowing suspended powder-snow cloud mesh builder driven by
//! the engine's `powder_density` and `powder_height` fields.

use std::vec::Vec;

use simbiguity_avalanche::AvalancheField;
use simbiguity_core::Simulation;
use simbiguity_math::float::{clamp_f64, cos, sin, sqrt};
use simbiguity_math::Vec3;
use simbiguity_render::Mesh;

use crate::presets::{world_to_render, CELL_SIZE_M, GRID_N, HORIZ_SCALE, VERT_SCALE};

/// Appends one sculpted organic cumulus cloud lobe into `(vertices, surface, indices)`.
#[allow(clippy::too_many_arguments)]
fn push_cloud_lobe(
    vertices: &mut Vec<f32>,
    surface: &mut Vec<f32>,
    indices: &mut Vec<u32>,
    center: Vec3,
    rx: f64,
    ry: f64,
    rz: f64,
    seed: f64,
    opacity_u: f32,
) {
    let rings = 8usize;
    let segs = 12usize;
    let base = (vertices.len() / 6) as u32;
    let pi = core::f64::consts::PI;

    for r in 0..=rings {
        let theta = pi * (r as f64) / (rings as f64);
        let st = sin(theta);
        let ct = cos(theta);
        for s in 0..=segs {
            let phi = 2.0 * pi * (s as f64) / (segs as f64);
            let sp = sin(phi);
            let cp = cos(phi);
            // Multi-octave organic cauliflower billow displacement so lobes merge
            // into a turbulent billowing powder plume rather than smooth spheres.
            let b1 = 0.16 * sin(2.0 * phi + 1.5 * theta + seed) * st;
            let b2 = 0.10 * cos(3.0 * phi - 2.0 * theta + seed * 1.7) * st;
            let b3 = 0.06 * sin(5.0 * phi + 3.0 * theta - seed * 0.9) * st;
            let billow = 1.0 + b1 + b2 + b3;
            // Flatten underside slightly where the cloud hugs the dense avalanche head.
            let y_scale = if ct < 0.0 { 0.65 } else { 1.0 };
            let lx = st * cp * billow;
            let ly = ct * billow * y_scale;
            let lz = st * sp * billow;

            let p = Vec3::new(center.x + lx * rx, center.y + ly * ry, center.z + lz * rz);
            let n = Vec3::new(
                lx / rx.max(1e-4),
                (ly / ry.max(1e-4)) + 0.35,
                lz / rz.max(1e-4),
            )
            .normalize()
            .unwrap_or(Vec3::Y);
            let tang = Vec3::new(-sp, 0.0, cp).normalize().unwrap_or(Vec3::X);

            vertices.extend_from_slice(&[
                p.x as f32, p.y as f32, p.z as f32, n.x as f32, n.y as f32, n.z as f32,
            ]);
            // Bright sunlit upper canopy (`v -> 1`), soft alpine mist base (`v -> 0`).
            let v = clamp_f64(0.45 + 0.55 * ct, 0.05, 0.98) as f32;
            surface.extend_from_slice(&[
                opacity_u,
                v,
                tang.x as f32,
                tang.y as f32,
                tang.z as f32,
                1.0,
            ]);
        }
    }

    let stride = (segs + 1) as u32;
    for r in 0..rings {
        for s in 0..segs {
            let a = base + (r as u32) * stride + (s as u32);
            let b = a + 1;
            let c = a + stride;
            let d = c + 1;
            indices.extend_from_slice(&[a, b, c, b, d, c]);
        }
    }
}

/// Visits every qualifying 5×5 block peak powder cell `(best_ix, best_iz, idx,
/// best_rho, best_ch)` used both for powder-cloud mesh generation and its exact
/// change-detection fingerprint.
pub(crate) fn for_each_powder_peak(
    field: &AvalancheField,
    visit: &mut dyn FnMut(usize, usize, usize, f64, f64),
) {
    let st = field.state();
    let n = GRID_N;
    // Coarse organic cluster sampling (`step_by(5)`) with large overlapping radii
    // merges puffs into a continuous billowing snow-powder plume rather than dots.
    let stride = 5usize;
    for iz in (3..n - 3).step_by(stride) {
        for ix in (3..n - 3).step_by(stride) {
            // Take local 5x5 block peak density & height so no surge head is missed.
            let mut best_rho = 0.0_f64;
            let mut best_ch = 0.0_f64;
            let mut best_ix = ix;
            let mut best_iz = iz;
            for dz in 0..stride.min(n - iz) {
                for dx in 0..stride.min(n - ix) {
                    let k = (iz + dz) * n + (ix + dx);
                    if st.powder_density[k] > best_rho {
                        best_rho = st.powder_density[k];
                        best_ch = st.powder_height[k];
                        best_ix = ix + dx;
                        best_iz = iz + dz;
                    }
                }
            }
            if best_rho < 0.18 || best_ch < 8.0 {
                continue;
            }
            let idx = best_iz * n + best_ix;
            // Avoid obscuring placed deflection berms with low trailing mist.
            let berm_h = (st.bed[idx] - st.initial_bed[idx]).max(0.0);
            if berm_h > 3.0 && best_rho < 0.55 {
                continue;
            }
            visit(best_ix, best_iz, idx, best_rho, best_ch);
        }
    }
}

/// Rebuilds the 3D billowing suspended powder-snow cloud mesh in place, reusing
/// `mesh`'s existing vertex/surface/index allocations.
pub(crate) fn build_powder_cloud_mesh_into(field: &AvalancheField, mesh: &mut Mesh) {
    let st = field.state();
    mesh.vertices.clear();
    mesh.surface.clear();
    mesh.indices.clear();
    let vertices = &mut mesh.vertices;
    let surface = &mut mesh.surface;
    let indices = &mut mesh.indices;

    for_each_powder_peak(field, &mut |best_ix, best_iz, idx, best_rho, best_ch| {
        let wx = (best_ix as f64 + 0.5) * CELL_SIZE_M;
        let wz = (best_iz as f64 + 0.5) * CELL_SIZE_M;
        let seed = (best_ix as f64) * 0.73 + (best_iz as f64) * 1.19;
        let jx = 7.0 * sin(seed);
        let jz = 7.0 * cos(seed * 1.3);
        let base_y = st.bed[idx] + st.snowpack[idx] + st.depth[idx] * 1.6;
        let puff_h = clamp_f64(best_ch * 0.68, 9.0, 44.0);
        let center = world_to_render(Vec3::new(wx + jx, base_y + 0.36 * puff_h, wz + jz));

        let rad_xz = clamp_f64(24.0 + 0.55 * best_ch, 24.0, 48.0) * HORIZ_SCALE;
        let rad_y = clamp_f64(0.45 * puff_h, 9.0, 26.0) * VERT_SCALE;
        let opt_u = clamp_f64(sqrt(best_rho * 0.70), 0.25, 0.98) as f32;

        push_cloud_lobe(
            vertices,
            surface,
            indices,
            center,
            rad_xz * 1.08,
            rad_y,
            rad_xz * 0.94,
            seed,
            opt_u,
        );

        // Billowing sunlit crown turret over the energetic leading surge head.
        if best_rho > 0.42 && best_ch > 24.0 {
            let top_center = world_to_render(Vec3::new(
                wx - jx * 0.45,
                base_y + 0.72 * puff_h,
                wz + jz * 0.45,
            ));
            push_cloud_lobe(
                vertices,
                surface,
                indices,
                top_center,
                rad_xz * 0.74,
                rad_y * 0.78,
                rad_xz * 0.72,
                seed + 2.4,
                clamp_f64(opt_u as f64 + 0.14, 0.35, 0.99) as f32,
            );
        }
    });

    if vertices.is_empty() {
        for _ in 0..3 {
            vertices.extend_from_slice(&[0.0, -50.0, 0.0, 0.0, 1.0, 0.0]);
            surface.extend_from_slice(&[0.5, 0.5, 1.0, 0.0, 0.0, 1.0]);
        }
        indices.extend_from_slice(&[0, 1, 2]);
    }
}

/// Builds the 3D billowing suspended powder-snow cloud mesh driven by the
/// engine's `powder_density` and `powder_height` fields, using large merged
/// turbulent cumulus lobes concentrated over the surging powder plume.
pub(crate) fn build_powder_cloud_mesh(field: &AvalancheField) -> Mesh {
    let mut mesh = Mesh::default();
    build_powder_cloud_mesh_into(field, &mut mesh);
    mesh
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::presets::{build_preset_field, PresetKind};

    /// Verifies `for_each_powder_peak` finds active peaks on Dry snow and skips
    /// empty powder fields on Rock debris flows.
    #[test]
    fn for_each_powder_peak_visits_active_plume_and_skips_rock() {
        let (dry, _) = build_preset_field(PresetKind::Dry, 2.6, 8.0).expect("dry");
        let mut dry_peaks = 0usize;
        for_each_powder_peak(&dry, &mut |_, _, _, rho, ch| {
            assert!(rho >= 0.18 && ch >= 8.0);
            dry_peaks += 1;
        });
        assert!(dry_peaks > 0, "dry preset should emit powder peaks");

        let (rock, _) = build_preset_field(PresetKind::Rock, 3.0, 8.0).expect("rock");
        let mut rock_peaks = 0usize;
        for_each_powder_peak(&rock, &mut |_, _, _, _, _| rock_peaks += 1);
        assert_eq!(rock_peaks, 0, "rock preset should emit zero powder peaks");
    }

    /// Verifies `build_powder_cloud_mesh_into` reuses existing mesh buffer capacity
    /// and produces bit-identical geometry to `build_powder_cloud_mesh`.
    #[test]
    fn build_powder_cloud_mesh_into_reuses_buffers_and_matches_fresh_build() {
        let (dry, _) = build_preset_field(PresetKind::Dry, 2.6, 8.0).expect("dry");
        let fresh = build_powder_cloud_mesh(&dry);
        let mut reused = build_powder_cloud_mesh(&dry);
        let v_ptr = reused.vertices.as_ptr();
        let i_ptr = reused.indices.as_ptr();
        build_powder_cloud_mesh_into(&dry, &mut reused);

        assert_eq!(reused.vertices.as_ptr(), v_ptr);
        assert_eq!(reused.indices.as_ptr(), i_ptr);
        assert_eq!(reused.vertices, fresh.vertices);
        assert_eq!(reused.surface, fresh.surface);
        assert_eq!(reused.indices, fresh.indices);
    }
}
