//! Public input commands, point samples, state buffers, and snapshot container
//! for [`crate::AvalancheField`].

use alloc::vec::Vec;

use simbiguity_core::Rng;

use crate::powder::PowderParams;
use crate::savage_hutter::{BedGeometry, Boundary};
use crate::voellmy::VoellmyParams;

/// Input commands applied to an [`crate::AvalancheField`] via `Simulation::apply`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum AvalancheInput {
    /// Replaces the active Voellmy-Salm / Savage-Hutter parameters.
    SetParams(VoellmyParams),
    /// Adds a newly fractured mobile slab of thickness `depth_m` inside an
    /// elliptical footprint centered at `(center_x, center_z)` in metres.
    ReleaseSlab {
        /// Downslope `x` coordinate of slab center, metres.
        center_x: f64,
        /// Cross-slope `z` coordinate of slab center, metres.
        center_z: f64,
        /// Semi-axis radius along `x`, metres.
        radius_x: f64,
        /// Semi-axis radius along `z`, metres.
        radius_z: f64,
        /// Peak released slab thickness, metres.
        depth_m: f64,
    },
    /// Triggers fracture of the local undisturbed snowpack inside `radius_m`,
    /// transferring it into mobile depth `h` and leaving a recessed crown scar.
    TriggerCrown {
        /// Downslope `x` coordinate of trigger point, metres.
        x: f64,
        /// Cross-slope `z` coordinate of trigger point, metres.
        z: f64,
        /// Fracture release radius, metres.
        radius_m: f64,
    },
    /// Raises a V-shaped earth deflection wedge pointing upslope (`-x`) at
    /// `(apex_x, apex_z)` to split and redirect oncoming avalanche lobes.
    AddBerm {
        /// Downslope `x` coordinate of the wedge apex, metres.
        apex_x: f64,
        /// Cross-slope `z` coordinate of the wedge apex, metres.
        apex_z: f64,
        /// Crest height added above existing terrain, metres.
        height_m: f64,
        /// Length of each diverging arm downslope, metres.
        arm_length_m: f64,
        /// Half-opening angle of the V-wedge in radians.
        half_angle_rad: f64,
        /// Crest half-width controlling bank steepness, metres.
        width_m: f64,
    },
    /// Clears all mobile snow and suspended powder while keeping terrain and berms.
    ClearFlow,
}

/// Bilinearly interpolated physical state sampled at a world `(x, z)` point.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AvalancheSample {
    /// Local terrain elevation, metres.
    pub bed_m: f64,
    /// Mobile dense-core flow depth `h`, metres.
    pub depth_m: f64,
    /// Remaining erodible basal snowpack thickness, metres.
    pub snowpack_m: f64,
    /// Dense-core flow speed `‖u‖`, m/s.
    pub speed_mps: f64,
    /// Downslope velocity component `u_x`, m/s.
    pub velocity_x: f64,
    /// Cross-slope velocity component `u_z`, m/s.
    pub velocity_z: f64,
    /// Dynamic impact pressure `½ ρ v²`, Pascals.
    pub impact_pressure_pa: f64,
    /// Suspended powder-cloud column density, dimensionless/kg·m⁻².
    pub powder_density: f64,
    /// Suspended powder-cloud vertical billow height, metres.
    pub powder_height_m: f64,
    /// Beer-Lambert optical opacity `1 - exp(-κ ρ_p)` in `[0, 1]`.
    pub optical_density: f64,
    /// Local terrain slope angle, degrees.
    pub slope_deg: f64,
}

/// Observable read-only state returned by `Simulation::state`.
#[derive(Debug, Clone, PartialEq)]
pub struct AvalancheState {
    /// Grid columns along `x`.
    pub width: usize,
    /// Grid rows along `z`.
    pub height: usize,
    /// Horizontal cell spacing `Δx`, metres.
    pub cell_size: f64,
    /// Total elapsed simulation time, seconds.
    pub elapsed_s: f64,
    /// Active Voellmy-Salm / Savage-Hutter parameters.
    pub params: VoellmyParams,
    /// Active powder-cloud parameters.
    pub powder_params: PowderParams,
    /// Domain boundary condition.
    pub boundary: Boundary,
    /// Current terrain elevation including any placed deflection berms, metres.
    pub bed: Vec<f64>,
    /// Original terrain elevation before berm placement, metres.
    pub initial_bed: Vec<f64>,
    /// Mobile dense-core snow/debris depth `h`, metres.
    pub depth: Vec<f64>,
    /// Downslope momentum discharge `q_x = h u_x`, m²/s.
    pub qx: Vec<f64>,
    /// Cross-slope momentum discharge `q_z = h u_z`, m²/s.
    pub qz: Vec<f64>,
    /// Remaining undisturbed basal snowpack depth, metres.
    pub snowpack: Vec<f64>,
    /// Initial undisturbed snowpack depth (for rendering crown fracture scars), metres.
    pub initial_snowpack: Vec<f64>,
    /// Suspended powder-cloud column density.
    pub powder_density: Vec<f64>,
    /// Suspended powder-cloud height above the dense core, metres.
    pub powder_height: Vec<f64>,
    /// Suspended powder-cloud horizontal `x` velocity, m/s.
    pub powder_vx: Vec<f64>,
    /// Suspended powder-cloud horizontal `z` velocity, m/s.
    pub powder_vz: Vec<f64>,
    /// Instantaneous peak dense-core speed across the grid, m/s.
    pub peak_speed_mps: f64,
    /// Instantaneous peak dynamic impact pressure `½ ρ v²`, Pascals.
    pub peak_impact_pa: f64,
    /// Current total mobile snow volume `Σ h Δx²`, m³.
    pub total_volume_m3: f64,
    /// Initial mobile snow volume recorded at creation or last slab release, m³.
    pub initial_volume_m3: f64,
    /// Cumulative volume entrained from basal snowpack, m³.
    pub entrained_volume_m3: f64,
    /// Furthest downslope `x` position with `h > 0.05 m`, metres.
    pub front_x_m: f64,
    /// `true` when peak dense-core speed has fallen below `0.02 m/s`.
    pub is_arrested: bool,
}

/// Complete cloneable snapshot for bit-exact save/restore via `Snapshot`.
#[derive(Debug, Clone, PartialEq)]
pub struct AvalancheSnapshot {
    pub(crate) state: AvalancheState,
    pub(crate) geom: BedGeometry,
    pub(crate) rng: Rng,
}
