//! Growth-ring chronology, cross-dating, and wood-grain baking helpers for
//! [`crate::GardenView`].
//!
//! Connects [`simbiguity_plants::rings`] (climate-driven annual ring widths,
//! latewood fractions, standardisation and cross-dating) with
//! [`simbiguity_texture::wood`] (`wood_from_rings` and `end_grain_from_rings`)
//! inside the WASM bridge so neither engine depends on the other.

use std::string::String;
use std::vec::Vec;

use crate::hud::{push_kv_fixed, push_kv_u64};
use crate::view::GardenView;
use simbiguity_core::Rng;
use simbiguity_math::float;
use simbiguity_plants::{
    cross_date, latewood_fractions, ring_widths, standardise, PlantError, RingClimate, Species,
    SpeciesKind,
};
use simbiguity_plot::json::{push_fixed, push_u64};
use simbiguity_texture::wood::{
    end_grain_albedo_from_rings, wood_albedo_from_rings, Species as WoodSpecies, WoodParams,
};

/// Cached growth-ring simulation and most recently baked RGBA8 texture buffer.
pub(crate) struct TrunkState {
    pub species_kind: SpeciesKind,
    pub widths_mm: Vec<f64>,
    pub latewood: Vec<f64>,
    pub seed: u64,
    pub pixels: Vec<u8>,
}

impl TrunkState {
    pub fn new() -> TrunkState {
        TrunkState {
            species_kind: SpeciesKind::Oak,
            widths_mm: Vec::new(),
            latewood: Vec::new(),
            seed: 42,
            pixels: Vec::new(),
        }
    }

    /// Runs a deterministic century (or custom `years`) valley climate series,
    /// computes ring widths, latewood fractions, standardised indices, and
    /// cross-dates a shifted companion valley tree, writing JSON into `out`.
    #[allow(clippy::too_many_arguments)]
    pub fn compute(
        &mut self,
        species_kind: SpeciesKind,
        years: u32,
        drought_start: u32,
        drought_len: u32,
        drought_severity: f64,
        sample_offset: u32,
        seed: u64,
        out: &mut String,
    ) -> Result<usize, PlantError> {
        if !(20..=250).contains(&years) {
            return Err(PlantError::InvalidParameter("years must be in 20..=250"));
        }
        if !drought_severity.is_finite() {
            return Err(PlantError::InvalidParameter(
                "drought_severity must be finite",
            ));
        }

        let n = years as usize;
        let sev = float::clamp_f64(drought_severity, 0.0, 1.0);
        let d_start = (drought_start as usize).min(n.saturating_sub(1));
        let d_end = (d_start + (drought_len as usize)).min(n);

        let valley = build_valley_climate(n, d_start, d_end, sev, seed);
        let sp = species_kind.species();
        let widths_a = ring_widths(&sp, &valley);
        let lw_a = latewood_fractions(&sp, &valley);
        let std_a = standardise(&widths_a);

        let companion_kind = match species_kind {
            SpeciesKind::Pine => SpeciesKind::Oak,
            _ => SpeciesKind::Pine,
        };
        let companion_sp = companion_kind.species();
        let true_offset = (sample_offset as usize).min(n.saturating_sub(24));
        let sample_len = (n - true_offset).clamp(24, 56);
        let valley_b = build_companion_climate(&valley, true_offset, sample_len, seed);
        let widths_b = ring_widths(&companion_sp, &valley_b);
        let lw_b = latewood_fractions(&companion_sp, &valley_b);
        let std_b = standardise(&widths_b);
        let (recovered_offset, correlation) = cross_date(&std_a, &std_b);

        let summary = summarize_rings(&sp, &widths_a, &lw_a, d_start, d_end);

        self.species_kind = species_kind;
        self.widths_mm = widths_a;
        self.latewood = lw_a;
        self.seed = seed;

        let report = RingsReport {
            species_kind,
            companion_kind,
            years,
            d_start,
            d_end,
            sev,
            true_offset,
            recovered_offset,
            correlation,
            sample_len,
            summary,
            widths_a: &self.widths_mm,
            lw_a: &self.latewood,
            std_a: &std_a,
            widths_b: &widths_b,
            lw_b: &lw_b,
            std_b: &std_b,
        };
        write_rings_json(out, &report);
        Ok(out.len())
    }

    /// Bakes the concentric end-grain disc for the current ring series into `self.pixels`.
    pub fn bake_end_grain(&mut self, size: u32) -> Result<usize, PlantError> {
        let sz = size.clamp(16, 512);
        let params = wood_params_for_species(self.species_kind);
        let img =
            end_grain_albedo_from_rings(&params, &self.widths_mm, &self.latewood, self.seed, sz)
                .map_err(|_| PlantError::InvalidParameter("invalid texture size"))?;
        self.pixels = img.pixels;
        Ok(self.pixels.len())
    }

    /// Bakes the sawn longitudinal plank grain for the current ring series into `self.pixels`.
    pub fn bake_plank(&mut self, size: u32) -> Result<usize, PlantError> {
        let sz = size.clamp(16, 512);
        let params = wood_params_for_species(self.species_kind);
        let img = wood_albedo_from_rings(&params, &self.widths_mm, &self.latewood, self.seed, sz)
            .map_err(|_| PlantError::InvalidParameter("invalid texture size"))?;
        self.pixels = img.pixels;
        Ok(self.pixels.len())
    }

    pub fn pixels_ptr(&self) -> *const u8 {
        self.pixels.as_ptr()
    }
}

impl GardenView {
    /// Computes a century of annual growth rings, cross-dating against a
    /// shifted companion valley tree, and writes JSON into `self.text`.
    #[allow(clippy::too_many_arguments)]
    pub fn compute_rings(
        &mut self,
        species_kind: SpeciesKind,
        years: u32,
        drought_start: u32,
        drought_len: u32,
        drought_severity: f64,
        sample_offset: u32,
        seed: u64,
    ) -> Result<usize, PlantError> {
        self.trunk.compute(
            species_kind,
            years,
            drought_start,
            drought_len,
            drought_severity,
            sample_offset,
            seed,
            &mut self.text,
        )
    }

    /// Bakes the end-grain cross-section RGBA8 image for the computed rings.
    pub fn bake_end_grain(&mut self, size: u32) -> Result<usize, PlantError> {
        self.trunk.bake_end_grain(size)
    }

    /// Bakes the longitudinal plank grain RGBA8 image for the computed rings.
    pub fn bake_plank(&mut self, size: u32) -> Result<usize, PlantError> {
        self.trunk.bake_plank(size)
    }

    /// Pointer to the latest baked ring-texture RGBA8 buffer.
    pub fn rings_pixels_ptr(&self) -> *const u8 {
        self.trunk.pixels_ptr()
    }
}

/// Summary dendrochronology statistics derived from one simulated trunk.
struct RingSummary {
    total_radius_mm: f64,
    mean_width_mm: f64,
    drought_mean_mm: f64,
    normal_mean_mm: f64,
    drought_ratio: f64,
    drought_lw_pct: f64,
    normal_lw_pct: f64,
    year10_mm: f64,
    year80_mm: f64,
    age_trend_ratio: f64,
    drought_r0: f64,
    drought_r1: f64,
}

/// Borrowed payload written to JSON by [`write_rings_json`].
struct RingsReport<'a> {
    species_kind: SpeciesKind,
    companion_kind: SpeciesKind,
    years: u32,
    d_start: usize,
    d_end: usize,
    sev: f64,
    true_offset: usize,
    recovered_offset: isize,
    correlation: f64,
    sample_len: usize,
    summary: RingSummary,
    widths_a: &'a [f64],
    lw_a: &'a [f64],
    std_a: &'a [f64],
    widths_b: &'a [f64],
    lw_b: &'a [f64],
    std_b: &'a [f64],
}

/// Builds a deterministic valley growing-season climate series with an optional
/// multi-year drought window.
fn build_valley_climate(
    n: usize,
    d_start: usize,
    d_end: usize,
    sev: f64,
    seed: u64,
) -> Vec<RingClimate> {
    let mut rng = Rng::with_stream(seed, 41);
    let mut valley = Vec::with_capacity(n);
    for yr in 0..n {
        let phase = (yr as f64) * 0.43;
        let (s1, c1) = float::sin_cos(phase);
        let temp_var = (rng.next_f64() - 0.5) * 7.5 + 1.4 * s1;
        let moist_var = (rng.next_f64() - 0.5) * 0.44 + 0.09 * c1;
        let mut growing_temp_c = float::clamp_f64(16.2 + temp_var, 9.0, 28.5);
        let mut soil_moisture = float::clamp_f64(0.54 + moist_var, 0.18, 0.90);

        if yr >= d_start && yr < d_end && sev > 0.0 {
            let target_w = 0.68 * (1.0 - sev) + 0.14 * sev;
            let jitter = (rng.next_f64() - 0.5) * 0.07;
            soil_moisture = float::clamp_f64(target_w + jitter, 0.10, 0.95);
            growing_temp_c = float::clamp_f64(growing_temp_c + 2.2 * sev, 10.0, 33.0);
        }
        valley.push(RingClimate::new(growing_temp_c, soil_moisture));
    }
    valley
}

/// Slices a companion valley tree's climate window with slight local microsite jitter.
fn build_companion_climate(
    valley: &[RingClimate],
    true_offset: usize,
    sample_len: usize,
    seed: u64,
) -> Vec<RingClimate> {
    let mut micro_rng = Rng::with_stream(seed, 77);
    let mut valley_b = Vec::with_capacity(sample_len);
    for &c in &valley[true_offset..true_offset + sample_len] {
        let dt = (micro_rng.next_f64() - 0.5) * 1.4;
        let dw = (micro_rng.next_f64() - 0.5) * 0.08;
        valley_b.push(RingClimate::new(
            float::clamp_f64(c.growing_temp_c + dt, 8.0, 34.0),
            float::clamp_f64(c.soil_moisture + dw, 0.09, 0.98),
        ));
    }
    valley_b
}

/// Computes summary dendrochronology readouts (drought contrast, latewood,
/// biological age trend, and normalised drought annulus radii).
fn summarize_rings(
    sp: &Species,
    widths_a: &[f64],
    lw_a: &[f64],
    d_start: usize,
    d_end: usize,
) -> RingSummary {
    let n = widths_a.len();
    let total_radius_mm: f64 = widths_a.iter().sum();
    let mean_width_mm = total_radius_mm / (n as f64);

    let mut drought_sum = 0.0;
    let mut drought_lw_sum = 0.0;
    let mut drought_cnt = 0usize;
    let mut normal_sum = 0.0;
    let mut normal_lw_sum = 0.0;
    let mut normal_cnt = 0usize;
    let ref_lo = d_start.saturating_sub(15);
    let ref_hi = (d_end + 15).min(n);
    for yr in 0..n {
        if yr >= d_start && yr < d_end {
            drought_sum += widths_a[yr];
            drought_lw_sum += lw_a[yr];
            drought_cnt += 1;
        } else if yr >= ref_lo && yr < ref_hi {
            normal_sum += widths_a[yr];
            normal_lw_sum += lw_a[yr];
            normal_cnt += 1;
        }
    }
    let drought_mean_mm = if drought_cnt > 0 {
        drought_sum / (drought_cnt as f64)
    } else {
        mean_width_mm
    };
    let normal_mean_mm = if normal_cnt > 0 {
        normal_sum / (normal_cnt as f64)
    } else {
        mean_width_mm
    };
    let drought_ratio = drought_mean_mm / normal_mean_mm.max(1.0e-6);
    let drought_lw_pct = if drought_cnt > 0 {
        (drought_lw_sum / (drought_cnt as f64)) * 100.0
    } else {
        0.0
    };
    let normal_lw_pct = if normal_cnt > 0 {
        (normal_lw_sum / (normal_cnt as f64)) * 100.0
    } else {
        0.0
    };

    let const_climate = std::vec![RingClimate::new(19.0, 0.72); n.max(80)];
    let const_widths = ring_widths(sp, &const_climate);
    let year10_mm = const_widths[9];
    let year80_mm = const_widths[79];
    let age_trend_ratio = year80_mm / year10_mm.max(1.0e-6);

    let mut r_before = 0.0;
    let mut r_after = 0.0;
    for (yr, &w) in widths_a.iter().enumerate() {
        if yr < d_start {
            r_before += w;
        }
        if yr < d_end {
            r_after += w;
        }
    }
    let denom = total_radius_mm.max(1.0e-6);
    RingSummary {
        total_radius_mm,
        mean_width_mm,
        drought_mean_mm,
        normal_mean_mm,
        drought_ratio,
        drought_lw_pct,
        normal_lw_pct,
        year10_mm,
        year80_mm,
        age_trend_ratio,
        drought_r0: r_before / denom,
        drought_r1: r_after / denom,
    }
}

/// Serializes a [`RingsReport`] into the shared UTF-8 readout buffer.
fn write_rings_json(out: &mut String, r: &RingsReport<'_>) {
    out.clear();
    out.push_str("{\"species\":\"");
    out.push_str(r.species_kind.slug());
    out.push_str("\",\"speciesName\":\"");
    out.push_str(r.species_kind.name());
    out.push_str("\",\"companionSpecies\":\"");
    out.push_str(r.companion_kind.slug());
    out.push_str("\",\"companionName\":\"");
    out.push_str(r.companion_kind.name());
    out.push('"');
    push_kv_u64(out, "years", u64::from(r.years));
    push_kv_u64(out, "droughtStart", r.d_start as u64);
    push_kv_u64(out, "droughtEnd", r.d_end as u64);
    push_kv_fixed(out, "droughtSeverity", r.sev, 2);
    push_kv_fixed(out, "totalRadiusMm", r.summary.total_radius_mm, 1);
    push_kv_fixed(out, "meanWidthMm", r.summary.mean_width_mm, 2);
    push_kv_fixed(out, "droughtMeanMm", r.summary.drought_mean_mm, 2);
    push_kv_fixed(out, "normalMeanMm", r.summary.normal_mean_mm, 2);
    push_kv_fixed(out, "droughtRatio", r.summary.drought_ratio, 2);
    push_kv_fixed(out, "droughtLatewoodPct", r.summary.drought_lw_pct, 1);
    push_kv_fixed(out, "normalLatewoodPct", r.summary.normal_lw_pct, 1);
    push_kv_fixed(out, "year10Mm", r.summary.year10_mm, 2);
    push_kv_fixed(out, "year80Mm", r.summary.year80_mm, 2);
    push_kv_fixed(out, "ageTrendRatio", r.summary.age_trend_ratio, 2);
    push_kv_fixed(out, "droughtR0", r.summary.drought_r0, 4);
    push_kv_fixed(out, "droughtR1", r.summary.drought_r1, 4);
    push_kv_u64(out, "trueOffset", r.true_offset as u64);
    push_kv_isize(out, "recoveredOffset", r.recovered_offset);
    push_kv_isize(
        out,
        "offsetError",
        r.recovered_offset - (r.true_offset as isize),
    );
    push_kv_fixed(out, "correlation", r.correlation, 3);
    push_kv_u64(out, "sampleLen", r.sample_len as u64);
    push_f64_array(out, "widthsMm", r.widths_a, 2);
    push_f64_array(out, "latewood", r.lw_a, 2);
    push_f64_array(out, "stdA", r.std_a, 3);
    push_f64_array(out, "widthsBMm", r.widths_b, 2);
    push_f64_array(out, "latewoodB", r.lw_b, 2);
    push_f64_array(out, "stdB", r.std_b, 3);
    out.push('}');
}

/// Maps a botanical [`SpeciesKind`] to matching [`WoodParams`] in `simbiguity-texture`.
pub(crate) fn wood_params_for_species(kind: SpeciesKind) -> WoodParams {
    let mut p = WoodParams::from_species(match kind {
        SpeciesKind::Pine => WoodSpecies::PINE,
        SpeciesKind::Apple => WoodSpecies::WALNUT,
        _ => WoodSpecies::OAK,
    });
    match kind {
        SpeciesKind::Oak => p.ray_flecks = 0.45,
        SpeciesKind::Pine => p.ray_flecks = 0.15,
        SpeciesKind::Maple => {
            p.earlywood = [0.64, 0.47, 0.28];
            p.latewood = [0.39, 0.24, 0.12];
            p.pores = 0.25;
            p.ray_flecks = 0.30;
            p.wander = 0.65;
        }
        SpeciesKind::Birch => {
            p.earlywood = [0.70, 0.57, 0.39];
            p.latewood = [0.46, 0.33, 0.19];
            p.pores = 0.20;
            p.ray_flecks = 0.18;
            p.wander = 0.55;
        }
        SpeciesKind::Apple => {
            p.earlywood = [0.46, 0.26, 0.15];
            p.latewood = [0.24, 0.12, 0.06];
            p.pores = 0.25;
            p.ray_flecks = 0.28;
            p.wander = 0.75;
        }
        SpeciesKind::Hedge => {
            p.earlywood = [0.66, 0.54, 0.37];
            p.latewood = [0.43, 0.32, 0.19];
            p.pores = 0.22;
            p.ray_flecks = 0.22;
            p.wander = 0.60;
        }
        SpeciesKind::Beech => {
            p.earlywood = [0.68, 0.52, 0.36];
            p.latewood = [0.44, 0.29, 0.17];
            p.pores = 0.24;
            p.ray_flecks = 0.36;
            p.wander = 0.58;
        }
    }
    p
}

fn push_kv_isize(out: &mut String, key: &str, value: isize) {
    out.push_str(",\"");
    out.push_str(key);
    out.push_str("\":");
    if value < 0 {
        out.push('-');
        push_u64(out, value.unsigned_abs() as u64);
    } else {
        push_u64(out, value as u64);
    }
}

fn push_f64_array(out: &mut String, key: &str, values: &[f64], decimals: u32) {
    out.push_str(",\"");
    out.push_str(key);
    out.push_str("\":[");
    for (i, &v) in values.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        push_fixed(out, v, decimals);
    }
    out.push(']');
}
