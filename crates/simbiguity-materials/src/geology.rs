//! Geomorphological erosion and slope-stability constants for rock and soil.

use crate::Cited;

/// Geomorphological erosion and slope-stability constants for rock and soil.
///
/// Used by landscape-evolution models such as the stream-power incision law
/// (`∂h/∂t = U − K·A^m·S^n`, Whipple & Tucker 1999) and talus relaxation
/// toward the angle of repose.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Geology {
    /// Bedrock or regolith stream-power erodibility `K` (for reference
    /// concavity `m = 0.5, n = 1.0`), in `yr⁻¹`.
    pub erodibility: Cited<f64>,
    /// Critical talus angle (angle of repose) in radians: slopes steeper than
    /// `tan(talus_angle)` slump downhill.
    pub talus_angle: Cited<f64>,
}
