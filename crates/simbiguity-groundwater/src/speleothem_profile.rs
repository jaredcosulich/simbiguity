//! Lathe-ready `[radius_m, y_m]` profile generators for ceiling stalactites
//! and floor stalagmites.

use alloc::vec::Vec;

use simbiguity_math::float;

/// Number of profile samples produced for an active speleothem (`steps + 3`).
pub(crate) const PROFILE_CAPACITY: usize = 15;

/// Populates `out` with a bottom-to-top `[radius_m, y_m]` profile for a
/// ceiling stalactite hanging from `y = 0` down to its tip at `y = -length_m`.
pub(crate) fn fill_stalactite_profile(
    length_m: f64,
    straw_radius_m: f64,
    base_radius_m: f64,
    out: &mut Vec<[f64; 2]>,
) {
    out.clear();
    if length_m <= 1e-4 {
        out.push([0.0, 0.0]);
        out.push([straw_radius_m, 0.0]);
        return;
    }
    let steps = 12usize;
    out.reserve(steps + 3);
    out.push([0.0, -length_m]);
    for k in 0..=steps {
        let s = k as f64 / steps as f64; // 0 at tip -> 1 at ceiling
        let y = -length_m * (1.0 - s);
        let ripple = 1.0 + 0.05 * float::sin(s * 18.0);
        let taper = float::powf(s, 1.35);
        let r = (straw_radius_m + (base_radius_m - straw_radius_m) * taper) * ripple;
        out.push([r.max(0.002), y]);
    }
    out.push([0.0, 0.0]);
}

/// Populates `out` with a bottom-to-top `[radius_m, y_m]` profile for a floor
/// stalagmite rising from `y = 0` up to its rounded dome apex at `y = height_m`.
pub(crate) fn fill_stalagmite_profile(height_m: f64, eq_radius_m: f64, out: &mut Vec<[f64; 2]>) {
    out.clear();
    if height_m <= 1e-4 {
        out.push([0.0, 0.0]);
        out.push([eq_radius_m, 0.0]);
        return;
    }
    let steps = 12usize;
    out.reserve(steps + 3);
    out.push([0.0, 0.0]);
    for k in 0..=steps {
        let s = k as f64 / steps as f64; // 0 at floor -> 1 at rounded dome tip
        let y = height_m * s;
        let apron = 1.0 + 0.35 * float::exp(-s * 6.0);
        let dome = if s > 0.8 {
            let u = (s - 0.8) / 0.2;
            float::sqrt((1.0 - u * u).max(0.0))
        } else {
            1.0
        };
        let ripple = 1.0 + 0.03 * float::sin(s * 22.0);
        let r = eq_radius_m * apron * dome * ripple;
        out.push([r.max(0.0), y]);
    }
    out.push([0.0, height_m]);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifies in-place stalactite and stalagmite profile builders reuse
    /// preallocated buffer capacity when transitioning from stub to grown shape.
    #[test]
    fn fill_profiles_reuse_preallocated_capacity() {
        let mut pts = Vec::with_capacity(PROFILE_CAPACITY);
        let ptr = pts.as_ptr();
        fill_stalactite_profile(0.0, 0.005, 0.005, &mut pts);
        assert_eq!(pts.len(), 2);
        fill_stalactite_profile(0.5, 0.005, 0.06, &mut pts);
        assert_eq!(pts.len(), PROFILE_CAPACITY);
        assert_eq!(pts.as_ptr(), ptr);

        fill_stalagmite_profile(0.0, 0.03, &mut pts);
        assert_eq!(pts.len(), 2);
        fill_stalagmite_profile(0.4, 0.05, &mut pts);
        assert_eq!(pts.len(), PROFILE_CAPACITY);
        assert_eq!(pts.as_ptr(), ptr);
    }
}
