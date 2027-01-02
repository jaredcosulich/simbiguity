//! Clipmap ground heightfield adapter for [`crate::GlacierView`].

use simbiguity_glaciers::Glacier;
use simbiguity_math::float::{abs, clamp_f64, cos, sin, sqrt};
use simbiguity_math::Vec3;
use simbiguity_render::{
    eval_ground_layers, GroundFieldSample, GroundLayerWeights, Heightfield as RenderHeightfield,
};

use crate::presets::{
    SceneKind, TerminusRecord, BASE_ELEV_M, GRID_N, HORIZ_SCALE, VERT_SCALE, WORLD_SPAN_M,
};

pub(crate) struct GlacierGroundHeightfield<'a> {
    pub(crate) glacier: &'a Glacier,
    pub(crate) initial_bed: &'a [f64],
    pub(crate) history: &'a [TerminusRecord],
    pub(crate) kind: SceneKind,
    pub(crate) hide_ice: bool,
    pub(crate) has_carving: bool,
}

/// Shared base sample at render position `(rx, rz)` before optional carved-bed lookup.
struct SurfaceSample {
    i00: usize,
    i10: usize,
    i01: usize,
    i11: usize,
    tx: f64,
    tz: f64,
    wx: f64,
    bed: f64,
    thick: f64,
    surf_m: f64,
    base_y: f64,
    inside: bool,
}

/// Procedural distant mountain-peak height offset outside the simulated valley domain.
#[inline]
fn outside_domain_peaks(rx: f64, rz: f64, wx: f64, wz: f64) -> f64 {
    let cx = clamp_f64(wx, 0.0, WORLD_SPAN_M);
    let cz = clamp_f64(wz, 0.0, WORLD_SPAN_M);
    let ox = (wx - cx) * HORIZ_SCALE;
    let oz = (wz - cz) * HORIZ_SCALE;
    let dist = sqrt(ox * ox + oz * oz);
    let fade = clamp_f64(dist / 6.0, 0.0, 1.0);
    (2.1 * sin(rx * 0.065 + rz * 0.052) + 1.4 * cos(rx * 0.11 - rz * 0.088)) * fade
}

impl GlacierGroundHeightfield<'_> {
    #[inline]
    fn bilinear_indices(u: f64, v: f64) -> (usize, usize, usize, usize, f64, f64) {
        let gx = clamp_f64(u * (GRID_N - 1) as f64, 0.0, (GRID_N - 1) as f64);
        let gz = clamp_f64(v * (GRID_N - 1) as f64, 0.0, (GRID_N - 1) as f64);
        let x0 = (gx as usize).min(GRID_N - 1);
        let z0 = (gz as usize).min(GRID_N - 1);
        let x1 = (x0 + 1).min(GRID_N - 1);
        let z1 = (z0 + 1).min(GRID_N - 1);
        let tx = gx - x0 as f64;
        let tz = gz - z0 as f64;
        (
            z0 * GRID_N + x0,
            z0 * GRID_N + x1,
            z1 * GRID_N + x0,
            z1 * GRID_N + x1,
            tx,
            tz,
        )
    }

    #[inline]
    fn sample_with_indices(
        field: &[f64],
        i00: usize,
        i10: usize,
        i01: usize,
        i11: usize,
        tx: f64,
        tz: f64,
    ) -> f64 {
        let a = field[i00];
        let b = field[i10];
        let c = field[i01];
        let d = field[i11];
        (a + (b - a) * tx) * (1.0 - tz) + (c + (d - c) * tx) * tz
    }

    #[inline]
    fn sample_base_surface(&self, rx: f64, rz: f64) -> (SurfaceSample, f64) {
        let half = 0.5 * WORLD_SPAN_M;
        let wx = rx / HORIZ_SCALE + half;
        let wz = rz / HORIZ_SCALE + half;
        let inside = (0.0..=WORLD_SPAN_M).contains(&wx) && (0.0..=WORLD_SPAN_M).contains(&wz);
        let u = clamp_f64(wx / WORLD_SPAN_M, 0.0, 1.0);
        let v = clamp_f64(wz / WORLD_SPAN_M, 0.0, 1.0);
        let (i00, i10, i01, i11, tx, tz) = Self::bilinear_indices(u, v);
        let bed = Self::sample_with_indices(self.glacier.bed(), i00, i10, i01, i11, tx, tz);
        let thick = if self.hide_ice || !inside {
            0.0
        } else {
            Self::sample_with_indices(self.glacier.thickness(), i00, i10, i01, i11, tx, tz)
        };
        let surf_m = bed + thick * 1.15;
        let base_y = (surf_m - BASE_ELEV_M) * VERT_SCALE;
        let sample = SurfaceSample {
            i00,
            i10,
            i01,
            i11,
            tx,
            tz,
            wx,
            bed,
            thick,
            surf_m,
            base_y,
            inside,
        };
        (sample, wz)
    }

    fn sample_height_only(&self, rx: f64, rz: f64) -> f64 {
        let (s, wz) = self.sample_base_surface(rx, rz);
        if !s.inside {
            let peaks = outside_domain_peaks(rx, rz, s.wx, wz);
            return (s.base_y + peaks).clamp(-1.5, 14.0);
        }
        s.base_y
    }

    fn sample_state(&self, rx: f64, rz: f64) -> (f64, f64, f64, f64, f64, bool) {
        let (s, wz) = self.sample_base_surface(rx, rz);
        if !s.inside {
            let peaks = outside_domain_peaks(rx, rz, s.wx, wz);
            let y = (s.base_y + peaks).clamp(-1.5, 14.0);
            return (y, s.bed + peaks / VERT_SCALE, 0.0, 0.0, s.wx, false);
        }
        let carved = if self.has_carving {
            let init_bed =
                Self::sample_with_indices(self.initial_bed, s.i00, s.i10, s.i01, s.i11, s.tx, s.tz);
            (init_bed - s.bed).max(0.0)
        } else {
            0.0
        };
        (s.base_y, s.surf_m, s.thick, carved, s.wx, true)
    }
}

impl RenderHeightfield for GlacierGroundHeightfield<'_> {
    fn height_at(&self, x: f64, z: f64) -> f64 {
        self.sample_height_only(x, z)
    }

    fn ground_layers_at(&self, x: f64, z: f64, spacing: f64) -> Option<GroundLayerWeights> {
        let s = spacing.max(0.05);
        let (_y, surf_m, thick, carved, wx, inside) = self.sample_state(x, z);
        let hx = (self.height_at(x + s, z) - self.height_at(x - s, z)) / (2.0 * s);
        let hz = (self.height_at(x, z + s) - self.height_at(x, z - s)) / (2.0 * s);
        let n = Vec3::new(-hx, 1.0, -hz).normalize().unwrap_or(Vec3::Y);
        let slope = sqrt((1.0 - n.y * n.y).max(0.0)) as f32;

        let ela = self.glacier.effective_ela();
        let firn = clamp_f64((surf_m - (ela - 90.0)) / 240.0, 0.0, 1.0) as f32;
        let alpine_elev = clamp_f64((surf_m - 1700.0) * 0.14, 20.0, 260.0) as f32;
        let high_snow = if thick < 0.5 && surf_m > ela + 180.0 {
            clamp_f64((surf_m - (ela + 180.0)) / 420.0, 0.0, 1.4) as f32
        } else {
            0.0
        };

        let mut custom_tint = None;
        if inside && thick < 1.2 {
            // Historical retreat moraine arcs in Retreat mode.
            if self.kind == SceneKind::Retreat && !self.history.is_empty() {
                let half = 0.5 * WORLD_SPAN_M;
                let wz = z / HORIZ_SCALE + half;
                for rec in self.history {
                    let dx_m = wx - rec.x_m;
                    let dz_m = wz - rec.z_m;
                    let dist = abs(dx_m + 0.00024 * dz_m * dz_m);
                    if dist < 110.0 && abs(dz_m) < 1250.0 {
                        let band = (1.0 - dist / 110.0) as f32;
                        custom_tint = Some(([0.46, 0.24, 0.11], band * 0.78));
                        break;
                    }
                }
            }
            // Scoured pale bedrock U-trough polish in Carve mode.
            if custom_tint.is_none() && carved > 4.0 {
                let polish = clamp_f64((carved - 4.0) / 55.0, 0.0, 1.0) as f32;
                custom_tint = Some(([0.44, 0.47, 0.52], polish * 0.65));
            }
        }

        Some(eval_ground_layers(&GroundFieldSample {
            elevation: alpine_elev,
            slope: (slope * 1.45).clamp(0.0, 1.0),
            moisture: if surf_m < 2150.0 { 0.48 } else { 0.24 },
            snow_depth_m: high_snow,
            ice_thickness_m: thick as f32,
            firn_fraction: firn,
            sediment: if surf_m < 2500.0 { 0.45 } else { 0.20 },
            custom_tint,
            ..GroundFieldSample::default()
        }))
    }
}
