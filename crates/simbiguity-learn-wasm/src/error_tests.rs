//! Tests for the learning bridge's error messages: the text the demo shows
//! when an experiment's inputs are refused.

use super::learn_error_str;
use simbiguity_learn::LearnError;

/// The bridge gives each learning error a fixed sentence, except a bad
/// parameter, which passes through the engine's own explanation of the valid
/// range. A singular least-squares system (two identical columns, say) reads
/// "linear system is singular", and a learning rate outside its range shows
/// exactly the detail the engine wrote for it.
#[test]
fn learn_errors_read_as_plain_sentences_and_pass_parameter_detail_through() {
    let singular = LearnError::SingularSystem { pivot_row: 1 };
    assert_eq!(learn_error_str(&singular), "linear system is singular");

    let bad_rate = LearnError::InvalidParameter {
        name: "learning_rate",
        detail: "learning rate must lie in (0, 1]",
    };
    assert_eq!(
        learn_error_str(&bad_rate),
        "learning rate must lie in (0, 1]"
    );
}
