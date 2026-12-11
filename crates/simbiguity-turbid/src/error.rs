//! Error types returned by fallible `simbiguity-turbid` operations.

use core::fmt;

/// Why a turbid-media calculation could not be carried out.
#[derive(Debug, Clone, PartialEq)]
pub enum TurbidError {
    /// An optical coefficient (`mu_a`, `mu_s`, `mu_s_prime`, or concentration)
    /// was negative or non-finite.
    InvalidCoefficient {
        /// Name of the invalid parameter.
        name: &'static str,
        /// The rejected value.
        value: f64,
    },
    /// Henyey–Greenstein phase anisotropy `g` must be finite and lie strictly
    /// inside `(-1.0, 1.0)`.
    InvalidAnisotropy {
        /// The rejected anisotropy value.
        g: f64,
    },
    /// Refractive index `n` must be finite and at least `1.0`.
    InvalidRefractiveIndex {
        /// The rejected refractive index.
        n: f64,
    },
    /// A geometric length, thickness, or source-detector separation was
    /// non-finite or outside its valid positive domain.
    InvalidDistance {
        /// Name of the invalid distance parameter.
        name: &'static str,
        /// The rejected value.
        value: f64,
    },
    /// A layered slab was constructed with zero layers.
    EmptyLayers,
    /// A requested wavelength lay outside the tabulated spectrum's range.
    WavelengthOutOfRange {
        /// Requested wavelength in nanometres.
        wavelength_nm: f64,
        /// Minimum supported wavelength in nanometres.
        min_nm: f64,
        /// Maximum supported wavelength in nanometres.
        max_nm: f64,
    },
    /// Input arrays had mismatched or insufficient lengths.
    DimensionMismatch {
        /// Minimum or required length.
        expected: usize,
        /// Length supplied by the caller.
        got: usize,
    },
    /// The wavelength extinction matrix is singular or ill-conditioned
    /// (for example, duplicate wavelengths) and cannot separate chromophores.
    SingularWavelengths,
    /// A Monte Carlo run configuration was invalid (e.g. zero photons or bins).
    InvalidSimulationConfig {
        /// Explanation of the invalid setting.
        reason: &'static str,
    },
}

impl fmt::Display for TurbidError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TurbidError::InvalidCoefficient { name, value } => {
                write!(f, "invalid optical coefficient `{name}`: {value}")
            }
            TurbidError::InvalidAnisotropy { g } => {
                write!(
                    f,
                    "invalid Henyey-Greenstein anisotropy g={g}: must be finite and in (-1, 1)"
                )
            }
            TurbidError::InvalidRefractiveIndex { n } => {
                write!(
                    f,
                    "invalid refractive index n={n}: must be finite and >= 1.0"
                )
            }
            TurbidError::InvalidDistance { name, value } => {
                write!(f, "invalid distance `{name}`: {value}")
            }
            TurbidError::EmptyLayers => {
                write!(f, "layered slab must contain at least one layer")
            }
            TurbidError::WavelengthOutOfRange {
                wavelength_nm,
                min_nm,
                max_nm,
            } => write!(
                f,
                "wavelength {wavelength_nm} nm is outside supported range [{min_nm}, {max_nm}] nm"
            ),
            TurbidError::DimensionMismatch { expected, got } => {
                write!(f, "dimension mismatch: expected {expected}, got {got}")
            }
            TurbidError::SingularWavelengths => {
                write!(
                    f,
                    "wavelength set produces a singular extinction matrix; choose distinct wavelengths"
                )
            }
            TurbidError::InvalidSimulationConfig { reason } => {
                write!(f, "invalid Monte Carlo configuration: {reason}")
            }
        }
    }
}

#[cfg(feature = "std")]
impl std::error::Error for TurbidError {}
