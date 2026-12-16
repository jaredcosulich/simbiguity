//! Shared determinism primitives: a canonical byte-wise FNV-1a 64-bit
//! [`Fingerprint`], a snapshot-replay verifier ([`replay_check`]), and a
//! zero-dependency parser/checker for per-bridge `determinism.toml` golden
//! files ([`parse_golden`], [`parse_golden_file`], [`check_golden`]).
//!
//! Every bridge exports `<engine>_det_probe` and `<engine>_det_replay` built
//! on these primitives so native Rust tests and the Node WASM suite compare
//! against the exact same bit-for-bit fingerprint definition.

mod golden;

use core::fmt;

use crate::simulation::{Seconds, Snapshot};

pub use golden::{
    check_golden, parse_golden, parse_golden_file, GoldenCase, GoldenError, GoldenFile,
};

/// Textbook FNV-1a 64-bit offset basis (`0xcbf29ce484222325`).
///
/// A golden file may never record this value because it is the hash of zero
/// bytes and would prove nothing.
pub const FNV_OFFSET_BASIS: u64 = 0xcbf2_9ce4_8422_2325;

/// Textbook FNV-1a 64-bit prime (`0x100000001b3`).
pub const FNV_PRIME: u64 = 0x0100_0000_01b3;

/// Canonical quiet-NaN bit pattern used for `f64` values.
///
/// WebAssembly does not guarantee NaN payload bits across engines or SIMD
/// lanes, so any `f64::is_nan()` hashes as this single bit pattern.
pub const CANONICAL_NAN_BITS: u64 = 0x7ff8_0000_0000_0000;

/// Canonical quiet-NaN bit pattern used for `f32` values.
pub const CANONICAL_F32_NAN_BITS: u32 = 0x7fc0_0000;

/// Incremental, byte-wise FNV-1a 64-bit fingerprint over little-endian bits.
///
/// - **NaNs are canonicalised** to [`CANONICAL_NAN_BITS`] (or
///   [`CANONICAL_F32_NAN_BITS`] for `f32`) so indeterminate NaN payloads never
///   cause false native-vs-WASM mismatches.
/// - **`-0.0` stays distinct from `+0.0`** because sign-bit differences are real
///   numerical divergences that determinism checks should catch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Fingerprint {
    state: u64,
}

impl Default for Fingerprint {
    fn default() -> Self {
        Self::new()
    }
}

impl Fingerprint {
    /// Starts a fresh FNV-1a 64-bit fingerprint at [`FNV_OFFSET_BASIS`].
    pub const fn new() -> Self {
        Self {
            state: FNV_OFFSET_BASIS,
        }
    }

    /// Mixes raw bytes into the fingerprint in order.
    pub fn bytes(&mut self, bytes: &[u8]) -> &mut Self {
        for &b in bytes {
            self.state ^= u64::from(b);
            self.state = self.state.wrapping_mul(FNV_PRIME);
        }
        self
    }

    /// Mixes a single byte into the fingerprint.
    pub fn u8(&mut self, value: u8) -> &mut Self {
        self.bytes(&[value])
    }

    /// Mixes a `u32` as 4 little-endian bytes.
    pub fn u32(&mut self, value: u32) -> &mut Self {
        self.bytes(&value.to_le_bytes())
    }

    /// Mixes an `i32` as 4 little-endian bytes.
    pub fn i32(&mut self, value: i32) -> &mut Self {
        self.bytes(&value.to_le_bytes())
    }

    /// Mixes a `u64` as 8 little-endian bytes.
    pub fn u64(&mut self, value: u64) -> &mut Self {
        self.bytes(&value.to_le_bytes())
    }

    /// Mixes a `usize` as a little-endian `u64` so 32-bit WASM and 64-bit
    /// native hosts always hash identical byte counts.
    pub fn usize(&mut self, value: usize) -> &mut Self {
        self.u64(value as u64)
    }

    /// Mixes an `f32` as 4 little-endian IEEE-754 bytes, canonicalising any NaN
    /// to [`CANONICAL_F32_NAN_BITS`] while preserving `-0.0`.
    pub fn f32(&mut self, value: f32) -> &mut Self {
        let bits = if value.is_nan() {
            CANONICAL_F32_NAN_BITS
        } else {
            value.to_bits()
        };
        self.bytes(&bits.to_le_bytes())
    }

    /// Mixes a slice of `f32` values in order.
    pub fn f32s(&mut self, values: &[f32]) -> &mut Self {
        for &v in values {
            self.f32(v);
        }
        self
    }

    /// Mixes an `f64` as 8 little-endian IEEE-754 bytes, canonicalising any NaN
    /// to [`CANONICAL_NAN_BITS`] while preserving `-0.0`.
    pub fn f64(&mut self, value: f64) -> &mut Self {
        let bits = if value.is_nan() {
            CANONICAL_NAN_BITS
        } else {
            value.to_bits()
        };
        self.bytes(&bits.to_le_bytes())
    }

    /// Mixes a slice of `f64` values in order.
    pub fn f64s(&mut self, values: &[f64]) -> &mut Self {
        for &v in values {
            self.f64(v);
        }
        self
    }

    /// Finishes and returns the 64-bit FNV-1a digest.
    pub const fn finish(self) -> u64 {
        self.state
    }
}

/// Returned by [`replay_check`] when stepping `k` times after `restore` did not
/// reproduce the exact fingerprint from stepping `k` times before `restore`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReplayMismatch {
    /// Fingerprint after stepping `k` times from the original state.
    pub first: u64,
    /// Fingerprint after restoring the snapshot and stepping `k` times again.
    pub second: u64,
}

impl fmt::Display for ReplayMismatch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "snapshot replay mismatch: first run produced {}, restored run produced {}",
            self.first, self.second
        )
    }
}

/// Snapshots `sim`, steps `k` times by `dt` to get a first fingerprint,
/// restores the snapshot, steps `k` times again, and verifies the two
/// fingerprints match bit-for-bit.
///
/// Returns `Ok(fingerprint)` when both runs match, or `Err(ReplayMismatch)` if
/// any state (such as RNG state) was omitted from the snapshot.
pub fn replay_check<S: Snapshot>(
    sim: &mut S,
    dt: Seconds,
    k: u32,
    fp: impl Fn(&S) -> u64,
) -> Result<u64, ReplayMismatch> {
    let saved = sim.snapshot();
    for _ in 0..k {
        sim.step(dt);
    }
    let first = fp(sim);
    sim.restore(&saved);
    for _ in 0..k {
        sim.step(dt);
    }
    let second = fp(sim);
    if first == second {
        Ok(second)
    } else {
        Err(ReplayMismatch { first, second })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Rng, Simulation};

    #[derive(Clone)]
    struct Noisy {
        value: f64,
        push: f64,
        rng: Rng,
    }

    impl Simulation for Noisy {
        type State = f64;
        type Input = f64;
        fn step(&mut self, dt: Seconds) {
            self.value += (self.push + self.rng.normal()) * dt.get();
        }
        fn apply(&mut self, input: f64) {
            self.push = input;
        }
        fn state(&self) -> &f64 {
            &self.value
        }
    }

    impl Snapshot for Noisy {
        type Snapshot = Noisy;
        fn snapshot(&self) -> Noisy {
            self.clone()
        }
        fn restore(&mut self, s: &Noisy) {
            *self = s.clone();
        }
    }

    struct BrokenNoisy {
        value: f64,
        push: f64,
        rng: Rng,
    }

    impl Simulation for BrokenNoisy {
        type State = f64;
        type Input = f64;
        fn step(&mut self, dt: Seconds) {
            self.value += (self.push + self.rng.normal()) * dt.get();
        }
        fn apply(&mut self, input: f64) {
            self.push = input;
        }
        fn state(&self) -> &f64 {
            &self.value
        }
    }

    impl Snapshot for BrokenNoisy {
        type Snapshot = (f64, f64);
        fn snapshot(&self) -> (f64, f64) {
            (self.value, self.push)
        }
        fn restore(&mut self, s: &(f64, f64)) {
            self.value = s.0;
            self.push = s.1;
            // Deliberately omits `self.rng` to prove replay_check catches it.
        }
    }

    /// An empty Fingerprint equals the textbook FNV-1a 64-bit offset basis
    /// (`0xcbf29ce484222325` = `14695981039346656037`).
    #[test]
    fn fingerprint_of_empty_input_is_fnv_offset_basis() {
        assert_eq!(Fingerprint::new().finish(), 14_695_981_039_346_656_037);
        assert_eq!(Fingerprint::default().finish(), FNV_OFFSET_BASIS);
    }

    /// Hashing ASCII `"a"` matches the published FNV-1a 64-bit test vector
    /// (`0xaf63dc4c8601ec8c` = `12638187200555641996`).
    #[test]
    fn fingerprint_of_ascii_a_matches_fnv_vector() {
        let mut fp = Fingerprint::new();
        fp.bytes(b"a");
        assert_eq!(fp.finish(), 12_638_187_200_555_641_996);
    }

    /// Different NaN payloads collapse to a single canonical fingerprint (count
    /// of distinct hashes is 1), while `+0.0` and `-0.0` stay distinct so real
    /// sign-bit divergences are never hidden.
    #[test]
    fn fingerprint_canonicalises_nan_but_not_negative_zero() {
        let nan_a = f64::from_bits(0x7ff8_0000_0000_0000);
        let nan_b = f64::from_bits(0x7ff8_0000_0000_0001);
        let mut fp_a = Fingerprint::new();
        fp_a.f64(nan_a);
        let mut fp_b = Fingerprint::new();
        fp_b.f64(nan_b);
        let distinct_nan_hashes = if fp_a.finish() == fp_b.finish() { 1 } else { 2 };
        assert_eq!(distinct_nan_hashes, 1);

        let mut fp_pos = Fingerprint::new();
        fp_pos.f64(0.0_f64);
        let mut fp_neg = Fingerprint::new();
        fp_neg.f64(-0.0_f64);
        assert_ne!(fp_pos.finish(), fp_neg.finish());
    }

    /// Mixing scalar primitives (`u8`, `u32`, `i32`, `u64`, `usize`, `f32`,
    /// `f32s`, `f64s`) hashes canonical little-endian bytes and canonicalises
    /// `f32` NaN payloads identically across platforms.
    #[test]
    fn fingerprint_scalar_and_slice_mixers_match_byte_encoding() {
        let mut a = Fingerprint::new();
        a.u8(7)
            .u32(42)
            .i32(-3)
            .u64(99)
            .usize(12)
            .f32s(&[1.5, f32::from_bits(0x7fc0_0001)])
            .f64s(&[-0.25, 2.0]);

        let mut b = Fingerprint::new();
        b.bytes(&[7])
            .bytes(&42u32.to_le_bytes())
            .bytes(&(-3i32).to_le_bytes())
            .bytes(&99u64.to_le_bytes())
            .bytes(&12u64.to_le_bytes())
            .bytes(&1.5f32.to_bits().to_le_bytes())
            .bytes(&CANONICAL_F32_NAN_BITS.to_le_bytes())
            .bytes(&(-0.25f64).to_bits().to_le_bytes())
            .bytes(&2.0f64.to_bits().to_le_bytes());
        assert_eq!(a.finish(), b.finish());
    }

    /// Leaving RNG state out of a Snapshot causes `replay_check` to return
    /// `Err(ReplayMismatch)`, while a complete Snapshot passes with a matching
    /// non-zero fingerprint.
    #[test]
    fn replay_check_detects_rng_left_out_of_snapshot() {
        let mut good = Noisy {
            value: 0.0,
            push: 2.0,
            rng: Rng::new(9),
        };
        let good_fp = replay_check(&mut good, Seconds(0.01), 25, |s| {
            let mut fp = Fingerprint::new();
            fp.f64(*s.state());
            fp.finish()
        });
        assert!(good_fp.is_ok());

        let mut broken = BrokenNoisy {
            value: 0.0,
            push: 2.0,
            rng: Rng::new(9),
        };
        let err = replay_check(&mut broken, Seconds(0.01), 25, |s| {
            let mut fp = Fingerprint::new();
            fp.f64(*s.state());
            fp.finish()
        });
        let mismatches = usize::from(err.is_err());
        assert!(mismatches >= 1);
        assert!(alloc::format!("{}", err.unwrap_err()).contains("snapshot replay mismatch"));
    }
}
