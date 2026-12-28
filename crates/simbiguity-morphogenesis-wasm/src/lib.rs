//! WebAssembly browser bridge for `simbiguity-morphogenesis`.
//!
//! Exposes a flat C ABI for stepping Turing reaction–diffusion patterns on a
//! flat body panel and a companion tapering tail cylinder under identical
//! kinetics, inspecting the linear-stability dispersion curve `Re(λ(k))`,
//! tuning the diffusion ratio or Gray–Scott `(F, k)` parameters live, and
//! painting perturbations via `Float64Array` views over WASM linear memory
//! (`site/js/engines/morphogenesis.js`).

#![deny(missing_docs)]
#![allow(static_mut_refs)]
#![allow(clippy::missing_safety_doc)]

extern crate alloc;

mod determinism;
pub use determinism::{
    morphogenesis_det_probe, morphogenesis_det_replay, morphogenesis_fingerprint,
};

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::f64::consts::TAU;

use simbiguity_morphogenesis::{
    critical_diffusion_ratio, dispersion, fastest_wavelength, fastest_wavenumber, growth_rate_at,
    presets, turing_unstable, unstable_band, Domain, GrayScott, Model, MorphogenesisError, Pattern,
    Preset,
};

const DISPERSION_SAMPLES: usize = 96;
const READOUT_COUNT: usize = 20;

struct MorphoScene {
    preset_code: u32,
    body: Pattern,
    tail: Pattern,
    dispersion_buf: Vec<f64>,
    readouts: [f64; READOUT_COUNT],
}

static mut SCENE: Option<MorphoScene> = None;
static mut LAST_ERR: String = String::new();

unsafe fn clear_err() {
    LAST_ERR.clear();
}

unsafe fn fail(msg: &'static str) -> u32 {
    LAST_ERR.clear();
    LAST_ERR.push_str(msg);
    0
}

fn error_str(err: &MorphogenesisError) -> &'static str {
    match err {
        MorphogenesisError::InvalidGridDimensions { .. } => "invalid grid dimensions",
        MorphogenesisError::InvalidParameter { .. } => "invalid morphogenesis parameter",
        MorphogenesisError::InvalidTimeStep { .. } => "time step dt must be finite and >= 0",
        MorphogenesisError::NonPowerOfTwoGrid { .. } => "grid dimensions must be a power of two",
        MorphogenesisError::DimensionMismatch { .. } => "field slice length mismatch",
    }
}

fn preset_from_code(code: u32) -> Option<Preset> {
    match code {
        0 | 1 | 3 => Some(Preset::Leopard),
        2 => Some(Preset::Mitosis),
        4 => Some(Preset::Zebra),
        5 => Some(Preset::Cheetah),
        6 => Some(Preset::Giraffe),
        7 => Some(Preset::Pufferfish),
        8 => Some(Preset::GiererMeinhardtSpots),
        _ => None,
    }
}

impl MorphoScene {
    fn build(
        preset_code: u32,
        seed: u64,
        diffusion_ratio: f64,
        feed: f64,
        kill: f64,
        growth_rate: f64,
    ) -> Result<Self, MorphogenesisError> {
        let Some(preset) = preset_from_code(preset_code) else {
            return Err(MorphogenesisError::InvalidParameter {
                name: "preset_code",
                value: f64::from(preset_code),
            });
        };

        let mut model = preset.model();
        if feed.is_finite() && feed > 0.0 && kill.is_finite() && kill > 0.0 {
            if let Model::GrayScott(mut gs) = model {
                gs.feed = feed;
                gs.kill = kill;
                model = Model::GrayScott(gs);
            }
        }
        if diffusion_ratio.is_finite() && diffusion_ratio > 0.0 {
            model = model.with_diffusion_ratio(diffusion_ratio)?;
        }

        let growth = if growth_rate.is_finite() && growth_rate >= 0.0 {
            growth_rate
        } else {
            0.0
        };

        // Power-of-two body grid so FFT wavelength measurement works directly.
        let (body_w, body_h) = match model {
            Model::GrayScott(_) => (64usize, 64usize),
            Model::Schnakenberg(_) | Model::GiererMeinhardt(_) => (64usize, 64usize),
        };
        let body_domain = Domain::plane(body_w, body_h, 1.0)?.with_growth_rate(growth)?;
        let mut body = Pattern::new(model, body_domain, seed)?;

        // Tapering cylinder tail using the exact same model kinetics:
        // base_c fits multiple wavelengths (spots), while the narrow tip
        // falls strictly below λ_min = 2π / k_max (pure transverse rings).
        let (tail_w, tail_h, tail_len, base_c, tip_c) = match model {
            Model::GrayScott(_) => (64usize, 16usize, 64.0, 38.0, 8.0),
            Model::Schnakenberg(_) | Model::GiererMeinhardt(_) => {
                (72usize, 12usize, 72.0, 26.0, 4.5)
            }
        };
        let tail_domain = Domain::tapered_cylinder(tail_w, tail_h, tail_len, base_c, tip_c)?
            .with_growth_rate(growth)?;
        let mut tail = Pattern::new(model, tail_domain, seed ^ 0x5A17_9E37)?;

        // Seed initial symmetry-breaking perturbations suited to the model/preset.
        match preset_code {
            2 => {
                // Gray-Scott mitosis: 3 central seeds that elongate and split.
                body.seed_spot(0.50, 0.50, 0.065);
                body.seed_spot(0.34, 0.43, 0.05);
                body.seed_spot(0.66, 0.57, 0.05);
                tail.seed_spot(0.22, 0.50, 0.09);
                tail.seed_spot(0.55, 0.50, 0.09);
                tail.seed_spot(0.80, 0.50, 0.09);
            }
            4 => {
                // Zebra stripes.
                body.seed_gray_scott_stripes();
                tail.seed_gray_scott_stripes();
            }
            6 => {
                // Giraffe reticulated polygons.
                body.seed_gray_scott_scattered(18, 3);
                tail.seed_gray_scott_scattered(14, 2);
            }
            7 => {
                // Pufferfish labyrinth mazes.
                body.seed_gray_scott_scattered(14, 3);
                tail.seed_gray_scott_scattered(12, 2);
            }
            _ => {
                // Schnakenberg / Gierer-Meinhardt Turing noise.
                body.seed_noise(0.05);
                tail.seed_noise(0.05);
            }
        }

        let mut scene = Self {
            preset_code,
            body,
            tail,
            dispersion_buf: vec![0.0; DISPERSION_SAMPLES * 2],
            readouts: [0.0; READOUT_COUNT],
        };
        scene.sync_outputs();
        Ok(scene)
    }

    fn sync_outputs(&mut self) {
        let model = self.body.model();
        let unstable = turing_unstable(&model);
        let band = unstable_band(&model);
        let (k_min, k_max) = band.unwrap_or((0.0, 0.0));
        let k_peak = fastest_wavenumber(&model).unwrap_or(0.0);
        let lambda_theory = fastest_wavelength(&model).unwrap_or(0.0);
        let max_growth = if k_peak > 0.0 {
            growth_rate_at(&model, k_peak).growth_rate
        } else {
            growth_rate_at(&model, 0.0).growth_rate
        };
        let d_crit = critical_diffusion_ratio(&model).unwrap_or(0.0);

        // Choose a clean wavenumber axis that frames the unstable band and tail cutoff.
        let tip_c = self
            .tail
            .domain()
            .circumference_at_col(self.tail.width() - 1, self.tail.scale());
        let tail_tip_k = if tip_c > 0.0 { TAU / tip_c } else { 0.0 };
        let k_axis_max = (k_max * 1.45).max(tail_tip_k * 1.25).max(1.2);
        let mut ks = Vec::with_capacity(DISPERSION_SAMPLES);
        for i in 0..DISPERSION_SAMPLES {
            let frac = (i as f64) / ((DISPERSION_SAMPLES - 1) as f64);
            ks.push(frac * k_axis_max);
        }
        let curve = dispersion(&model, &ks);
        self.dispersion_buf.clear();
        for pt in curve {
            self.dispersion_buf.push(pt.wavenumber);
            self.dispersion_buf.push(pt.growth_rate);
        }

        let measured_wl = self.body.dominant_wavelength().unwrap_or(0.0);
        let body_aniso = self.body.anisotropy();
        let tw = self.tail.width();
        let tail_base_aniso = self.tail.region_anisotropy(0, tw / 3);
        let tail_tip_aniso = self.tail.region_anisotropy((3 * tw) / 4, tw);
        let st = simbiguity_core::Simulation::state(&self.body);

        let (p1, p2) = match model {
            Model::GrayScott(gs) => (gs.feed, gs.kill),
            Model::Schnakenberg(sc) => (sc.a, sc.b),
            Model::GiererMeinhardt(gm) => (gm.rho_0, gm.mu_v),
        };

        self.readouts = [
            st.elapsed,
            if unstable { 1.0 } else { 0.0 },
            model.diffusion_ratio(),
            d_crit,
            lambda_theory,
            measured_wl,
            body_aniso,
            tail_base_aniso,
            tail_tip_aniso,
            st.contrast,
            st.min_activator,
            st.max_activator,
            st.scale,
            k_min,
            k_max,
            k_peak,
            max_growth,
            tail_tip_k,
            p1,
            p2,
        ];
    }
}

/// Browser ABI version spoken by this bridge (`morphogenesis_abi_version`).
pub const ABI_VERSION: u32 = 1;

/// Bridge ABI version checked by `site/js/engines/morphogenesis.js` on load.
#[no_mangle]
pub extern "C" fn morphogenesis_abi_version() -> u32 {
    ABI_VERSION
}

/// Pointer to the UTF-8 error message from the last failed call.
#[no_mangle]
pub unsafe extern "C" fn morphogenesis_last_error_ptr() -> *const u8 {
    LAST_ERR.as_ptr()
}

/// Byte length of the UTF-8 error message from the last failed call.
#[no_mangle]
pub unsafe extern "C" fn morphogenesis_last_error_len() -> usize {
    LAST_ERR.len()
}

/// Creates a new interactive morphogenesis scene.
///
/// Preset codes: `0=leopard`, `1=tail`, `2=mitosis`, `3=vanish`, `4=zebra`,
/// `5=cheetah`, `6=giraffe`, `7=pufferfish`, `8=gierer-meinhardt`.
/// Pass `<= 0` for `diffusion_ratio`, `feed`, or `kill` to keep the preset default.
#[no_mangle]
pub unsafe extern "C" fn morphogenesis_new(
    preset_code: u32,
    seed: u32,
    diffusion_ratio: f64,
    feed: f64,
    kill: f64,
    growth_rate: f64,
) -> u32 {
    clear_err();
    match MorphoScene::build(
        preset_code,
        u64::from(seed),
        diffusion_ratio,
        feed,
        kill,
        growth_rate,
    ) {
        Ok(scene) => {
            SCENE = Some(scene);
            1
        }
        Err(e) => fail(error_str(&e)),
    }
}

/// Advances both the flat body grid and tapering tail cylinder by `steps`
/// increments of `dt`.
#[no_mangle]
pub unsafe extern "C" fn morphogenesis_step(steps: u32, dt: f64) -> u32 {
    clear_err();
    let Some(scene) = SCENE.as_mut() else {
        return fail("no active morphogenesis scene");
    };
    for _ in 0..steps {
        if let Err(e) = scene.body.step_dt(dt) {
            return fail(error_str(&e));
        }
        if let Err(e) = scene.tail.step_dt(dt) {
            return fail(error_str(&e));
        }
    }
    scene.sync_outputs();
    1
}

/// Updates the inhibitor-to-activator diffusion ratio on both body and tail
/// live without clearing concentrations.
#[no_mangle]
pub unsafe extern "C" fn morphogenesis_set_diffusion_ratio(ratio: f64) -> u32 {
    clear_err();
    let Some(scene) = SCENE.as_mut() else {
        return fail("no active morphogenesis scene");
    };
    match scene.body.model().with_diffusion_ratio(ratio) {
        Ok(next) => {
            scene.body.set_model(next);
            scene.tail.set_model(next);
            scene.sync_outputs();
            1
        }
        Err(e) => fail(error_str(&e)),
    }
}

/// Switches or updates Gray–Scott `(feed, kill)` parameters live.
#[no_mangle]
pub unsafe extern "C" fn morphogenesis_set_gray_scott(feed: f64, kill: f64) -> u32 {
    clear_err();
    let Some(scene) = SCENE.as_mut() else {
        return fail("no active morphogenesis scene");
    };
    let (d_u, d_v) = match scene.body.model() {
        Model::GrayScott(gs) => (gs.d_u, gs.d_v),
        _ => (0.16, 0.08),
    };
    match GrayScott::new(feed, kill, d_u, d_v) {
        Ok(gs) => {
            let m = Model::GrayScott(gs);
            scene.body.set_model(m);
            scene.tail.set_model(m);
            scene.sync_outputs();
            1
        }
        Err(e) => fail(error_str(&e)),
    }
}

/// Updates uniform domain growth rate (`>= 0`) on both body and tail.
#[no_mangle]
pub unsafe extern "C" fn morphogenesis_set_growth(rate: f64) -> u32 {
    clear_err();
    let Some(scene) = SCENE.as_mut() else {
        return fail("no active morphogenesis scene");
    };
    if !rate.is_finite() || rate < 0.0 {
        return fail("growth rate must be finite and >= 0");
    }
    simbiguity_core::Simulation::apply(
        &mut scene.body,
        simbiguity_morphogenesis::PatternInput::SetGrowthRate(rate),
    );
    simbiguity_core::Simulation::apply(
        &mut scene.tail,
        simbiguity_morphogenesis::PatternInput::SetGrowthRate(rate),
    );
    scene.sync_outputs();
    1
}

/// Paints a localized activator spot on the body (`target = 0`) or tail
/// (`target = 1`) at normalized coordinates `(u, v)`.
#[no_mangle]
pub unsafe extern "C" fn morphogenesis_paint_spot(target: u32, u: f64, v: f64, radius: f64) -> u32 {
    clear_err();
    let Some(scene) = SCENE.as_mut() else {
        return fail("no active morphogenesis scene");
    };
    if target == 0 {
        scene.body.seed_spot(u, v, radius);
    } else {
        scene.tail.seed_spot(u, v, radius);
    }
    scene.sync_outputs();
    1
}

/// Body grid width (columns).
#[no_mangle]
pub unsafe extern "C" fn morphogenesis_width() -> u32 {
    SCENE.as_ref().map_or(0, |s| s.body.width() as u32)
}

/// Body grid height (rows).
#[no_mangle]
pub unsafe extern "C" fn morphogenesis_height() -> u32 {
    SCENE.as_ref().map_or(0, |s| s.body.height() as u32)
}

/// Pointer to the row-major body activator grid (`width * height` `f64`s).
#[no_mangle]
pub unsafe extern "C" fn morphogenesis_activator_ptr() -> *const f64 {
    SCENE
        .as_ref()
        .map_or(core::ptr::null(), |s| s.body.activator_field().as_ptr())
}

/// Tail tapering-cylinder grid width (axial columns).
#[no_mangle]
pub unsafe extern "C" fn morphogenesis_tail_width() -> u32 {
    SCENE.as_ref().map_or(0, |s| s.tail.width() as u32)
}

/// Tail tapering-cylinder grid height (circumferential rows).
#[no_mangle]
pub unsafe extern "C" fn morphogenesis_tail_height() -> u32 {
    SCENE.as_ref().map_or(0, |s| s.tail.height() as u32)
}

/// Pointer to the row-major tail activator grid (`tail_width * tail_height` `f64`s).
#[no_mangle]
pub unsafe extern "C" fn morphogenesis_tail_activator_ptr() -> *const f64 {
    SCENE
        .as_ref()
        .map_or(core::ptr::null(), |s| s.tail.activator_field().as_ptr())
}

/// Pointer to the interleaved dispersion curve `[k0, Re(λ0), k1, Re(λ1), …]`.
#[no_mangle]
pub unsafe extern "C" fn morphogenesis_dispersion_ptr() -> *const f64 {
    SCENE
        .as_ref()
        .map_or(core::ptr::null(), |s| s.dispersion_buf.as_ptr())
}

/// Number of `(k, Re(λ))` sample pairs in the dispersion curve.
#[no_mangle]
pub unsafe extern "C" fn morphogenesis_dispersion_len() -> usize {
    SCENE.as_ref().map_or(0, |s| s.dispersion_buf.len() / 2)
}

/// Pointer to the flat summary readouts array (`morphogenesis_readouts_len()` `f64`s).
#[no_mangle]
pub unsafe extern "C" fn morphogenesis_readouts_ptr() -> *const f64 {
    SCENE
        .as_ref()
        .map_or(core::ptr::null(), |s| s.readouts.as_ptr())
}

/// Number of `f64` entries in the summary readouts array.
#[no_mangle]
pub unsafe extern "C" fn morphogenesis_readouts_len() -> usize {
    SCENE.as_ref().map_or(0, |s| s.readouts.len())
}

/// Returns the active preset code (`0..=8`), or `u32::MAX` when no scene is loaded.
#[no_mangle]
pub unsafe extern "C" fn morphogenesis_preset_code() -> u32 {
    SCENE.as_ref().map_or(u32::MAX, |s| s.preset_code)
}

/// Evaluates whether the preset's reference model is Turing unstable (`1`) or not (`0`).
#[no_mangle]
pub extern "C" fn morphogenesis_preset_turing_unstable(preset_code: u32) -> u32 {
    let Some(preset) = preset_from_code(preset_code) else {
        return 0;
    };
    let m = match preset {
        Preset::Leopard => presets::leopard_model(),
        Preset::Zebra => presets::zebra_model(),
        Preset::Cheetah => presets::cheetah_model(),
        Preset::Giraffe => presets::giraffe_model(),
        Preset::Pufferfish => presets::pufferfish_model(),
        Preset::Mitosis => presets::mitosis_model(),
        Preset::GiererMeinhardtSpots => presets::gierer_meinhardt_spots_model(),
    };
    u32::from(turing_unstable(&m))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Exercises the full C ABI lifecycle, buffer pointers, live parameter
    /// updates, spot painting, and invalid-input error reporting.
    #[test]
    fn wasm_bridge_lifecycle_and_controls() {
        assert_eq!(morphogenesis_abi_version(), 1);
        assert_eq!(morphogenesis_preset_turing_unstable(0), 1);
        assert_eq!(morphogenesis_preset_turing_unstable(99), 0);

        unsafe {
            assert_eq!(morphogenesis_new(99, 42, 0.0, 0.0, 0.0, 0.0), 0);
            assert!(morphogenesis_last_error_len() > 0);

            assert_eq!(morphogenesis_new(1, 42, 20.0, 0.0, 0.0, 0.0), 1);
            assert_eq!(morphogenesis_preset_code(), 1);
            assert_eq!(morphogenesis_width(), 64);
            assert_eq!(morphogenesis_height(), 64);
            assert_eq!(morphogenesis_tail_width(), 72);
            assert_eq!(morphogenesis_tail_height(), 12);
            assert_eq!(morphogenesis_dispersion_len(), DISPERSION_SAMPLES);
            assert_eq!(morphogenesis_readouts_len(), READOUT_COUNT);
            assert!(!morphogenesis_activator_ptr().is_null());
            assert!(!morphogenesis_tail_activator_ptr().is_null());
            assert!(!morphogenesis_dispersion_ptr().is_null());
            assert!(!morphogenesis_readouts_ptr().is_null());

            assert_eq!(morphogenesis_step(5, 0.05), 1);
            assert_eq!(morphogenesis_step(1, -0.1), 0);
            assert_eq!(morphogenesis_set_diffusion_ratio(5.0), 1);
            assert_eq!(morphogenesis_set_diffusion_ratio(-2.0), 0);
            assert_eq!(morphogenesis_set_growth(0.01), 1);
            assert_eq!(morphogenesis_set_growth(-0.1), 0);
            assert_eq!(morphogenesis_paint_spot(0, 0.5, 0.5, 0.06), 1);
            assert_eq!(morphogenesis_paint_spot(1, 0.5, 0.5, 0.08), 1);
            assert_eq!(morphogenesis_set_gray_scott(0.028, 0.062), 1);
            assert_eq!(morphogenesis_set_gray_scott(-0.01, 0.062), 0);
        }
    }
}
