//! Parameter, source, and input types for the 2D ripple [`crate::Tank`].

/// The largest stable Courant number for the tank's nine-point scheme:
/// `√3/2`. A checkerboard mode makes the stencil's Laplacian `−16/(3h²)`,
/// and leapfrog stays stable while `C²·16/3 ≤ 4`.
pub const TANK_CFL_LIMIT: f64 = 0.866_025_403_784_438_6;

/// How to build a [`crate::Tank`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TankParams {
    /// Tank size along x, in metres.
    pub width: f64,
    /// Tank size along y, in metres.
    pub height: f64,
    /// Cell size `h` in metres. About a tenth of the shortest wavelength
    /// keeps waves from drifting off their true speed.
    pub spacing: f64,
    /// Ripple speed `c` in metres per second.
    pub wave_speed: f64,
    /// Time step in seconds; must satisfy `c·dt/h ≤ √3/2`.
    pub dt: f64,
    /// Depth of the absorbing sponge on every edge, in metres. Zero makes
    /// the border a reflecting wall.
    pub absorbing_width: f64,
}

/// A driven point in the water.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Source {
    /// Cell column.
    pub i: usize,
    /// Cell row.
    pub j: usize,
    /// Driving frequency in hertz.
    pub frequency: f64,
    /// Driving amplitude.
    pub amplitude: f64,
}

/// A change requested of a [`crate::Tank`] from outside.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TankInput {
    /// Add a bobbing point source at `(x, y)` metres.
    PointSource {
        /// x position in metres.
        x: f64,
        /// y position in metres.
        y: f64,
        /// Frequency in hertz.
        frequency: f64,
        /// Amplitude.
        amplitude: f64,
    },
    /// Stop all sources and still the water (walls stay).
    Calm,
}
