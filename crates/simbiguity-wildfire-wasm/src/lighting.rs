//! Golden-hour wildfire lighting, clustered dynamic fireline point lights, and
//! downwind volumetric smoke (`Medium::smoke` + `DensityVolume`) for
//! `simbiguity-wildfire-wasm`.

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_math::float::clamp_f64;
use simbiguity_math::Vec3;
use simbiguity_render::{DensityVolume, LightSource, Medium, Scene};
use simbiguity_wildfire::CellBurnState;

use crate::geometry::{world_to_render, HORIZ_SCALE, VERT_SCALE};
use crate::presets::{CELL_SIZE_M, GRID_H, GRID_W};
use crate::scenes::WildfireScene;

/// Maximum dynamic point lights spawned along the active burning perimeter.
pub const MAX_FIRELIGHTS: usize = 3;

/// Summary of an active burning cluster for firelight placement.
#[derive(Debug, Clone, Copy)]
pub struct FireCluster {
    /// Render-space position just above the burning front.
    pub position: Vec3,
    /// Luminous flux in lumens scaled by Byram fireline intensity.
    pub lumens: f64,
}

/// Clusters active [`CellBurnState::Burning`] cells into up to [`MAX_FIRELIGHTS`]
/// intensity-weighted point-light positions across the fire perimeter.
pub fn active_fire_clusters(ws: &WildfireScene) -> Vec<FireCluster> {
    let w = GRID_W;
    let h = GRID_H;
    let burns = ws.fire.burn_states();
    let intensity = ws.fire.intensity_map();
    let flames = ws.fire.flame_length_map();
    let heights = ws.fire.heights();

    // Bucket active cells across 3 longitudinal bands so wide fronts cast distributed firelight.
    let mut sum_w = [0.0_f64; MAX_FIRELIGHTS];
    let mut sx = [0.0_f64; MAX_FIRELIGHTS];
    let mut sy = [0.0_f64; MAX_FIRELIGHTS];
    let mut sz = [0.0_f64; MAX_FIRELIGHTS];
    let mut max_i = [0.0_f64; MAX_FIRELIGHTS];

    for iz in 0..h {
        let band = (iz * MAX_FIRELIGHTS / h).min(MAX_FIRELIGHTS - 1);
        for ix in 0..w {
            let idx = iz * w + ix;
            if burns[idx] != CellBurnState::Burning {
                continue;
            }
            let kw = intensity[idx].max(80.0);
            let wx = (ix as f64 + 0.5) * CELL_SIZE_M;
            let wz = (iz as f64 + 0.5) * CELL_SIZE_M;
            let wy = heights[idx] + flames[idx].max(1.0) * 2.2 + 4.0;
            sum_w[band] += kw;
            sx[band] += wx * kw;
            sy[band] += wy * kw;
            sz[band] += wz * kw;
            if kw > max_i[band] {
                max_i[band] = kw;
            }
        }
    }

    let mut clusters = Vec::with_capacity(MAX_FIRELIGHTS);
    for b in 0..MAX_FIRELIGHTS {
        if sum_w[b] > 0.0 {
            let pos = world_to_render(Vec3::new(
                sx[b] / sum_w[b],
                sy[b] / sum_w[b],
                sz[b] / sum_w[b],
            ));
            let intensity_factor = clamp_f64(max_i[b] / 1_500.0, 0.25, 2.5);
            let lumens = 55_000.0 * intensity_factor;
            clusters.push(FireCluster {
                position: pos,
                lumens,
            });
        }
    }
    clusters
}

/// Builds a downwind volumetric smoke plume [`Medium`] anchored over active
/// burning cells and advected by the mean midflame wind vector.
pub fn build_smoke_medium(ws: &WildfireScene, clusters: &[FireCluster]) -> Medium {
    if clusters.is_empty() {
        return Medium::default();
    }

    let mut cx = 0.0;
    let mut cy = 0.0;
    let mut cz = 0.0;
    for c in clusters {
        cx += c.position.x;
        cy += c.position.y;
        cz += c.position.z;
    }
    let inv = 1.0 / clusters.len() as f64;
    let center = Vec3::new(cx * inv, cy * inv, cz * inv);

    let wx = ws.fire.wind_x();
    let wz = ws.fire.wind_z();
    let mut mean_x = 0.0;
    let mut mean_z = 0.0;
    if !wx.is_empty() {
        for i in 0..wx.len() {
            mean_x += wx[i];
            mean_z += wz[i];
        }
        mean_x /= wx.len() as f64;
        mean_z /= wx.len() as f64;
    }

    // Advect smoke plume box downwind and upward from the active flame front.
    let drift_x = clamp_f64(mean_x * 18.0, -90.0, 90.0) * HORIZ_SCALE;
    let drift_z = clamp_f64(mean_z * 18.0, -90.0, 90.0) * HORIZ_SCALE;
    let plume_center = center + Vec3::new(drift_x * 0.55, 22.0 * VERT_SCALE, drift_z * 0.55);
    let half_x = (45.0 * HORIZ_SCALE) + drift_x.abs() * 0.55;
    let half_z = (40.0 * HORIZ_SCALE) + drift_z.abs() * 0.55;
    let half_y = 28.0 * VERT_SCALE;

    let mut med = Medium::smoke(0.018);
    med.density = 0.08;
    med.far = 48.0;
    med.volumes = vec![DensityVolume {
        min: Vec3::new(
            plume_center.x - half_x,
            (center.y - 0.3).max(0.0),
            plume_center.z - half_z,
        ),
        max: Vec3::new(
            plume_center.x + half_x,
            plume_center.y + half_y,
            plume_center.z + half_z,
        ),
        density: 1.35,
    }];
    med
}

/// Applies golden-hour mountain sunlight, warm dynamic firelight point lights
/// along the active perimeter, and the downwind volumetric smoke plume.
/// Returns the number of active firelight point lights added.
pub fn apply_wildfire_lighting(scene: &mut Scene, ws: &WildfireScene) -> usize {
    scene.lights.clear();
    // Golden-hour exposure: low warm sun illuminates ridges while HDR flames bloom brightly.
    scene.ev100 = 12.2;
    scene.ambient_lux = 1_800.0;
    scene.clear = [0.22, 0.24, 0.30, 1.0];

    // Golden-hour key sun raking across mountain ridges.
    scene.lights.push(LightSource::Sun {
        direction: Vec3::new(-0.72, 0.36, 0.59).normalize().unwrap_or(Vec3::Y),
        color: [1.0, 0.84, 0.64],
        lux: 14_000.0,
    });
    // Cool opposite sky fill so shadowed slopes and tree trunks stay readable.
    scene.lights.push(LightSource::Sun {
        direction: Vec3::new(0.55, 0.45, -0.70).normalize().unwrap_or(Vec3::Y),
        color: [0.64, 0.74, 0.94],
        lux: 3_600.0,
    });

    let clusters = active_fire_clusters(ws);
    for c in &clusters {
        scene.lights.push(LightSource::Point {
            position: c.position,
            color: [1.0, 0.48, 0.14],
            lumens: c.lumens,
            range: 14.0,
        });
    }

    scene.medium = build_smoke_medium(ws, &clusters);
    clusters.len()
}
