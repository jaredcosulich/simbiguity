//! Bird morphology presets, validation, and aerodynamic scaling queries.

use crate::allometry::GRAVITY;
use crate::error::LocomotionError;

use super::aero::{minimum_flight_speed, pennycuick_wingbeat_frequency, wing_loading};

/// Standard ISA sea-level air density in $\text{kg/m}^3$.
pub const AIR_DENSITY_SEA_LEVEL: f64 = 1.225;

/// Number of radial blade-element strips integrated along each wing half-span.
pub const WING_STRIPS: usize = 8;

/// Built-in flying bird presets with cited morphology.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FlyerPreset {
    /// Rock pigeon (*Columba livia*: $m = 0.40\ \text{kg}$, $S = 0.060\ \text{m}^2$, $C_{L,\max} = 1.5$, $V_{\min} \approx 8.44\ \text{m/s}$; Pennycuick 1968, 2008).
    Pigeon,
    /// Herring gull (*Larus argentatus*: $m = 1.00\ \text{kg}$, $b = 1.38\ \text{m}$, $S = 0.210\ \text{m}^2$; Pennycuick 1987, 2008).
    Gull,
    /// Ruby-throated hummingbird (*Archilochus colubris*: $m = 0.0032\ \text{kg}$, $b = 0.088\ \text{m}$, $S = 0.0010\ \text{m}^2$, hover-capable; Chai & Dudley 1995).
    Hummingbird,
}

/// Active aerodynamic flight regime of a [`super::Flyer`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FlightRegime {
    /// High-effort acceleration from below $V_{\min}$ into cruise.
    Takeoff,
    /// Attached-flow forward flight at or above $V_{\min}$.
    Cruise,
    /// Sustained zero-airspeed symmetrical flapping hover (hummingbird).
    Hover,
    /// Airspeed below $V_{\min}$ without hover lift: wing stalled and losing altitude.
    Stall,
}

/// Physical morphology and aerodynamic properties of a flapping bird.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FlyerPlan {
    /// Species archetype tag.
    pub preset: FlyerPreset,
    /// Total body mass $m$ in kg.
    pub mass_kg: f64,
    /// Wingtip-to-wingtip span $b$ in metres.
    pub wingspan_m: f64,
    /// Projected total wing area $S$ (both wings) in $\text{m}^2$.
    pub wing_area_m2: f64,
    /// Maximum steady lift coefficient $C_{L,\max}$ before stall.
    pub cl_max: f64,
    /// Body parasite drag area $S_b C_{D,b}$ in $\text{m}^2$.
    pub parasite_drag_area_m2: f64,
    /// Wing profile drag coefficient $C_{D,0}$.
    pub cd_profile: f64,
    /// Ambient air density $\rho$ in $\text{kg/m}^3$.
    pub air_density_kg_m3: f64,
    /// Gravitational acceleration $g$ in $\text{m/s}^2$.
    pub gravity: f64,
    /// Half-stroke wing flapping amplitude $\Phi$ in radians.
    pub stroke_amplitude_rad: f64,
    /// Nominal level cruising airspeed in m/s.
    pub cruise_speed_m_s: f64,
    /// Maximum sustainable horizontal airspeed in m/s.
    pub max_speed_m_s: f64,
    /// Whether this bird can sustain symmetrical horizontal-stroke hovering at zero airspeed.
    pub can_hover: bool,
}

impl FlyerPlan {
    /// Rock pigeon (*Columba livia*) preset: $m = 0.40\ \text{kg}$, $S = 0.06\ \text{m}^2$,
    /// $C_{L,\max} = 1.5$ ($V_{\min} = 8.436\ \text{m/s}$, $f \approx 7.72\ \text{Hz}$).
    pub const fn pigeon() -> Self {
        Self {
            preset: FlyerPreset::Pigeon,
            mass_kg: 0.40,
            wingspan_m: 0.67,
            wing_area_m2: 0.060,
            cl_max: 1.5,
            parasite_drag_area_m2: 0.00044,
            cd_profile: 0.022,
            air_density_kg_m3: AIR_DENSITY_SEA_LEVEL,
            gravity: GRAVITY,
            stroke_amplitude_rad: 0.72,
            cruise_speed_m_s: 13.5,
            max_speed_m_s: 22.0,
            can_hover: false,
        }
    }

    /// Herring gull (*Larus argentatus*) preset: $m = 1.00\ \text{kg}$, $b = 1.38\ \text{m}$,
    /// $S = 0.21\ \text{m}^2$ ($V_{\min} = 7.01\ \text{m/s}$, $f \approx 3.59\ \text{Hz}$).
    pub const fn gull() -> Self {
        Self {
            preset: FlyerPreset::Gull,
            mass_kg: 1.00,
            wingspan_m: 1.38,
            wing_area_m2: 0.210,
            cl_max: 1.55,
            parasite_drag_area_m2: 0.00081,
            cd_profile: 0.018,
            air_density_kg_m3: AIR_DENSITY_SEA_LEVEL,
            gravity: GRAVITY,
            stroke_amplitude_rad: 0.62,
            cruise_speed_m_s: 12.0,
            max_speed_m_s: 19.0,
            can_hover: false,
        }
    }

    /// Ruby-throated hummingbird (*Archilochus colubris*) preset: $m = 0.0032\ \text{kg}$,
    /// $b = 0.088\ \text{m}$, $S = 0.0010\ \text{m}^2$, hover-capable.
    pub const fn hummingbird() -> Self {
        Self {
            preset: FlyerPreset::Hummingbird,
            mass_kg: 0.0032,
            wingspan_m: 0.088,
            wing_area_m2: 0.0010,
            cl_max: 1.80,
            parasite_drag_area_m2: 0.000018,
            cd_profile: 0.035,
            air_density_kg_m3: AIR_DENSITY_SEA_LEVEL,
            gravity: GRAVITY,
            stroke_amplitude_rad: 1.15,
            cruise_speed_m_s: 0.0,
            max_speed_m_s: 11.0,
            can_hover: true,
        }
    }

    /// Returns the built-in morphology plan for `preset`.
    pub const fn from_preset(preset: FlyerPreset) -> Self {
        match preset {
            FlyerPreset::Pigeon => Self::pigeon(),
            FlyerPreset::Gull => Self::gull(),
            FlyerPreset::Hummingbird => Self::hummingbird(),
        }
    }

    /// Validates that every physical quantity in this flyer plan is finite and positive.
    pub fn validate(&self) -> Result<(), LocomotionError> {
        if !self.mass_kg.is_finite() || self.mass_kg <= 0.0 {
            return Err(LocomotionError::InvalidBodyPlan("mass_kg must be positive"));
        }
        if !self.wingspan_m.is_finite() || self.wingspan_m <= 0.0 {
            return Err(LocomotionError::InvalidBodyPlan(
                "wingspan_m must be positive",
            ));
        }
        if !self.wing_area_m2.is_finite() || self.wing_area_m2 <= 0.0 {
            return Err(LocomotionError::InvalidBodyPlan(
                "wing_area_m2 must be positive",
            ));
        }
        if !self.cl_max.is_finite() || self.cl_max <= 0.0 {
            return Err(LocomotionError::InvalidBodyPlan("cl_max must be positive"));
        }
        if !self.parasite_drag_area_m2.is_finite() || self.parasite_drag_area_m2 < 0.0 {
            return Err(LocomotionError::InvalidBodyPlan(
                "parasite_drag_area_m2 must be non-negative",
            ));
        }
        if !self.cd_profile.is_finite() || self.cd_profile < 0.0 {
            return Err(LocomotionError::InvalidBodyPlan(
                "cd_profile must be non-negative",
            ));
        }
        if !self.air_density_kg_m3.is_finite() || self.air_density_kg_m3 <= 0.0 {
            return Err(LocomotionError::InvalidBodyPlan(
                "air_density_kg_m3 must be positive",
            ));
        }
        if !self.gravity.is_finite() || self.gravity <= 0.0 {
            return Err(LocomotionError::InvalidBodyPlan("gravity must be positive"));
        }
        if !self.stroke_amplitude_rad.is_finite() || self.stroke_amplitude_rad <= 0.0 {
            return Err(LocomotionError::InvalidBodyPlan(
                "stroke_amplitude_rad must be positive",
            ));
        }
        if !self.max_speed_m_s.is_finite() || self.max_speed_m_s <= 0.0 {
            return Err(LocomotionError::InvalidBodyPlan(
                "max_speed_m_s must be positive",
            ));
        }
        Ok(())
    }

    /// Wing loading $W / S = m g / S$ in $\text{N/m}^2$.
    pub fn wing_loading(&self) -> f64 {
        wing_loading(self.mass_kg, self.wing_area_m2, self.gravity)
    }

    /// Wing aspect ratio $\mathrm{AR} = b^2 / S$.
    pub fn aspect_ratio(&self) -> f64 {
        (self.wingspan_m * self.wingspan_m) / self.wing_area_m2
    }

    /// Minimum level-flight airspeed $V_{\min} = \sqrt{\frac{2 m g}{\rho S C_{L,\max}}}$ in m/s.
    pub fn minimum_speed(&self) -> f64 {
        minimum_flight_speed(
            self.mass_kg,
            self.wing_area_m2,
            self.cl_max,
            self.air_density_kg_m3,
            self.gravity,
        )
    }

    /// Pennycuick (1996, 2008) cruising wingbeat frequency scaling in Hz:
    /// $f = m^{3/8} g^{1/2} b^{-23/24} S^{-1/3} \rho^{-3/8}$.
    pub fn wingbeat_frequency(&self) -> f64 {
        pennycuick_wingbeat_frequency(
            self.mass_kg,
            self.wingspan_m,
            self.wing_area_m2,
            self.air_density_kg_m3,
            self.gravity,
        )
    }
}
