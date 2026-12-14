//! Tests for the hemodynamics bridge's error messages: the text the demo
//! shows when the engine refuses a parameter.

use super::write_hemodynamics_error;
use simbiguity_hemodynamics::HemodynamicsError;

/// The bridge spells out which parameter was wrong by splicing its name into
/// a fixed sentence, with no number formatting. A transit time of zero
/// seconds names the `transit` time constant, and reusing the same buffer for
/// a second error (a deconvolution that cannot be solved) replaces the first
/// message instead of appending to it.
#[test]
fn hemodynamics_errors_name_the_bad_parameter_and_replace_the_last_message() {
    let mut out = String::new();
    write_hemodynamics_error(
        &mut out,
        HemodynamicsError::NonPositiveTimeConstant {
            name: "transit",
            value: 0.0,
        },
    );
    assert_eq!(out, "time constant `transit` must be positive and finite");

    write_hemodynamics_error(&mut out, HemodynamicsError::SingularSystem);
    assert_eq!(out, "deconvolution system is singular; increase lambda");
}
