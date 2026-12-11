//! Error types returned by fallible calls in `simbiguity-learn`.

use core::fmt;
use simbiguity_math::linsolve::SolveError;

/// Why a learner, evaluator, or quantiser could not complete its work.
#[derive(Debug, Clone, PartialEq)]
pub enum LearnError {
    /// Input data had zero examples, zero features, or zero tokens.
    EmptyData {
        /// Which input was empty.
        context: &'static str,
    },
    /// Two inputs had incompatible row counts, feature dimensions, or lengths.
    ShapeMismatch {
        /// Expected size.
        expected: usize,
        /// Actual size received.
        got: usize,
        /// Which dimension disagreed.
        context: &'static str,
    },
    /// The normal equations or covariance matrix could not be solved because
    /// it is singular (for example, collinear features or more features than
    /// examples without regularisation).
    SingularSystem {
        /// The elimination step where no usable pivot remained.
        pivot_row: usize,
    },
    /// A hyperparameter or configuration value fell outside its valid domain.
    InvalidParameter {
        /// Parameter name.
        name: &'static str,
        /// Plain-language explanation of the valid domain.
        detail: &'static str,
    },
    /// A ratio (such as a test-split fraction or mask ratio) was outside `(0, 1)`.
    InvalidRatio {
        /// Parameter name.
        name: &'static str,
        /// The rejected value.
        value: f64,
    },
    /// Classification requires at least two classes and labels in `0..num_classes`.
    InvalidClassCount {
        /// Number of classes given or label out of range.
        found: usize,
    },
    /// Training and held-out index sets share examples (data leakage).
    DataLeakage {
        /// How many example indices appeared in both splits.
        overlap_count: usize,
    },
}

impl From<SolveError> for LearnError {
    fn from(err: SolveError) -> Self {
        match err {
            SolveError::Singular { pivot_row } => LearnError::SingularSystem { pivot_row },
            SolveError::NotSquare { rows, cols } => LearnError::ShapeMismatch {
                expected: rows,
                got: cols,
                context: "square linear system",
            },
            SolveError::DimensionMismatch { expected, got } => LearnError::ShapeMismatch {
                expected,
                got,
                context: "linear system right-hand side",
            },
        }
    }
}

impl fmt::Display for LearnError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LearnError::EmptyData { context } => {
                write!(f, "empty data for {context}")
            }
            LearnError::ShapeMismatch {
                expected,
                got,
                context,
            } => write!(
                f,
                "shape mismatch in {context}: expected {expected}, got {got}"
            ),
            LearnError::SingularSystem { pivot_row } => write!(
                f,
                "singular linear system at pivot {pivot_row}; try adding ridge regularisation (lambda > 0)"
            ),
            LearnError::InvalidParameter { name, detail } => {
                write!(f, "invalid parameter `{name}`: {detail}")
            }
            LearnError::InvalidRatio { name, value } => {
                write!(f, "invalid ratio `{name}` = {value}; must be strictly inside (0, 1)")
            }
            LearnError::InvalidClassCount { found } => {
                write!(f, "invalid class count or label ({found}); need at least 2 classes")
            }
            LearnError::DataLeakage { overlap_count } => write!(
                f,
                "data leakage detected: {overlap_count} example(s) appear in both train and held-out splits"
            ),
        }
    }
}

#[cfg(feature = "std")]
impl std::error::Error for LearnError {}
