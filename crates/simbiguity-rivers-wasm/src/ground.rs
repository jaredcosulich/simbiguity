//! Layered outdoor terrain heightfield and physical canyon lighting for
//! [`crate::scene::RiversView`].

use simbiguity_core::Simulation;
use simbiguity_math::float::{clamp_f64, cos, sin, sqrt};
use simbiguity_math::Vec3;
use simbiguity_render::{
    apply_outdoor_atmosphere, eval_ground_layers, GroundFieldSample, GroundLayerWeights,
    Heightfield, LightSource, Scene,
};
use simbiguity_sky::atmosphere::{aerosol_depth, rayleigh_depth, sunlight, WAVELENGTHS};

use crate::geometry::RenderScale;
use crate::scenes::RiverScene;

pub(crate) struct RiversGroundHeightfield<'a> {
    pub sim: &'a RiverScene,
    pub max_submerged: &'a [f64],
    pub scale: RenderScale,
}

impl RiversGroundHeightfield<'_> {
    fn bilerp(field: &[f64], w: usize, h: usize, u: f64, v: f64) -> f64 {
        let gx = clamp_f64(u * (w - 1) as f64, 0.0, (w - 1) as f64);
        let gz = clamp_f64(v * (h - 1) as f64, 0.0, (h - 1) as f64);
        let x0 = (gx as usize).min(w - 1);
        let z0 = (gz as usize).min(h - 1);
        let x1 = (x0 + 1).min(w - 1);
        let z1 = (z0 + 1).min(h - 1);
        let tx = gx - x0 as f64;
        let tz = gz - z0 as f64;
        let a = field[z0 * w + x0];
        let b = field[z0 * w + x1];
        let c = field[z1 * w + x0];
        let d = field[z1 * w + x1];
        (a + (b - a) * tx) * (1.0 - tz) + (c + (d - c) * tx) * tz
    }

    fn sample_state(&self, rx: f64, rz: f64) -> (f64, f32, f32, bool) {
        let st = self.sim.field.state();
        let w = st.width();
        let h = st.height();
        let dx = st.cell_size();
        let span_x = (w.saturating_sub(1).max(1) as f64) * dx;
        let span_z = (h.saturating_sub(1).max(1) as f64) * dx;
        let wx = rx / self.scale.horiz_scale + self.scale.half_x;
        let wz = rz / self.scale.horiz_scale + self.scale.half_z;
        let inside = (0.0..=span_x).contains(&wx) && (0.0..=span_z).contains(&wz);
        let u = clamp_f64(wx / span_x, 0.0, 1.0);
        let v = clamp_f64(wz / span_z, 0.0, 1.0);
        let bed = Self::bilerp(st.bed(), w, h, u, v);
        let base_y = (bed - self.scale.base_y) * self.scale.vert_scale;
        if !inside {
            let cx = clamp_f64(wx, 0.0, span_x);
            let cz = clamp_f64(wz, 0.0, span_z);
            let ox = (wx - cx) * self.scale.horiz_scale;
            let oz = (wz - cz) * self.scale.horiz_scale;
            let dist = sqrt(ox * ox + oz * oz);
            let fade = clamp_f64(dist / 5.0, 0.0, 1.0);
            let hills =
                (1.4 * sin(rx * 0.068 + rz * 0.052) + 0.9 * cos(rx * 0.12 - rz * 0.088)) * fade;
            return ((base_y + hills).clamp(-2.0, 14.0), 0.0, 0.0, false);
        }
        let wet = Self::bilerp(self.max_submerged, w, h, u, v) as f32;
        let depth = Self::bilerp(st.depth(), w, h, u, v);
        let flow = clamp_f64(depth / 0.85, 0.0, 1.0) as f32;
        (base_y, wet, flow, true)
    }
}

impl Heightfield for RiversGroundHeightfield<'_> {
    fn height_at(&self, x: f64, z: f64) -> f64 {
        self.sample_state(x, z).0
    }

    fn ground_layers_at(&self, x: f64, z: f64, spacing: f64) -> Option<GroundLayerWeights> {
        let s = spacing.max(0.05);
        let (y, wet, flow, _inside) = self.sample_state(x, z);
        let hx = (self.height_at(x + s, z) - self.height_at(x - s, z)) / (2.0 * s);
        let hz = (self.height_at(x, z + s) - self.height_at(x, z - s)) / (2.0 * s);
        let n = Vec3::new(-hx, 1.0, -hz).normalize().unwrap_or(Vec3::Y);
        let slope = sqrt((1.0 - n.y * n.y).max(0.0)) as f32;
        Some(eval_ground_layers(&GroundFieldSample {
            elevation: (y as f32) * 32.0 + 35.0,
            slope: (slope * 1.35).clamp(0.0, 1.0),
            moisture: (0.42 + 0.45 * wet).clamp(0.0, 1.0),
            wetness: wet,
            flow: flow.max(wet * 0.72),
            sediment: (0.28 + 0.62 * wet).clamp(0.0, 1.0),
            ..GroundFieldSample::default()
        }))
    }
}

/// Applies physical canyon sunlight (`simbiguity-sky`), Rayleigh/aerosol sky
/// dome and distance haze (`Atmosphere`), sky fill, and outdoor `SkyIbl` for
/// Fresnel water reflections to `scene`.
pub fn apply_valley_lighting(scene: &mut Scene) {
    let turb = 2.2;
    let sun_dir_raw = Vec3::new(-0.48, 0.62, 0.62);
    let len = sqrt(
        sun_dir_raw.x * sun_dir_raw.x
            + sun_dir_raw.y * sun_dir_raw.y
            + sun_dir_raw.z * sun_dir_raw.z,
    );
    let sun_dir = Vec3::new(
        sun_dir_raw.x / len,
        sun_dir_raw.y / len,
        sun_dir_raw.z / len,
    );
    let elevation_deg = sun_dir.y.asin().to_degrees();
    let sun = sunlight(elevation_deg, turb).ok();
    let (sun_color, sun_lux) = match sun {
        Some(s) => (
            [s.color[0] as f32, s.color[1] as f32, s.color[2] as f32],
            clamp_f64(s.lux, 36_000.0, 74_000.0),
        ),
        None => ([1.0, 0.95, 0.88], 52_000.0),
    };
    let sky_lux = 7_400.0;
    let sky_color = [0.28f32, 0.56, 0.95];
    let tau_r = [
        rayleigh_depth(WAVELENGTHS[0]),
        rayleigh_depth(WAVELENGTHS[1]),
        rayleigh_depth(WAVELENGTHS[2]),
    ];
    let tau_a = [
        aerosol_depth(WAVELENGTHS[0], turb),
        aerosol_depth(WAVELENGTHS[1], turb),
        aerosol_depth(WAVELENGTHS[2], turb),
    ];

    apply_outdoor_atmosphere(
        scene, sun_dir, sun_lux, sun_color, sky_lux, sky_color, tau_r, tau_a, turb, 13.65, 1,
    );

    // Cool sky bounce from opposite azimuth so canyon shadows remain legible.
    let fill_raw = Vec3::new(0.55, 0.45, -0.70);
    let flen = sqrt(fill_raw.x * fill_raw.x + fill_raw.y * fill_raw.y + fill_raw.z * fill_raw.z);
    scene.lights.push(LightSource::Sun {
        direction: Vec3::new(fill_raw.x / flen, fill_raw.y / flen, fill_raw.z / flen),
        color: [0.68, 0.83, 1.0],
        lux: 10_500.0,
    });
}
