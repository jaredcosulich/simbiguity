//! Compact binary Yale Bright Star Catalogue (magnitude ≤ 4.0, 518 stars,
//! 4 bytes per star = 2,072 bytes, pre-sorted brightest first) for bridges
//! that render a star dome without needing star names or ASCII parsing.
//!
//! Packed little-endian `u32` layout per record:
//! - bits  `0..12`: J2000 right ascension in `360° / 4096` steps (≤ 0.044° error)
//! - bits `12..23`: J2000 declination in `180° / 2047` steps (≤ 0.044° error)
//! - bits `23..32`: `(visual_magnitude + 2.0) * 50` (≤ 0.01 mag error)

use alloc::vec::Vec;

use crate::coords::{equatorial_to_horizontal, greenwich_sidereal_time, Equatorial, Horizontal};
use crate::stars::precess_from_j2000;
use crate::sun::Place;

/// Compact binary bright-star table generated from `data/bright-stars.txt`,
/// pre-sorted by ascending visual magnitude (brightest first).
pub const COMPACT_CATALOG: &[u8] = include_bytes!("../data/bright-stars.bin");

const RECORD_BYTES: usize = 4;

/// Decodes one 4-byte compact star record into `(j2000, magnitude)`.
#[inline]
fn decode_record(rec: &[u8]) -> (Equatorial, f64) {
    let packed = u32::from_le_bytes([rec[0], rec[1], rec[2], rec[3]]);
    let ra_q = packed & 0x0FFF;
    let dec_q = (packed >> 12) & 0x07FF;
    let mag_q = (packed >> 23) & 0x01FF;
    let eq = Equatorial {
        right_ascension: f64::from(ra_q) * (360.0 / 4096.0),
        declination: f64::from(dec_q) * (180.0 / 2047.0) - 90.0,
    };
    (eq, f64::from(mag_q) * 0.02 - 2.0)
}

/// Visits every bright star with `magnitude <= max_magnitude` that sits
/// above `min_altitude_deg` over `place` at Julian day `jd` (UT), calling
/// `visit(horizontal, magnitude)` in brightest-first order without allocating.
#[inline(never)]
pub fn for_each_visible_star(
    jd: f64,
    place: &Place,
    max_magnitude: f64,
    min_altitude_deg: f64,
    visit: &mut dyn FnMut(Horizontal, f64),
) {
    if !jd.is_finite() || !max_magnitude.is_finite() {
        return;
    }
    let gst = greenwich_sidereal_time(jd);
    for rec in COMPACT_CATALOG.chunks_exact(RECORD_BYTES) {
        let (j2000, magnitude) = decode_record(rec);
        if magnitude > max_magnitude {
            break;
        }
        let eq = precess_from_j2000(&j2000, jd);
        let horiz = equatorial_to_horizontal(&eq, place, gst);
        if horiz.altitude > min_altitude_deg {
            visit(horiz, magnitude);
        }
    }
}

/// Evaluates every bright star with `magnitude <= max_magnitude` that sits
/// above `min_altitude_deg` over `place` at Julian day `jd` (UT), returning
/// `(horizontal, magnitude)` pairs in brightest-first order.
///
/// Uses the pre-sorted [`COMPACT_CATALOG`] so callers stop as soon as stars
/// grow dimmer than `max_magnitude` and never link the 30 KB ASCII catalogue
/// or `sort_by` into WASM render bridges.
#[inline(never)]
pub fn visible_star_positions(
    jd: f64,
    place: &Place,
    max_magnitude: f64,
    min_altitude_deg: f64,
) -> Vec<(Horizontal, f64)> {
    let mut out = Vec::new();
    for_each_visible_star(jd, place, max_magnitude, min_altitude_deg, &mut |h, m| {
        out.push((h, m));
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stars::{bright_stars, stars_above_horizon};
    use crate::sun::UtcDateTime;

    /// Every entry in `COMPACT_CATALOG` matches `bright_stars()` in sort order,
    /// visual magnitude (within 0.015 mag), and J2000 RA/Dec within 0.05°.
    #[test]
    fn compact_catalog_matches_full_ascii_catalog() {
        let full = bright_stars().unwrap();
        assert_eq!(COMPACT_CATALOG.len(), full.len() * RECORD_BYTES);
        for (star, rec) in full.iter().zip(COMPACT_CATALOG.chunks_exact(RECORD_BYTES)) {
            let (eq, mag) = decode_record(rec);
            assert!(
                (mag - star.magnitude).abs() <= 0.015,
                "mag mismatch for {}: {mag} vs {}",
                star.name,
                star.magnitude
            );
            let mut dra = (eq.right_ascension - star.j2000.right_ascension).abs();
            if dra > 180.0 {
                dra = 360.0 - dra;
            }
            assert!(dra < 0.05, "RA mismatch for {}: {dra}°", star.name);
            let ddec = (eq.declination - star.j2000.declination).abs();
            assert!(ddec < 0.05, "Dec mismatch for {}: {ddec}°", star.name);
        }
    }

    /// `visible_star_positions` reproduces `stars_above_horizon` within 0.1°,
    /// honours `max_magnitude` and `min_altitude_deg`, and returns empty on
    /// non-finite inputs.
    #[test]
    fn visible_star_positions_matches_full_ephemeris_and_filters() {
        let london = Place::new(51.5, -0.13).unwrap();
        let jd = UtcDateTime::new(2025, 12, 19, 22.0)
            .unwrap()
            .julian_day()
            .unwrap();
        let full = bright_stars().unwrap();
        let ref_vis = stars_above_horizon(&full, jd, &london);
        let compact_vis = visible_star_positions(jd, &london, 4.0, 0.0);
        assert!(
            (compact_vis.len() as isize - ref_vis.len() as isize).abs() <= 3,
            "count {} vs {}",
            compact_vis.len(),
            ref_vis.len()
        );
        assert!((compact_vis[0].0.altitude - ref_vis[0].horizontal.altitude).abs() < 0.1);
        assert!((compact_vis[0].1 - ref_vis[0].star.magnitude).abs() <= 0.015);

        let bright_only = visible_star_positions(jd, &london, 1.5, 4.0);
        assert!(bright_only.len() < compact_vis.len());
        assert!(bright_only
            .iter()
            .all(|(h, m)| h.altitude > 4.0 && *m <= 1.5));

        assert!(visible_star_positions(f64::NAN, &london, 4.0, 0.0).is_empty());
        assert!(visible_star_positions(jd, &london, f64::NAN, 0.0).is_empty());

        let mut streamed = 0usize;
        for_each_visible_star(jd, &london, 1.5, 4.0, &mut |h, m| {
            assert!(h.altitude > 4.0 && m <= 1.5);
            streamed += 1;
        });
        assert_eq!(streamed, bright_only.len());
    }
}
