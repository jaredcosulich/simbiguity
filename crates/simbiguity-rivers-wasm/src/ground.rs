//! Layered outdoor terrain heightfield and physical canyon lighting for
//! [`crate::scene::RiversView`].

use alloc::vec::Vec;

use simbiguity_core::Simulation;
use simbiguity_math::float::{clamp_f64, cos, sin, sqrt};
use simbiguity_math::Vec3;
use simbiguity_render::{
    apply_outdoor_atmosphere, eval_ground_layers, Clipmap, GroundFieldSample, GroundLayerWeights,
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

#[inline(never)]
fn eval_river_ground_layers(elevation: f32, slope: f32, wet: f32, flow: f32) -> GroundLayerWeights {
    eval_ground_layers(&GroundFieldSample {
        elevation,
        slope,
        moisture: (0.42 + 0.45 * wet).clamp(0.0, 1.0),
        wetness: wet,
        flow: flow.max(wet * 0.72),
        sediment: (0.28 + 0.62 * wet).clamp(0.0, 1.0),
        ..GroundFieldSample::default()
    })
}

impl RiversGroundHeightfield<'_> {
    #[inline(never)]
    fn bed_slope_at(&self, rx: f64, rz: f64, spacing: f64) -> f32 {
        let s = spacing.max(0.05);
        let hx = (self.height_at(rx + s, rz) - self.height_at(rx - s, rz)) / (2.0 * s);
        let hz = (self.height_at(rx, rz + s) - self.height_at(rx, rz - s)) / (2.0 * s);
        let n = Vec3::new(-hx, 1.0, -hz).normalize().unwrap_or(Vec3::Y);
        let slope = sqrt((1.0 - n.y * n.y).max(0.0)) as f32;
        (slope * 1.35).clamp(0.0, 1.0)
    }

    #[inline]
    pub(crate) fn bilerp(field: &[f64], w: usize, h: usize, u: f64, v: f64) -> f64 {
        crate::textures::sample_bilinear(field, w, h, u, v)
    }

    #[inline(never)]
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
        let (y, wet, flow, _inside) = self.sample_state(x, z);
        let elevation = (y as f32) * 32.0 + 35.0;
        let slope = self.bed_slope_at(x, z, spacing);
        Some(eval_river_ground_layers(elevation, slope, wet, flow))
    }
}

/// Cached bed-dependent elevation, slope, and last-evaluated wetness/flow for
/// one toroidal clipmap slot so live ticks update only inside-domain layer
/// weights whose inputs actually changed, with zero bed heightfield queries.
#[derive(Debug, Clone, Copy, Default)]
struct CachedClipmapSlot {
    inside: bool,
    u: f64,
    v: f64,
    elevation: f32,
    slope: f32,
    prev_wet_bits: u32,
    prev_flow_bits: u32,
}

/// Per-level toroidal cache of bed elevation and finite-difference slope for
/// `RiversView`'s static-camera clipmap.
pub(crate) struct ClipmapBedCache {
    plane: usize,
    min_rx: f64,
    max_rx: f64,
    min_rz: f64,
    max_rz: f64,
    slots: Vec<CachedClipmapSlot>,
}

impl ClipmapBedCache {
    /// Creates an empty cache ready to be populated by [`Self::rebuild`].
    pub(crate) fn new() -> Self {
        Self {
            plane: 0,
            min_rx: 0.0,
            max_rx: 0.0,
            min_rz: 0.0,
            max_rz: 0.0,
            slots: Vec::new(),
        }
    }

    /// Rebuilds the cached bed elevation, slope, and initial `(wet, flow)`
    /// snapshots for every clipmap slot after a full clipmap height rebuild.
    #[cold]
    #[inline(never)]
    pub(crate) fn rebuild(&mut self, clipmap: &Clipmap, hf: &RiversGroundHeightfield<'_>) {
        let tile = clipmap.config.tile_size();
        let plane = tile * tile;
        let total = clipmap.levels.len() * plane;
        self.plane = plane;
        self.slots.resize(total, CachedClipmapSlot::default());

        let st = hf.sim.field.state();
        let w = st.width();
        let h = st.height();
        let dx = st.cell_size();
        let span_x = (w.saturating_sub(1).max(1) as f64) * dx;
        let span_z = (h.saturating_sub(1).max(1) as f64) * dx;
        self.min_rx = -hf.scale.half_x * hf.scale.horiz_scale;
        self.max_rx = (span_x - hf.scale.half_x) * hf.scale.horiz_scale;
        self.min_rz = -hf.scale.half_z * hf.scale.horiz_scale;
        self.max_rz = (span_z - hf.scale.half_z) * hf.scale.horiz_scale;

        let half = (clipmap.config.validated_grid_size() / 2) as i64;
        let t = tile as i64;

        for (l, lv) in clipmap.levels.iter().enumerate() {
            let min_gx = lv.origin_gx - half - 1;
            let min_gz = lv.origin_gz - half - 1;
            let s = lv.spacing.max(0.05);
            let base_off = l * plane;
            for gz in min_gz..min_gz + t {
                let tz = gz.rem_euclid(t) as usize;
                let rz = gz as f64 * lv.spacing;
                let wz = rz / hf.scale.horiz_scale + hf.scale.half_z;
                let inside_z = (0.0..=span_z).contains(&wz);
                let v = clamp_f64(wz / span_z, 0.0, 1.0);
                for gx in min_gx..min_gx + t {
                    let tx = gx.rem_euclid(t) as usize;
                    let slot = tz * tile + tx;
                    let rx = gx as f64 * lv.spacing;
                    let wx = rx / hf.scale.horiz_scale + hf.scale.half_x;
                    if !(inside_z && (0.0..=span_x).contains(&wx)) {
                        self.slots[base_off + slot] = CachedClipmapSlot::default();
                        continue;
                    }
                    let u = clamp_f64(wx / span_x, 0.0, 1.0);
                    let (y, wet, flow, _) = hf.sample_state(rx, rz);
                    let slope = hf.bed_slope_at(rx, rz, s);
                    self.slots[base_off + slot] = CachedClipmapSlot {
                        inside: true,
                        u,
                        v,
                        elevation: (y as f32) * 32.0 + 35.0,
                        slope,
                        prev_wet_bits: wet.to_bits(),
                        prev_flow_bits: flow.to_bits(),
                    };
                }
            }
        }
    }

    /// Incrementally updates only the clipmap's layered splat/far-colour bands
    /// for inside-domain slots whose `(wet, flow)` changed since the previous
    /// update, returning `true` only if at least one packed atlas word changed.
    #[inline(never)]
    pub(crate) fn update_weights(
        &mut self,
        clipmap: &mut Clipmap,
        sim: &RiverScene,
        max_submerged: &[f64],
    ) -> bool {
        let st = sim.field.state();
        let w = st.width();
        let h = st.height();
        let depth = st.depth();
        let plane = self.plane;
        let slots = &mut self.slots;

        clipmap.update_layered_weights_region(
            self.min_rx,
            self.min_rz,
            self.max_rx,
            self.max_rz,
            |level, slot, _rx, _rz| {
                let entry = slots.get_mut(level * plane + slot)?;
                if !entry.inside {
                    return None;
                }
                let wet =
                    RiversGroundHeightfield::bilerp(max_submerged, w, h, entry.u, entry.v) as f32;
                let depth_val = RiversGroundHeightfield::bilerp(depth, w, h, entry.u, entry.v);
                let flow = clamp_f64(depth_val / 0.85, 0.0, 1.0) as f32;
                let wb = wet.to_bits();
                let fb = flow.to_bits();
                if wb == entry.prev_wet_bits && fb == entry.prev_flow_bits {
                    return None;
                }
                entry.prev_wet_bits = wb;
                entry.prev_flow_bits = fb;
                Some(eval_river_ground_layers(
                    entry.elevation,
                    entry.slope,
                    wet,
                    flow,
                ))
            },
        )
    }
}

/// Applies physical canyon sunlight (`simbiguity-sky`), Rayleigh/aerosol sky
/// dome and distance haze (`Atmosphere`), sky fill, and outdoor `SkyIbl` for
/// Fresnel water reflections to `scene`.
#[cold]
#[inline(never)]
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
