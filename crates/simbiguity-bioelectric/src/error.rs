//! Error type for bioelectric forward and inverse calculations.

use core::fmt;

/// Why a bioelectric forward or inverse computation could not be performed.
#[derive(Debug, Clone, PartialEq)]
pub enum BioelectricError {
    /// A coordinate, moment, conductivity, radius, or angle was NaN or infinite.
    NonFiniteInput,
    /// Conductivity must be strictly positive (in S/m).
    NonPositiveConductivity {
        /// The invalid conductivity supplied.
        conductivity: f64,
    },
    /// Concentric shell radii must be non-empty, positive, and strictly increasing.
    InvalidShellRadii,
    /// A current dipole lies on or outside the conducting compartment.
    SourceOutsideConductor {
        /// Radial distance of the source from the conductor centre (m).
        distance: f64,
        /// Maximum allowed radius for the source compartment (m).
        limit: f64,
    },
    /// A sensor lies inside the conducting volume instead of on or outside it.
    SensorInsideConductor {
        /// Radial distance of the sensor from the conductor centre (m).
        distance: f64,
        /// Outer radius of the conductor (m).
        radius: f64,
    },
    /// An observation point coincides with the current dipole position.
    SingularObservation,
    /// A chosen EEG reference electrode index is out of range for the montage.
    InvalidReference {
        /// Out-of-bounds electrode index.
        index: usize,
        /// Number of electrodes available.
        sensor_count: usize,
    },
    /// A vector or matrix dimension did not match the lead field.
    DimensionMismatch {
        /// Expected length.
        expected: usize,
        /// Actual length supplied.
        got: usize,
    },
    /// Regularization parameter `lambda` or tolerance must be positive and finite.
    InvalidParameter {
        /// The invalid parameter value.
        value: f64,
    },
    /// The lead field has full column rank, so no non-zero silent source exists.
    NoNullSpace,
    /// The regularized normal equations were numerically singular.
    SingularSystem,
}

impl fmt::Display for BioelectricError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            BioelectricError::NonFiniteInput => {
                write!(f, "bioelectric input contains NaN or infinity")
            }
            BioelectricError::NonPositiveConductivity { conductivity } => {
                write!(f, "conductivity must be positive, got {conductivity} S/m")
            }
            BioelectricError::InvalidShellRadii => {
                write!(
                    f,
                    "shell radii must be non-empty, positive, and strictly increasing"
                )
            }
            BioelectricError::SourceOutsideConductor { distance, limit } => {
                write!(
                    f,
                    "dipole at radius {distance} m lies outside inner conductor radius {limit} m"
                )
            }
            BioelectricError::SensorInsideConductor { distance, radius } => {
                write!(
                    f,
                    "sensor at radius {distance} m lies inside conductor radius {radius} m"
                )
            }
            BioelectricError::SingularObservation => {
                write!(f, "sensor coincides with the current dipole position")
            }
            BioelectricError::InvalidReference {
                index,
                sensor_count,
            } => {
                write!(
                    f,
                    "reference electrode index {index} is out of range for {sensor_count} sensors"
                )
            }
            BioelectricError::DimensionMismatch { expected, got } => {
                write!(f, "expected length {expected}, got {got}")
            }
            BioelectricError::InvalidParameter { value } => {
                write!(f, "parameter must be positive and finite, got {value}")
            }
            BioelectricError::NoNullSpace => {
                write!(
                    f,
                    "lead field has full column rank: no non-zero silent source exists"
                )
            }
            BioelectricError::SingularSystem => {
                write!(f, "regularized linear system is singular")
            }
        }
    }
}

#[cfg(feature = "std")]
impl std::error::Error for BioelectricError {}
