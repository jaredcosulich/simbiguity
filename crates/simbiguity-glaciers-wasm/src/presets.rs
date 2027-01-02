//! Alpine valley presets (`simbiguity_terrain::Heightfield`) and
//! deterministic multi-century glacier spin-up for `simbiguity-glaciers-wasm`.

use std::vec;
use std::vec::Vec;

use simbiguity_glaciers::{
    Boundary, Glacier, GlacierError, GlacierParams, MassBalanceParams, SlidingParams,
};
use simbiguity_math::float::clamp_f64;
use simbiguity_math::Vec3;
use simbiguity_terrain::Heightfield;

use crate::valley::{apply_carving_step, build_valley_heightfield};

/// Grid resolution per axis for the interactive 3D glacier showcase.
pub const GRID_N: usize = 48;

/// Horizontal cell spacing in metres (`48 * 166.67 m ≈ 8.0 km` alpine massif).
pub const CELL_SIZE_M: f64 = 166.666_666_666_666_66;

/// Total world span per horizontal axis in metres.
pub const WORLD_SPAN_M: f64 = (GRID_N as f64) * CELL_SIZE_M;

/// Base elevation offset subtracted before scaling into render units, metres.
pub const BASE_ELEV_M: f64 = 1400.0;

/// Scale from world horizontal metres to render units (`8 km -> 16 units`).
pub const HORIZ_SCALE: f64 = 16.0 / WORLD_SPAN_M;

/// Vertical exaggeration factor so valley glaciers and carved troughs read
/// clearly in 3D perspective.
pub const VERT_SCALE: f64 = 0.0024;

/// Historical terminus snapshot recorded during a warming century.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TerminusRecord {
    /// Year within the warming century (or simulation year).
    pub year: f64,
    /// Down-valley `x` coordinate of the glacier snout, metres.
    pub x_m: f64,
    /// Cross-valley `z` coordinate of the glacier snout, metres.
    pub z_m: f64,
    /// Bed elevation at the glacier snout, metres.
    pub bed_elevation_m: f64,
    /// Effective ELA at the time of recording, metres.
    pub ela_m: f64,
}

/// Interactive glacier showcase scenarios.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SceneKind {
    /// A glacier growing from high alpine snowfields into a winding valley tongue.
    Grow = 0,
    /// A warming century: steady valley glacier retreating with historical terminus markers.
    Retreat = 1,
    /// Millennial carving: a sharp V-shaped river valley widened into a U-shaped glacial trough.
    Carve = 2,
}

impl SceneKind {
    /// Parses a numeric scene code (`0`, `1`, `2`) into a [`SceneKind`].
    pub fn from_code(code: u32) -> Option<Self> {
        match code {
            0 => Some(Self::Grow),
            1 => Some(Self::Retreat),
            2 => Some(Self::Carve),
            _ => None,
        }
    }

    /// Stable string slug used in URLs and JSON readouts.
    pub const fn slug(self) -> &'static str {
        match self {
            Self::Grow => "grow",
            Self::Retreat => "retreat",
            Self::Carve => "carve",
        }
    }

    /// Default baseline ELA in metres for this scenario.
    pub const fn default_ela(self) -> f64 {
        match self {
            Self::Grow => 2820.0,
            Self::Retreat => 2680.0,
            Self::Carve => 2780.0,
        }
    }

    /// Default linear mass-balance gradient (`yr⁻¹`).
    pub const fn default_gradient(self) -> f64 {
        match self {
            Self::Grow => 0.0065,
            Self::Retreat => 0.0065,
            Self::Carve => 0.0070,
        }
    }

    /// Default climate temperature anomaly (`°C`) after warmup.
    pub const fn default_warming(self) -> f64 {
        match self {
            Self::Grow => 0.0,
            Self::Retreat => 2.6,
            Self::Carve => 0.0,
        }
    }
}

/// Maps world coordinates `(x_m, elev_m, z_m)` into renderer coordinates.
#[inline]
pub(crate) fn world_to_render(world: Vec3) -> Vec3 {
    let half = 0.5 * WORLD_SPAN_M;
    Vec3::new(
        (world.x - half) * HORIZ_SCALE,
        (world.y - BASE_ELEV_M) * VERT_SCALE,
        (world.z - half) * HORIZ_SCALE,
    )
}

/// Warmed-up glacier simulation state, terrain heightfield, original uncarved
/// bed snapshot, and terminus history produced by [`build_preset_glacier`].
pub(crate) type PresetGlacier = (Glacier, Heightfield, Vec<f64>, Vec<TerminusRecord>);

#[cfg(test)]
static SPIN_UP_COUNT: [std::sync::atomic::AtomicUsize; 3] = [
    std::sync::atomic::AtomicUsize::new(0),
    std::sync::atomic::AtomicUsize::new(0),
    std::sync::atomic::AtomicUsize::new(0),
];

/// Maps each [`SceneKind`] to its slot index in the 3-element test cache.
#[cfg(test)]
pub(crate) const fn scene_kind_index(kind: SceneKind) -> usize {
    match kind {
        SceneKind::Grow => 0,
        SceneKind::Retreat => 1,
        SceneKind::Carve => 2,
    }
}

/// Returns how many times [`spin_up_preset_glacier`] has executed for `kind`
/// in this test process.
#[cfg(test)]
pub(crate) fn preset_spin_up_count(kind: SceneKind) -> usize {
    SPIN_UP_COUNT[scene_kind_index(kind)].load(std::sync::atomic::Ordering::Acquire)
}

/// Returns a clone of `cell` if initialized, otherwise serializes on `lock`
/// and runs `build` at most once on success. Errors are never cached.
#[cfg(test)]
pub(crate) fn get_or_try_init_slot<T: Clone, E>(
    cell: &std::sync::OnceLock<T>,
    lock: &std::sync::Mutex<()>,
    build: impl FnOnce() -> Result<T, E>,
) -> Result<T, E> {
    if let Some(cached) = cell.get() {
        return Ok(cached.clone());
    }
    let _guard = lock
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(cached) = cell.get() {
        return Ok(cached.clone());
    }
    let built = build()?;
    let _ = cell.set(built.clone());
    Ok(built)
}

/// Builds the initial warmed-up [`Glacier`], [`Heightfield`], original uncarved
/// bed snapshot, and terminus history for `kind`.
///
/// In test builds (`cfg(test)`), the deterministic multi-century spin-up is
/// memoised once per [`SceneKind`] for the lifetime of the test process and
/// cloned on each call so tests do not repeat the same spin-up. Production
/// builds always run [`spin_up_preset_glacier`] directly to avoid keeping three
/// warmed-up glaciers resident in WASM memory or adding a sync primitive to the
/// shipped bridge. Errors are never cached.
pub(crate) fn build_preset_glacier(kind: SceneKind) -> Result<PresetGlacier, GlacierError> {
    #[cfg(test)]
    {
        use std::sync::{Mutex, OnceLock};

        static CACHE: [OnceLock<PresetGlacier>; 3] =
            [OnceLock::new(), OnceLock::new(), OnceLock::new()];
        static INIT_LOCK: [Mutex<()>; 3] = [Mutex::new(()), Mutex::new(()), Mutex::new(())];

        let idx = scene_kind_index(kind);
        get_or_try_init_slot(&CACHE[idx], &INIT_LOCK[idx], || {
            SPIN_UP_COUNT[idx].fetch_add(1, std::sync::atomic::Ordering::AcqRel);
            spin_up_preset_glacier(kind)
        })
    }
    #[cfg(not(test))]
    {
        spin_up_preset_glacier(kind)
    }
}

/// Builds the physical [`GlacierParams`] configured for `kind`.
pub(crate) fn preset_glacier_params(kind: SceneKind) -> GlacierParams {
    GlacierParams {
        balance: MassBalanceParams {
            ela_m: kind.default_ela(),
            gradient_per_year: kind.default_gradient(),
            max_accumulation_m_per_yr: 2.6,
            min_ablation_m_per_yr: -10.0,
            temp_offset_c: 0.0,
            ..MassBalanceParams::default()
        },
        sliding: SlidingParams {
            sliding_coeff: match kind {
                SceneKind::Carve => 2.4e-17,
                _ => 1.6e-17,
            },
            weertman_m: 2.0,
            abrasion_coeff: 2.0e-4,
        },
        terminus_min_thickness: 5.0,
        ..GlacierParams::default()
    }
}

/// Computes initial snowfield ice thickness above `ela`, clamped to `[0, max_h]`.
pub(crate) fn seed_thickness_above_ela(
    heights: &[f64],
    ela: f64,
    slope: f64,
    max_h: f64,
) -> Vec<f64> {
    heights
        .iter()
        .map(|&b| clamp_f64((b - ela) * slope, 0.0, max_h))
        .collect()
}

/// Returns `true` when any bedrock cell has been carved below `initial_bed`.
#[inline]
pub(crate) fn has_bed_carving(bed: &[f64], initial_bed: &[f64]) -> bool {
    bed.iter().zip(initial_bed.iter()).any(|(&b, &b0)| b0 > b)
}

/// Appends a [`TerminusRecord`] snapshot for `year` when `glacier` has an
/// active terminus.
pub(crate) fn record_terminus(history: &mut Vec<TerminusRecord>, glacier: &Glacier, year: f64) {
    if let Some(term) = glacier.terminus() {
        history.push(TerminusRecord {
            year,
            x_m: term.x,
            z_m: term.z,
            bed_elevation_m: term.bed_elevation,
            ela_m: glacier.effective_ela(),
        });
    }
}

/// Runs the deterministic multi-century valley glacier spin-up for `kind`.
pub(crate) fn spin_up_preset_glacier(kind: SceneKind) -> Result<PresetGlacier, GlacierError> {
    let mut hf = build_valley_heightfield(kind);
    let initial_bed = hf.heights.clone();
    let params = preset_glacier_params(kind);

    let mut glacier = Glacier::with_params(GRID_N, GRID_N, &hf.heights, CELL_SIZE_M, params)?;
    glacier.set_boundary(Boundary::OpenEnds);

    let mut history: Vec<TerminusRecord> = vec![];
    let ela = glacier.effective_ela();

    match kind {
        SceneKind::Grow => {
            // Seed thin high-altitude snowfields above ELA and flow for 130 years into a
            // dramatic valley tongue reaching mid-valley.
            let seed_h = seed_thickness_above_ela(&hf.heights, ela, 0.14, 55.0);
            glacier.set_thickness(&seed_h)?;
            for _ in 0..26 {
                glacier.step_years_without_diagnostics(5.0);
            }
            glacier.refresh_diagnostics_now();
            record_terminus(&mut history, &glacier, glacier.elapsed_years());
        }
        SceneKind::Retreat => {
            // Phase 1: grow a mature cool-climate valley glacier (ELA 2680 m) over 140 years.
            let seed_h = seed_thickness_above_ela(&hf.heights, ela, 0.16, 65.0);
            glacier.set_thickness(&seed_h)?;
            for _ in 0..28 {
                glacier.step_years_without_diagnostics(5.0);
            }
            record_terminus(&mut history, &glacier, 0.0);
            // Phase 2: warm by +2.6 °C across a 100-year warming century, recording terminus every 20 yr.
            let warming_target = kind.default_warming();
            for step in 1..=5 {
                let yr = (step as f64) * 20.0;
                let dt_c = warming_target * (yr / 100.0);
                glacier.set_climate(dt_c, 1.0)?;
                glacier.step_years_without_diagnostics(10.0);
                glacier.step_years_without_diagnostics(10.0);
                record_terminus(&mut history, &glacier, yr);
            }
            glacier.refresh_diagnostics_now();
        }
        SceneKind::Carve => {
            // Grow a valley glacier inside the V-gorge and run accelerated glacial abrasion
            // so the V-apex widens and deepens into a textbook flat-bottomed U-shaped trough.
            let seed_h = seed_thickness_above_ela(&hf.heights, ela, 0.16, 60.0);
            glacier.set_thickness(&seed_h)?;
            for _ in 0..16 {
                glacier.step_years_without_diagnostics(5.0);
            }
            for _ in 0..32 {
                glacier.step_years(5.0);
                apply_carving_step(&mut glacier, &mut hf, 5.0, 720.0);
            }
            record_terminus(&mut history, &glacier, glacier.elapsed_years());
        }
    }

    Ok((glacier, hf, initial_bed, history))
}

/// Legacy pre-optimization spin-up using `Glacier::step_years_legacy` (with
/// per-call diagnostics) for bit-exactness and same-run boot-cost ratio tests.
#[cfg(test)]
pub(crate) fn spin_up_preset_glacier_legacy(
    kind: SceneKind,
) -> Result<PresetGlacier, GlacierError> {
    let mut hf = build_valley_heightfield(kind);
    let initial_bed = hf.heights.clone();
    let params = preset_glacier_params(kind);

    let mut glacier = Glacier::with_params(GRID_N, GRID_N, &hf.heights, CELL_SIZE_M, params)?;
    glacier.set_boundary(Boundary::OpenEnds);

    let mut history: Vec<TerminusRecord> = vec![];
    let ela = glacier.effective_ela();

    match kind {
        SceneKind::Grow => {
            let seed_h = seed_thickness_above_ela(&hf.heights, ela, 0.14, 55.0);
            glacier.set_thickness(&seed_h)?;
            for _ in 0..26 {
                glacier.step_years_legacy(5.0);
            }
            record_terminus(&mut history, &glacier, glacier.elapsed_years());
        }
        SceneKind::Retreat => {
            let seed_h = seed_thickness_above_ela(&hf.heights, ela, 0.16, 65.0);
            glacier.set_thickness(&seed_h)?;
            for _ in 0..28 {
                glacier.step_years_legacy(5.0);
            }
            record_terminus(&mut history, &glacier, 0.0);
            let warming_target = kind.default_warming();
            for step in 1..=5 {
                let yr = (step as f64) * 20.0;
                let dt_c = warming_target * (yr / 100.0);
                glacier.set_climate(dt_c, 1.0)?;
                glacier.step_years_legacy(10.0);
                glacier.step_years_legacy(10.0);
                record_terminus(&mut history, &glacier, yr);
            }
        }
        SceneKind::Carve => {
            let seed_h = seed_thickness_above_ela(&hf.heights, ela, 0.16, 60.0);
            glacier.set_thickness(&seed_h)?;
            for _ in 0..16 {
                glacier.step_years_legacy(5.0);
            }
            for _ in 0..32 {
                glacier.step_years_legacy(5.0);
                apply_carving_step(&mut glacier, &mut hf, 5.0, 720.0);
            }
            record_terminus(&mut history, &glacier, glacier.elapsed_years());
        }
    }

    Ok((glacier, hf, initial_bed, history))
}
