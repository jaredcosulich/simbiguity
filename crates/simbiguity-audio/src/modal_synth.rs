//! Time-domain modal resonator synthesis: impulse-excited ringing and
//! continuous-input driving.
//!
//! Impulse ringing steps each mode across [`RING_TILE`]-sample blocks using
//! four-lane complex-phasor rotations (`w⁴, w⁸`) with exact `f64` boundary
//! re-seeding (`w^RING_TILE`) and a `-120 dB` peak-relative audible cutoff.
//! Native targets pair full-tile modes in [`simbiguity_math::F32x4`] for
//! sub-0.2 ms synthesis while `wasm32` executes the exact same per-mode
//! arithmetic in a compact scalar loop; a unit test verifies 0 differing bits
//! between the two paths.

use alloc::vec::Vec;
use simbiguity_math::float::{exp, ln, sin_cos};
#[cfg(any(test, not(target_arch = "wasm32")))]
use simbiguity_math::F32x4;

use crate::error::{positive, AudioError};
use crate::modal::Mode;

const PI: f64 = core::f64::consts::PI;
const TAU: f64 = core::f64::consts::TAU;
const LN_1000: f64 = 6.907_755_278_982_137;

/// Block length (samples) between exact `f64` phasor re-seeds in [`ring`].
/// Must be a power of two (512 = 2⁹) divisible by 8 so `w^RING_TILE` is
/// computed by repeated squaring and 8-sample stepping aligns cleanly.
const RING_TILE: usize = 512;
#[cfg(any(test, not(target_arch = "wasm32")))]
const RING_TILE_VECS: usize = RING_TILE / 4;

/// One resonator per mode, ringing from rest (used by continuous [`drive`]).
struct Resonator {
    a1: f64,
    a2: f64,
    y1: f64,
    y2: f64,
}

impl Resonator {
    /// A resonator for `mode` at `sample_rate`: `y[n] = a1·y[n−1] − a2·y[n−2]`
    /// with `a1 = 2r·cos θ`, `a2 = r²`, `r = e^(−π·f·η/sr)`, `θ = 2π·f/sr`.
    fn new(mode: &Mode, sample_rate: f64) -> (Resonator, f64, f64) {
        let r = exp(-PI * mode.frequency * mode.loss_factor / sample_rate);
        let (s, c) = sin_cos(TAU * mode.frequency / sample_rate);
        (
            Resonator {
                a1: 2.0 * r * c,
                a2: r * r,
                y1: 0.0,
                y2: 0.0,
            },
            r,
            s,
        )
    }

    fn step(&mut self, input: f64) -> f64 {
        let y = self.a1 * self.y1 - self.a2 * self.y2 + input;
        self.y2 = self.y1;
        self.y1 = y;
        y
    }
}

/// Complex multiplication `(a + bi)(c + di)` in IEEE-754 `f64`.
fn cmul(a: (f64, f64), b: (f64, f64)) -> (f64, f64) {
    (a.0 * b.0 - a.1 * b.1, a.0 * b.1 + a.1 * b.0)
}

/// One active modal phasor stepped across [`RING_TILE`]-sample blocks.
struct ActiveMode {
    c1: f64,
    s1: f64,
    c4: f32,
    s4: f32,
    c8: f32,
    s8: f32,
    tile_c: f64,
    tile_s: f64,
    re: f64,
    im: f64,
    #[cfg(any(test, not(target_arch = "wasm32")))]
    len: usize,
}

impl ActiveMode {
    fn new(mode: &Mode, amp: f64, #[allow(unused_variables)] len: usize, sr: f64) -> Self {
        let r = exp(-PI * mode.frequency * mode.loss_factor / sr);
        let (s, c) = sin_cos(TAU * mode.frequency / sr);
        let w1 = (r * c, r * s);
        // Repeated squaring: step 0->w2, 1->w4, 2->w8, ..., 8->w512.
        let mut w = w1;
        let mut w4 = w1;
        let mut w8 = w1;
        for step in 0..9u8 {
            w = cmul(w, w);
            if step == 1 {
                w4 = w;
            }
            if step == 2 {
                w8 = w;
            }
        }
        Self {
            c1: w1.0,
            s1: w1.1,
            c4: w4.0 as f32,
            s4: w4.1 as f32,
            c8: w8.0 as f32,
            s8: w8.1 as f32,
            tile_c: w.0,
            tile_s: w.1,
            re: amp,
            im: 0.0,
            #[cfg(any(test, not(target_arch = "wasm32")))]
            len,
        }
    }

    #[cfg(any(test, not(target_arch = "wasm32")))]
    fn seed_quad(&self) -> (F32x4, F32x4) {
        let (c1, s1) = (self.c1, self.s1);
        let (x0, y0) = (self.re, self.im);
        let (x1, y1) = (c1 * x0 - s1 * y0, s1 * x0 + c1 * y0);
        let (x2, y2) = (c1 * x1 - s1 * y1, s1 * x1 + c1 * y1);
        let (x3, y3) = (c1 * x2 - s1 * y2, s1 * x2 + c1 * y2);
        (
            F32x4::new(x0 as f32, x1 as f32, x2 as f32, x3 as f32),
            F32x4::new(y0 as f32, y1 as f32, y2 as f32, y3 as f32),
        )
    }

    fn advance_tile(&mut self) {
        let (re, im) = cmul((self.re, self.im), (self.tile_c, self.tile_s));
        self.re = re;
        self.im = im;
    }

    fn step_scalar(&self, dst: &mut [f32]) {
        let (c1, s1) = (self.c1, self.s1);
        let (mut x, mut y) = (self.re, self.im);
        for slot in dst {
            *slot += y as f32;
            let nx = c1 * x - s1 * y;
            let ny = s1 * x + c1 * y;
            x = nx;
            y = ny;
        }
    }
}

/// Samples until `mode` starting at `amp` falls 120 dB (1e-6) below the
/// strike's peak mode amplitude `max_amp`. Scale-invariant in `(amp, max_amp)`
/// so [`crate::contact::strike`] remains strictly linear in impulse.
fn audible_samples_scaled(mode: &Mode, amp: f64, max_amp: f64, sr: f64) -> usize {
    let ratio = amp.abs() / max_amp;
    if ratio <= 1.0e-6 {
        return 0;
    }
    match mode.t60() {
        Ok(t) => (((2.0 + ln(ratio) / LN_1000) * t * sr) as usize).max(2),
        Err(_) => usize::MAX,
    }
}

/// Peak non-aliased mode amplitude for scale-invariant tail trimming.
fn max_audible_amplitude(modes: &[Mode], amplitudes: &[f64], sr: f64) -> f64 {
    let mut max_amp = 0.0_f64;
    for (mode, &amp) in modes.iter().zip(amplitudes) {
        if !aliases(mode, sr) {
            max_amp = max_amp.max(amp.abs());
        }
    }
    max_amp
}

/// Compact per-mode synthesis path used on `wasm32` (and cross-checked for
/// bit-identity against the native SIMD path in unit tests).
#[cfg(any(test, target_arch = "wasm32"))]
fn ring_compact(modes: &[Mode], amplitudes: &[f64], out: &mut [f32], sr: f64) {
    let n = out.len();
    let max_amp = max_audible_amplitude(modes, amplitudes, sr);
    if max_amp == 0.0 {
        return;
    }
    for (mode, &amp) in modes.iter().zip(amplitudes) {
        if aliases(mode, sr) || amp == 0.0 {
            continue;
        }
        let len = audible_samples_scaled(mode, amp, max_amp, sr).min(n);
        if len <= 1 {
            continue;
        }
        let mut m = ActiveMode::new(mode, amp, len, sr);
        let mut tiles = out[..len].chunks_exact_mut(RING_TILE);
        for block in &mut tiles {
            let (mut sx, mut sy) = (m.re, m.im);
            m.advance_tile();
            for k in 0..4usize {
                let (mut x, mut y) = (sx as f32, sy as f32);
                let nx0 = m.c1 * sx - m.s1 * sy;
                let ny0 = m.s1 * sx + m.c1 * sy;
                sx = nx0;
                sy = ny0;
                for pair in block.chunks_exact_mut(8) {
                    pair[k] += y;
                    pair[k + 4] += m.s4 * x + m.c4 * y;
                    let nx = m.c8 * x - m.s8 * y;
                    let ny = m.s8 * x + m.c8 * y;
                    x = nx;
                    y = ny;
                }
            }
        }
        m.step_scalar(tiles.into_remainder());
    }
}

/// Steps two full-tile modes together in [`F32x4`], preserving exact
/// left-to-right per-mode `f32` addition order (`(t + y0) + y1`).
#[cfg(any(test, not(target_arch = "wasm32")))]
fn step_pair_tile(m0: &mut ActiveMode, m1: &mut ActiveMode, tile: &mut [F32x4; RING_TILE_VECS]) {
    let (mut x0, mut y0) = m0.seed_quad();
    let (mut x1, mut y1) = m1.seed_quad();
    m0.advance_tile();
    m1.advance_tile();

    let c4_0 = F32x4::splat(m0.c4);
    let s4_0 = F32x4::splat(m0.s4);
    let c8_0 = F32x4::splat(m0.c8);
    let s8_0 = F32x4::splat(m0.s8);

    let c4_1 = F32x4::splat(m1.c4);
    let s4_1 = F32x4::splat(m1.s4);
    let c8_1 = F32x4::splat(m1.c8);
    let s8_1 = F32x4::splat(m1.s8);

    for pair in tile.chunks_exact_mut(2) {
        if let [t0, t1] = pair {
            let v1_0 = s4_0 * x0 + c4_0 * y0;
            let v1_1 = s4_1 * x1 + c4_1 * y1;
            *t0 += y0;
            *t0 += y1;
            *t1 += v1_0;
            *t1 += v1_1;
            let nx0 = c8_0 * x0 - s8_0 * y0;
            let ny0 = s8_0 * x0 + c8_0 * y0;
            let nx1 = c8_1 * x1 - s8_1 * y1;
            let ny1 = s8_1 * x1 + c8_1 * y1;
            x0 = nx0;
            y0 = ny0;
            x1 = nx1;
            y1 = ny1;
        }
    }
}

/// Steps one full-tile mode in [`F32x4`].
#[cfg(any(test, not(target_arch = "wasm32")))]
fn step_single_tile(m: &mut ActiveMode, tile: &mut [F32x4; RING_TILE_VECS]) {
    let (mut x, mut y) = m.seed_quad();
    m.advance_tile();
    let c4 = F32x4::splat(m.c4);
    let s4 = F32x4::splat(m.s4);
    let c8 = F32x4::splat(m.c8);
    let s8 = F32x4::splat(m.s8);
    for pair in tile.chunks_exact_mut(2) {
        if let [t0, t1] = pair {
            *t0 += y;
            *t1 += s4 * x + c4 * y;
            let nx = c8 * x - s8 * y;
            let ny = s8 * x + c8 * y;
            x = nx;
            y = ny;
        }
    }
}

/// Native L1-tiled [`F32x4`] synthesis path, bit-identical to
/// [`ring_compact`] because modes are stepped in input order with identical
/// left-to-right `f32` accumulation.
#[cfg(any(test, not(target_arch = "wasm32")))]
fn ring_simd(modes: &[Mode], amplitudes: &[f64], out: &mut [f32], sr: f64) {
    let n = out.len();
    let max_amp = max_audible_amplitude(modes, amplitudes, sr);
    if max_amp == 0.0 {
        return;
    }
    let mut active = Vec::with_capacity(modes.len());
    for (mode, &amp) in modes.iter().zip(amplitudes) {
        if aliases(mode, sr) || amp == 0.0 {
            continue;
        }
        let len = audible_samples_scaled(mode, amp, max_amp, sr).min(n);
        if len > 1 {
            active.push(ActiveMode::new(mode, amp, len, sr));
        }
    }

    let mut tile = [F32x4::splat(0.0); RING_TILE_VECS];
    let mut start = 0usize;
    for dst in out.chunks_mut(RING_TILE) {
        if active.is_empty() {
            break;
        }
        let end = start + dst.len();
        if dst.len() == RING_TILE {
            tile.fill(F32x4::splat(0.0));
            let mut in_tile = true;
            let mut i = 0usize;
            while i < active.len() {
                if active[i].len >= end {
                    if !in_tile {
                        load_tile(dst, &mut tile);
                        in_tile = true;
                    }
                    if i + 1 < active.len() && active[i + 1].len >= end {
                        let (left, right) = active.split_at_mut(i + 1);
                        step_pair_tile(&mut left[i], &mut right[0], &mut tile);
                        i += 2;
                    } else {
                        step_single_tile(&mut active[i], &mut tile);
                        i += 1;
                    }
                } else {
                    if in_tile {
                        write_tile(&tile, dst);
                        in_tile = false;
                    }
                    let take = (active[i].len - start).min(dst.len());
                    active[i].step_scalar(&mut dst[..take]);
                    i += 1;
                }
            }
            if in_tile {
                write_tile(&tile, dst);
            }
            active.retain(|m| m.len >= end);
        } else {
            for m in &active {
                let take = (m.len - start).min(dst.len());
                m.step_scalar(&mut dst[..take]);
            }
            active.clear();
        }
        start = end;
    }
}

/// Loads `dst` into packed 4-sample [`F32x4`] tile vectors.
#[cfg(any(test, not(target_arch = "wasm32")))]
fn load_tile(dst: &[f32], tile: &mut [F32x4; RING_TILE_VECS]) {
    for (in4, v) in dst.chunks_exact(4).zip(tile.iter_mut()) {
        if let [d0, d1, d2, d3] = *in4 {
            *v = F32x4::new(d0, d1, d2, d3);
        }
    }
}

/// Stores a full [`RING_TILE`] from packed 4-sample [`F32x4`] vectors into
/// `dst`.
#[cfg(any(test, not(target_arch = "wasm32")))]
fn write_tile(tile: &[F32x4; RING_TILE_VECS], dst: &mut [f32]) {
    for (out4, v) in dst.chunks_exact_mut(4).zip(tile.iter()) {
        if let [d0, d1, d2, d3] = out4 {
            let [v0, v1, v2, v3] = v.to_array();
            *d0 = v0;
            *d1 = v1;
            *d2 = v2;
            *d3 = v3;
        }
    }
}

/// `seconds` of `modes` ringing after an ideal tap that gives mode `k` the
/// starting amplitude `amplitudes[k]`, at `sample_rate`.
///
/// Mode `k` contributes `amplitudes[k] · e^(−π·f·η·t) · sin(2π·f·t)`; modes
/// at or above 45% of the sample rate are skipped because they cannot be
/// represented (they would alias to a wrong, lower pitch).
pub fn ring(
    modes: &[Mode],
    amplitudes: &[f64],
    seconds: f64,
    sample_rate: f64,
) -> Result<Vec<f32>, AudioError> {
    let sr = positive(sample_rate, "sample rate")?;
    let secs = positive(seconds, "duration")?;
    if amplitudes.len() != modes.len() {
        return Err(AudioError::InvalidParameter("one amplitude per mode"));
    }
    let n = (secs * sr) as usize;
    let mut out = alloc::vec![0.0_f32; n];
    if n <= 1 {
        return Ok(out);
    }
    #[cfg(target_arch = "wasm32")]
    ring_compact(modes, amplitudes, &mut out, sr);
    #[cfg(not(target_arch = "wasm32"))]
    ring_simd(modes, amplitudes, &mut out, sr);
    Ok(out)
}

/// Whether `mode` is too high to represent at `sample_rate`: at or above
/// 45% of it, just under the Nyquist limit of half, it would alias to a
/// wrong, lower pitch.
pub(crate) fn aliases(mode: &Mode, sample_rate: f64) -> bool {
    mode.frequency >= 0.45 * sample_rate
}

/// How many samples `mode` needs before it is inaudible: two T60s, 120 dB
/// down, and never fewer than 2 (so the starting kick at sample 1 lands).
/// A mode that never decays (zero loss) rings for the whole buffer.
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn audible_samples(mode: &Mode, sample_rate: f64) -> usize {
    match mode.t60() {
        Ok(t) => ((2.0 * t * sample_rate) as usize).max(2),
        Err(_) => usize::MAX,
    }
}

/// The mixed `f64` accumulator as the `f32` samples the page plays.
pub(crate) fn to_f32(acc: Vec<f64>) -> Vec<f32> {
    acc.into_iter().map(|x| x as f32).collect()
}

/// `input` copied into a buffer of exactly `n` samples, zero-padded or cut.
pub(crate) fn zero_padded(input: &[f64], n: usize) -> Vec<f64> {
    let mut padded = alloc::vec![0.0; n];
    for (slot, &x) in padded.iter_mut().zip(input) {
        *slot = x;
    }
    padded
}

/// `seconds` of `modes` driven by an arbitrary `input` signal (one sample
/// per output sample; it is treated as zero once it runs out) at
/// `sample_rate`. Each mode is a resonator whose input is scaled by its
/// gain times `2·(1 − r)·sin θ`, so every mode's peak response to a steady
/// sine at its own frequency is roughly its gain, however high it is and
/// however long it rings. Used for rolling and scraping, where the surface
/// keeps pushing.
pub fn drive(
    modes: &[Mode],
    input: &[f64],
    seconds: f64,
    sample_rate: f64,
) -> Result<Vec<f32>, AudioError> {
    let secs = positive(seconds, "duration")?;
    let n = (secs * positive(sample_rate, "sample rate")?) as usize;
    drive_moving(
        modes,
        &zero_padded(input, n),
        |k, _| modes[k].gain,
        sample_rate,
    )
}

/// Like [`drive`], but the contact moves while it pushes, so each mode's
/// gain changes over time: `gain_at(k, i)` is mode `k`'s shape at the
/// contact point during sample `i`. The output is as long as `input`.
///
/// A ball rolling across a box floor drives the box's modes most strongly
/// near their antinodes and not at all over their nodes, so the colour of
/// the rumble follows the ball.
pub fn drive_moving(
    modes: &[Mode],
    input: &[f64],
    gain_at: impl Fn(usize, usize) -> f64,
    sample_rate: f64,
) -> Result<Vec<f32>, AudioError> {
    let sr = positive(sample_rate, "sample rate")?;
    let mut acc = alloc::vec![0.0_f64; input.len()];
    for (k, mode) in modes.iter().enumerate() {
        if aliases(mode, sr) {
            continue;
        }
        let (mut res, r, s) = Resonator::new(mode, sr);
        let scale = 2.0 * (1.0 - r) * s;
        for (i, (slot, &x)) in acc.iter_mut().zip(input).enumerate() {
            *slot += res.step(gain_at(k, i) * scale * x);
        }
    }
    Ok(to_f32(acc))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR: f64 = 44_100.0;

    fn sample_mode(frequency: f64, loss_factor: f64) -> Mode {
        Mode {
            frequency,
            loss_factor,
            gain: 1.0,
        }
    }

    fn reference_ring(modes: &[Mode], amplitudes: &[f64], n: usize, sr: f64) -> Vec<f32> {
        let mut acc = alloc::vec![0.0_f64; n];
        for (mode, &amp) in modes.iter().zip(amplitudes) {
            if aliases(mode, sr) || amp == 0.0 {
                continue;
            }
            let (mut res, r, s) = Resonator::new(mode, sr);
            let kick = amp * r * s;
            let len = audible_samples(mode, sr).min(n);
            for (i, slot) in acc.iter_mut().take(len).enumerate() {
                *slot += res.step(if i == 1 { kick } else { 0.0 });
            }
        }
        to_f32(acc)
    }

    /// `audible_samples_scaled` preserves full two-T60 duration at peak
    /// amplitude, skips modes below -120 dB relative to peak, and scales
    /// intermediate modes proportionally while leaving lossless modes uncapped.
    #[test]
    fn prepare_active_modes_filters_and_sorts_descending() {
        let m = sample_mode(1000.0, 0.02);
        let full = audible_samples(&m, SR);
        assert_eq!(audible_samples_scaled(&m, 0.8, 0.8, SR), full);
        assert_eq!(audible_samples_scaled(&m, 1.0e-7, 1.0, SR), 0);
        let quiet = audible_samples_scaled(&m, 1.0e-3, 1.0, SR);
        assert!(
            quiet > full / 3 && quiet < full * 2 / 3,
            "{quiet} vs {full}"
        );
        let lossless = sample_mode(440.0, 0.0);
        assert_eq!(audible_samples_scaled(&lossless, 0.5, 1.0, SR), usize::MAX);
        assert_eq!(
            max_audible_amplitude(&[sample_mode(20_000.0, 0.01), m], &[5.0, -0.4], SR),
            0.4
        );
    }

    /// `step_pair_tile`, `step_single_tile`, `ActiveMode::step_scalar`, and
    /// `write_tile` match naive scalar `Resonator` stepping across both full
    /// 512-sample tiles and short odd-length tails.
    #[test]
    fn step_tile_helpers_match_scalar_resonator_for_odd_and_even_lengths() {
        let m_a = sample_mode(440.0, 0.01);
        let m_b = sample_mode(1180.0, 0.015);
        let m_c = sample_mode(2310.0, 0.02);

        let want_full = reference_ring(&[m_a, m_b, m_c], &[0.9, -0.4, 0.7], RING_TILE, SR);
        let mut a = ActiveMode::new(&m_a, 0.9, RING_TILE, SR);
        let mut b = ActiveMode::new(&m_b, -0.4, RING_TILE, SR);
        let mut c = ActiveMode::new(&m_c, 0.7, RING_TILE, SR);
        let mut tile = [F32x4::splat(0.0); RING_TILE_VECS];
        step_pair_tile(&mut a, &mut b, &mut tile);
        step_single_tile(&mut c, &mut tile);
        let mut got_full = alloc::vec![0.0_f32; RING_TILE];
        write_tile(&tile, &mut got_full);
        for (i, (&g, &w)) in got_full.iter().zip(&want_full).enumerate() {
            assert!((g - w).abs() <= 1e-5, "full sample {i}: got {g} want {w}");
        }

        let n_odd = 37usize;
        let want_odd = reference_ring(&[m_a, m_b], &[0.9, -0.4], n_odd, SR);
        let a_odd = ActiveMode::new(&m_a, 0.9, n_odd, SR);
        let b_odd = ActiveMode::new(&m_b, -0.4, n_odd, SR);
        let mut got_odd = alloc::vec![0.0_f32; n_odd];
        a_odd.step_scalar(&mut got_odd);
        b_odd.step_scalar(&mut got_odd);
        for (i, (&g, &w)) in got_odd.iter().zip(&want_odd).enumerate() {
            assert!((g - w).abs() <= 1e-5, "odd sample {i}: got {g} want {w}");
        }
    }

    /// `ring_simd` and `ring_compact` produce bit-for-bit identical `f32`
    /// samples across mixed long/short modes (including modes ending mid-tile),
    /// ensuring native Rust and `wasm32` builds share identical fingerprints.
    #[test]
    fn step_tile_modes_truncates_modes_ending_mid_tile() {
        let modes = [
            sample_mode(220.0, 0.005),
            sample_mode(4000.0, 0.5),
            sample_mode(520.0, 0.01),
            sample_mode(1800.0, 0.08),
            sample_mode(880.0, 0.015),
        ];
        let amps = [0.8, 0.6, -0.5, 0.35, -0.25];
        for n in [37usize, 511, 512, 1024, 2051] {
            let mut fast = alloc::vec![0.0_f32; n];
            let mut compact = alloc::vec![0.0_f32; n];
            ring_simd(&modes, &amps, &mut fast, SR);
            ring_compact(&modes, &amps, &mut compact, SR);
            let differing = fast
                .iter()
                .zip(&compact)
                .filter(|(a, b)| a.to_bits() != b.to_bits())
                .count();
            assert_eq!(differing, 0, "n={n}: {differing} differing bits");
        }
    }

    /// `ring` matches naive scalar resonator synthesis across edge-case
    /// buffer lengths (`0`, `1`, `2`, `3`, odd multi-tile lengths) and
    /// 1/2/3/5-mode counts, including modes that expire mid-tile.
    #[test]
    fn ring_matches_scalar_reference_across_edge_cases() {
        let base_modes = [
            sample_mode(180.0, 0.008),
            sample_mode(520.0, 0.012),
            sample_mode(1350.0, 0.03),
            sample_mode(3200.0, 0.12),
            sample_mode(6400.0, 0.35),
        ];
        let base_amps = [1.0, -0.6, 0.45, -0.3, 0.25];

        // Sub-sample and very short durations.
        assert!(ring(&base_modes, &base_amps, 0.2 / SR, SR)
            .unwrap()
            .is_empty());
        assert_eq!(
            ring(&base_modes, &base_amps, 1.5 / SR, SR).unwrap(),
            [0.0_f32]
        );
        for samples in [2usize, 3, 5, 19, 511, 513, 1029, 2051] {
            let secs = (samples as f64 + 0.1) / SR;
            for count in [1usize, 2, 3, 5] {
                let got = ring(&base_modes[..count], &base_amps[..count], secs, SR).unwrap();
                let want = reference_ring(&base_modes[..count], &base_amps[..count], samples, SR);
                assert_eq!(got.len(), samples);
                for (i, (&g, &w)) in got.iter().zip(&want).enumerate() {
                    assert!(
                        (g - w).abs() <= 1e-5,
                        "count={count} len={samples} sample={i}: got {g} want {w}"
                    );
                }
            }
        }
    }
}
