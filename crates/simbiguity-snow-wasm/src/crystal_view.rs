//! Browser-facing snow-crystal studio controller backed by [`simbiguity_snow::Crystal`].

use std::string::String;
use std::vec;
use std::vec::Vec;

use simbiguity_snow::{
    nakaya_conditions, Crystal, CrystalModel, SnowError, DEFAULT_CRYSTAL_RADIUS,
};

use crate::readouts::{push_kv_fixed, push_u64};

fn push_hex_u64(out: &mut String, v: u64) {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    for shift in (0..16).rev() {
        let nib = ((v >> (shift * 4)) & 0xf) as usize;
        out.push(HEX[nib] as char);
    }
}

fn push_kv_u64(out: &mut String, key: &str, val: u64) {
    out.push_str(",\"");
    out.push_str(key);
    out.push_str("\":");
    push_u64(out, val);
}

/// Owns a growing [`Crystal`], its queued Nakaya descent path, an RGBA8
/// render buffer, and a JSON readout string buffer for the WASM C-ABI.
pub struct CrystalView {
    /// Underlying hexagonal snow-crystal simulation.
    pub crystal: Crystal,
    /// Queued multi-layer cloud descent segments `(temp_c, supersaturation, steps)`.
    pub path: Vec<(f64, f64, usize)>,
    pixels: Vec<u8>,
    text: String,
}

impl CrystalView {
    /// Creates a new crystal studio handle for `model` (`0` = Reiter,
    /// `1` = Gravner–Griffeath) at `(temp_c, supersaturation)` on a lattice of
    /// `radius` (pass `0` for [`DEFAULT_CRYSTAL_RADIUS`]) seeded with `seed`.
    pub fn new(
        model_code: u32,
        temp_c: f64,
        supersaturation: f64,
        radius: u32,
        seed: u64,
    ) -> Result<Self, SnowError> {
        let model = match model_code {
            0 => CrystalModel::Reiter,
            1 => CrystalModel::GravnerGriffeath,
            _ => return Err(SnowError::InvalidParameter("model_code")),
        };
        let rad = if radius == 0 {
            DEFAULT_CRYSTAL_RADIUS
        } else {
            radius as i32
        };
        let crystal =
            Crystal::from_conditions(model, temp_c, supersaturation, rad)?.with_seed(seed);
        Ok(Self {
            crystal,
            path: Vec::new(),
            pixels: Vec::new(),
            text: String::new(),
        })
    }

    /// Updates the current cloud layer conditions.
    pub fn set_conditions(&mut self, temp_c: f64, supersaturation: f64) {
        self.crystal.set_conditions(temp_c, supersaturation);
    }

    /// Advances the crystal by `steps` growth iterations.
    pub fn step_many(&mut self, steps: u32) {
        for _ in 0..steps {
            self.crystal.grow_step();
        }
    }

    /// Clears the queued atmospheric descent path.
    pub fn clear_path(&mut self) {
        self.path.clear();
    }

    /// Appends a `(temp_c, supersaturation, steps)` cloud layer to the descent path.
    pub fn push_layer(&mut self, temp_c: f64, supersaturation: f64, steps: u32) {
        self.path.push((temp_c, supersaturation, steps as usize));
    }

    /// Resets the crystal to its single central seed and grows it through every
    /// queued layer in [`Self::path`].
    pub fn run_path(&mut self) {
        self.crystal.reset();
        if !self.path.is_empty() {
            let layers = self.path.clone();
            self.crystal.grow_through(&layers);
        }
    }

    /// Resets the crystal to its single central seed.
    pub fn reset(&mut self) {
        self.crystal.reset();
    }

    /// Rasterizes the crystal into an internal `width × height` RGBA8 buffer
    /// and returns a slice over its bytes.
    pub fn render_rgba(&mut self, width: u32, height: u32) -> &[u8] {
        let w = width.clamp(16, 1024) as usize;
        let h = height.clamp(16, 1024) as usize;
        let needed = w * h * 4;
        if self.pixels.len() != needed {
            self.pixels = vec![0u8; needed];
        }
        self.crystal.rasterize_rgba(w, h, &mut self.pixels);
        &self.pixels
    }

    /// Pointer to the RGBA8 buffer written by [`Self::render_rgba`].
    pub(crate) fn pixels_ptr(&self) -> *const u8 {
        self.pixels.as_ptr()
    }

    /// Formats live crystal telemetry as JSON into `self.text` and returns it.
    pub fn write_readouts(&mut self) -> &str {
        self.text.clear();
        let st = simbiguity_core::Simulation::state(&self.crystal);
        let (_, beta, gamma) = self.crystal.reiter_params();
        let gg = self.crystal.gravner_griffeath_params();
        let sym_err = self.crystal.rotation_60_max_diff();
        let cond = nakaya_conditions(st.temp_c, st.supersaturation);
        let fp = self.crystal.fingerprint();

        let out = &mut self.text;
        out.push_str("{\"model\":\"");
        out.push_str(st.model.as_str());
        out.push_str("\",\"habit\":\"");
        out.push_str(st.habit.as_str());
        out.push_str("\",\"expected_habit\":\"");
        out.push_str(cond.expected_habit.as_str());
        out.push('"');
        push_kv_u64(out, "step_count", st.step_count);
        push_kv_u64(out, "frozen_cells", st.frozen_cells as u64);
        push_kv_u64(out, "max_radius", st.max_radius.max(0) as u64);
        push_kv_u64(out, "lattice_radius", self.crystal.radius().max(0) as u64);
        push_kv_fixed(out, "fill_ratio", st.fill_ratio, 4);
        push_kv_fixed(out, "c_to_a_ratio", st.c_to_a_ratio, 3);
        push_kv_fixed(out, "symmetry_error", sym_err, 6);
        push_kv_fixed(out, "temp_c", st.temp_c, 2);
        push_kv_fixed(out, "supersaturation", st.supersaturation, 3);
        push_kv_fixed(out, "reiter_beta", beta, 3);
        push_kv_fixed(out, "reiter_gamma", gamma, 4);
        push_kv_fixed(out, "gg_rho", gg.rho, 3);
        push_kv_fixed(out, "gg_beta", gg.beta, 3);
        out.push_str(",\"fingerprint\":\"");
        push_hex_u64(out, fp);
        out.push_str("\"}");
        &self.text
    }

    /// Pointer to the JSON readout buffer written by [`Self::write_readouts`].
    pub(crate) fn text_ptr(&self) -> *const u8 {
        self.text.as_ptr()
    }
}
