//! Error types for `simbiguity-lightning`.

use core::fmt;

/// Every way constructing or stepping a lightning simulation can fail.
#[derive(Debug, Clone, PartialEq)]
pub enum LightningError {
    /// Grid dimensions are too small (must be at least 3 along active axes).
    InvalidGridDimensions {
        /// Requested grid width (x).
        width: usize,
        /// Requested grid height (y).
        height: usize,
        /// Requested grid depth (z, `1` for 2D grids).
        depth: usize,
    },
    /// Cell spacing must be finite and strictly positive.
    InvalidCellSize {
        /// Requested cell size in metres.
        cell_size: f64,
    },
    /// Branching exponent `eta` must be finite and non-negative.
    InvalidEta {
        /// Requested branching exponent.
        eta: f64,
    },
    /// Laplace solver tolerance must be finite and strictly positive.
    InvalidTolerance {
        /// Requested residual tolerance.
        tolerance: f64,
    },
    /// SOR relaxation factor `omega` must lie in `(0, 2)`.
    InvalidOmega {
        /// Requested relaxation factor.
        omega: f64,
    },
    /// Rolling-sphere radius must be finite and strictly positive.
    InvalidSphereRadius {
        /// Requested radius in metres.
        radius: f64,
    },
    /// Acoustic speed of sound must be finite and strictly positive.
    InvalidSpeedOfSound {
        /// Requested speed in m/s.
        speed: f64,
    },
    /// Simulation time step must be finite and non-negative.
    InvalidTimeStep {
        /// Requested step in seconds.
        dt: f64,
    },
    /// Grid cell coordinate is outside the domain bounds.
    CellOutOfBounds {
        /// Cell x index.
        x: usize,
        /// Cell y index.
        y: usize,
        /// Cell z index.
        z: usize,
    },
    /// A discharge requires at least one initial seed cell.
    NoSeedCells,
    /// A discharge requires at least one target/ground electrode cell.
    NoTargetCells,
    /// Terrain heightfield slice length does not match the grid width.
    TerrainLengthMismatch {
        /// Expected slice length.
        expected: usize,
        /// Provided slice length.
        actual: usize,
    },
    /// Lightning rod or structure height must be finite and non-negative.
    InvalidRodHeight {
        /// Requested height in metres.
        height: f64,
    },
    /// Box-counting fractal dimension requires at least two occupied cells spanning multiple scales.
    InsufficientFractalData {
        /// Number of occupied cells provided.
        cell_count: usize,
    },
}

impl fmt::Display for LightningError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidGridDimensions {
                width,
                height,
                depth,
            } => write!(
                f,
                "invalid grid dimensions {width}x{height}x{depth} (must be >= 3 on active axes)"
            ),
            Self::InvalidCellSize { cell_size } => {
                write!(
                    f,
                    "invalid cell size {cell_size} m (must be finite and > 0)"
                )
            }
            Self::InvalidEta { eta } => {
                write!(
                    f,
                    "invalid branching exponent eta {eta} (must be finite and >= 0)"
                )
            }
            Self::InvalidTolerance { tolerance } => {
                write!(
                    f,
                    "invalid solver tolerance {tolerance} (must be finite and > 0)"
                )
            }
            Self::InvalidOmega { omega } => {
                write!(
                    f,
                    "invalid SOR relaxation omega {omega} (must be in (0, 2))"
                )
            }
            Self::InvalidSphereRadius { radius } => {
                write!(
                    f,
                    "invalid rolling-sphere radius {radius} m (must be finite and > 0)"
                )
            }
            Self::InvalidSpeedOfSound { speed } => {
                write!(
                    f,
                    "invalid speed of sound {speed} m/s (must be finite and > 0)"
                )
            }
            Self::InvalidTimeStep { dt } => {
                write!(f, "invalid time step {dt} s (must be finite and >= 0)")
            }
            Self::CellOutOfBounds { x, y, z } => {
                write!(f, "cell ({x}, {y}, {z}) is out of grid bounds")
            }
            Self::NoSeedCells => write!(f, "discharge requires at least one seed cell"),
            Self::NoTargetCells => write!(f, "discharge requires at least one target cell"),
            Self::TerrainLengthMismatch { expected, actual } => {
                write!(
                    f,
                    "terrain length mismatch: expected {expected}, got {actual}"
                )
            }
            Self::InvalidRodHeight { height } => {
                write!(
                    f,
                    "invalid rod/structure height {height} m (must be finite and >= 0)"
                )
            }
            Self::InsufficientFractalData { cell_count } => {
                write!(
                    f,
                    "insufficient cells ({cell_count}) to estimate box-counting fractal dimension"
                )
            }
        }
    }
}

#[cfg(feature = "std")]
impl std::error::Error for LightningError {}
