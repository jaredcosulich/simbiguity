use super::*;
use crate::{
    turbid_abi_version, turbid_hand_eval, turbid_head_eval, turbid_last_error_len,
    turbid_last_error_ptr, turbid_out_len, turbid_out_ptr, turbid_slab_eval,
};

/// `eval_slab` populates the header, 40 radial bins, 36×22 banana grid, and
/// seeded photon traces matching the layout decoded by `site/js/engines/turbid.js`.
#[test]
fn eval_slab_packs_header_curves_banana_and_traces() {
    let mut out = Vec::new();
    eval_slab(0.01, 1.0, 0.85, 1.40, 25.0, 800, 42, &mut out).unwrap();

    assert!((out[0] - 0.17407).abs() < 0.001, "mu_eff={}", out[0]);
    assert!((out[1] - 5.745).abs() < 0.02, "pen_depth={}", out[1]);
    assert!(out[2] > 5.0 && out[2] < 9.0, "dpf={}", out[2]);
    assert_eq!(out[8] as usize, 40);
    assert_eq!(out[9] as usize, 36);
    assert_eq!(out[10] as usize, 22);
    let min_len = 11 + 40 * 3 + 36 * 22 + 1;
    assert!(out.len() > min_len);
}

/// `eval_head` reports opposing 760 nm and 850 nm intensity changes for a
/// brain activation burst (+6 µM HbO₂, −3 µM HbR), >90% superficial sensitivity
/// on the 8 mm channel, and exact clean MBLL recovery even under 10 µM scalp drift.
#[test]
fn eval_head_separates_brain_burst_from_scalp_drift() {
    let mut out = Vec::new();
    eval_head(6.0, -3.0, 10.0, 30.0, 8.0, 101, &mut out).unwrap();

    let iso = out[0];
    assert!((iso - 800.0).abs() <= 15.0, "isosbestic={iso}");
    let clean_hbo2 = out[7];
    let clean_hbr = out[8];
    assert!((clean_hbo2 - 6.0).abs() < 0.15, "clean_hbo2={clean_hbo2}");
    assert!((clean_hbr + 3.0).abs() < 0.15, "clean_hbr={clean_hbr}");
    assert!(out[9] >= 0.90, "short scalp+skull={}", out[9]);
    assert_eq!(out[17] as usize, 31);

    // Pure brain burst without scalp drift: 760 nm rises while 850 nm falls.
    eval_head(6.0, -3.0, 0.0, 30.0, 8.0, 101, &mut out).unwrap();
    assert!(out[1] > 0.0, "760 nm should rise, got {}", out[1]);
    assert!(out[2] < 0.0, "850 nm should fall, got {}", out[2]);
}

/// `eval_hand` transmits far more red than blue light through a 10 mm finger
/// and packs Milk, Marble, Skin (3.67 mm red ℓ_d), and Candle Wax halos.
#[test]
fn eval_hand_transmits_red_blocks_blue_and_packs_materials() {
    let mut out = Vec::new();
    eval_hand(10.0, 0.96, 0.03, 7, &mut out).unwrap();

    let tr_r = out[1];
    let tr_b = out[3];
    assert!(tr_r > 50.0 * tr_b, "red={tr_r}, blue={tr_b}");
    assert_eq!(out[10] as usize, 4);
    assert_eq!(out[11] as usize, 24);
    // Material index 2 is Skin: header(13) + 2*(3 + 24*3) = 163.
    let skin_red_ld = out[13 + 2 * (3 + 24 * 3)];
    assert!(
        (skin_red_ld - 3.67).abs() < 0.05,
        "skin red l_d={skin_red_ld}"
    );
}

/// The `extern "C"` bridge exports report ABI version 1, succeed on valid
/// parameters, and record a non-empty UTF-8 error message on invalid input.
#[test]
fn extern_c_exports_round_trip_and_report_errors() {
    assert_eq!(turbid_abi_version(), 1);
    unsafe {
        assert_eq!(turbid_slab_eval(0.01, 1.0, 0.85, 1.4, 25.0, 300, 42), 1);
        assert!(turbid_out_len() > 500);
        assert!(!turbid_out_ptr().is_null());

        assert_eq!(turbid_head_eval(6.0, -3.0, 0.0, 30.0, 8.0, 101), 1);
        assert!(turbid_out_len() > 100);

        assert_eq!(turbid_hand_eval(10.0, 0.96, 0.03, 7), 1);
        assert!(turbid_out_len() > 300);

        // Negative μ_a triggers error path cleanly.
        assert_eq!(turbid_slab_eval(-1.0, 1.0, 0.85, 1.4, 25.0, 300, 42), 0);
        assert_eq!(turbid_out_len(), 0);
        assert!(turbid_last_error_len() > 0);
        assert!(!turbid_last_error_ptr().is_null());
    }
}
