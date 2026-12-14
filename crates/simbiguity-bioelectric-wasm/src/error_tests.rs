//! Tests for the bioelectric bridge's error messages: the plain-English text
//! the demo shows when the engine refuses an input.

use super::bioelectric_error_str;
use simbiguity_bioelectric::BioelectricError;

/// The bridge turns each bioelectric engine error into a fixed sentence the
/// page can show without any number formatting (which keeps `core::fmt` out
/// of the WASM build). A NaN input, a misordered set of head shells, a sensor
/// sitting exactly on the current dipole and a lead field with no silent
/// sources each get their own distinct message.
#[test]
fn each_bioelectric_error_has_its_own_plain_message() {
    let cases = [
        (
            BioelectricError::NonFiniteInput,
            "bioelectric input contains NaN or infinity",
        ),
        (
            BioelectricError::InvalidShellRadii,
            "invalid concentric shell radii",
        ),
        (
            BioelectricError::SingularObservation,
            "sensor coincides with current dipole position",
        ),
        (
            BioelectricError::NoNullSpace,
            "lead field has no silent null space",
        ),
    ];
    for (err, want) in &cases {
        assert_eq!(bioelectric_error_str(err), *want);
    }
}
