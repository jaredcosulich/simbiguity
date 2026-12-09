//! Layered bedrock stratigraphy backed by cited rock erodibilities and talus
//! angles from `simbiguity-materials`.

use alloc::vec;
use alloc::vec::Vec;

use crate::error::TerrainError;

/// Geological rock or regolith type corresponding to a cited entry in
/// `simbiguity-materials`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum RockKind {
    /// Hard crystalline igneous bedrock (`"granite"`): lowest erodibility,
    /// forms resistant caprock and steep ledges.
    Granite = 0,
    /// Foliated metamorphic bedrock (`"slate"`).
    Slate = 1,
    /// Clastic sedimentary bedrock (`"sandstone"`): erodes faster than granite
    /// or limestone, undercutting caprock into mesas.
    Sandstone = 2,
    /// Carbonate sedimentary bedrock (`"limestone"`).
    Limestone = 3,
    /// Unconsolidated regolith / soil (`"soil"`): highest erodibility, 34°
    /// angle of repose.
    Soil = 4,
}

impl RockKind {
    /// Stable material id in `simbiguity-materials::catalog`.
    pub const fn material_id(self) -> &'static str {
        match self {
            RockKind::Granite => "granite",
            RockKind::Slate => "slate",
            RockKind::Sandstone => "sandstone",
            RockKind::Limestone => "limestone",
            RockKind::Soil => "soil",
        }
    }

    /// Numeric layer code (`0..=4`) exported for render masks.
    pub const fn code(self) -> u8 {
        self as u8
    }

    /// Looks up the cited stream-power erodibility `K` (`yr⁻¹` at `m = 0.5,
    /// n = 1.0`) and critical talus angle (radians) from `simbiguity-materials`.
    pub fn geology(self) -> (f64, f64) {
        if let Ok(mat) = simbiguity_materials::find(self.material_id()) {
            if let Some(g) = mat.geology {
                return (g.erodibility.value, g.talus_angle.value);
            }
        }
        // Fallback constants identical to catalog defaults (unreachable when
        // catalog entries carry geology, kept to satisfy deny(unwrap_used)).
        match self {
            RockKind::Granite => (1.5e-6, 40.0 * (core::f64::consts::PI / 180.0)),
            RockKind::Slate => (4.0e-6, 38.0 * (core::f64::consts::PI / 180.0)),
            RockKind::Sandstone => (1.8e-5, 35.0 * (core::f64::consts::PI / 180.0)),
            RockKind::Limestone => (6.0e-6, 37.0 * (core::f64::consts::PI / 180.0)),
            RockKind::Soil => (1.2e-4, 34.0 * (core::f64::consts::PI / 180.0)),
        }
    }

    /// Cited stream-power erodibility `K` (`yr⁻¹`).
    pub fn erodibility(self) -> f64 {
        self.geology().0
    }

    /// Cited critical talus angle of repose, radians.
    pub fn talus_angle(self) -> f64 {
        self.geology().1
    }
}

/// One horizontal rock stratum in a vertical geological column.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RockLayer {
    /// Rock material kind (granite, slate, sandstone, limestone, or soil).
    pub rock: RockKind,
    /// Top elevation of this stratum in metres (`f64::INFINITY` for the topmost
    /// unbounded layer). A cell at elevation `h` exposes the lowest stratum
    /// whose `top_elevation >= h` (or the topmost stratum if above all tops).
    pub top_elevation: f64,
    /// Stream-power erodibility `K` (`yr⁻¹`) used for this stratum.
    pub erodibility: f64,
    /// Critical talus angle (radians) used for this stratum.
    pub talus_angle: f64,
}

impl RockLayer {
    /// Creates a stratum of `rock` extending up to `top_elevation` metres,
    /// reading erodibility and talus angle from `simbiguity-materials`.
    pub fn from_catalog(rock: RockKind, top_elevation: f64) -> RockLayer {
        let (erodibility, talus_angle) = rock.geology();
        RockLayer {
            rock,
            top_elevation,
            erodibility,
            talus_angle,
        }
    }

    /// Creates a stratum directly from a `simbiguity-materials` material id
    /// (`"granite"`, `"slate"`, `"sandstone"`, `"limestone"`, or `"soil"`).
    pub fn from_material_id(id: &str, top_elevation: f64) -> Result<RockLayer, TerrainError> {
        let rock = match id {
            "granite" => RockKind::Granite,
            "slate" => RockKind::Slate,
            "sandstone" => RockKind::Sandstone,
            "limestone" => RockKind::Limestone,
            "soil" => RockKind::Soil,
            _ => return Err(TerrainError::UnknownRock),
        };
        let mat = simbiguity_materials::find(id).map_err(|_| TerrainError::UnknownRock)?;
        let g = mat.geology.ok_or(TerrainError::UnknownRock)?;
        Ok(RockLayer {
            rock,
            top_elevation,
            erodibility: g.erodibility.value,
            talus_angle: g.talus_angle.value,
        })
    }

    /// Overrides the stratum's erodibility `K` (`yr⁻¹`).
    pub fn with_erodibility(mut self, erodibility: f64) -> Result<RockLayer, TerrainError> {
        if !erodibility.is_finite() || erodibility < 0.0 {
            return Err(TerrainError::InvalidParameter("erodibility"));
        }
        self.erodibility = erodibility;
        Ok(self)
    }

    /// Overrides the stratum's critical talus angle (radians, `0 < angle < π/2`).
    pub fn with_talus_angle(mut self, talus_angle: f64) -> Result<RockLayer, TerrainError> {
        if !talus_angle.is_finite()
            || talus_angle <= 0.0
            || talus_angle >= core::f64::consts::FRAC_PI_2
        {
            return Err(TerrainError::InvalidParameter("talus_angle"));
        }
        self.talus_angle = talus_angle;
        Ok(self)
    }
}

/// Vertical stack of horizontal rock layers ordered from bottom to top.
///
/// As rivers incise downward through elevation `h`, each cell exposes the
/// stratum spanning `h`, giving hard caprock (granite) slow incision and
/// cliffs while softer underlying strata (sandstone, soil) erode rapidly into
/// stepped ledges and mesas.
#[derive(Debug, Clone, PartialEq)]
pub struct Layers {
    strata: Vec<RockLayer>,
}

impl Layers {
    /// Constructs a layered rock column from an ordered slice of bottom-to-top
    /// strata.
    pub fn new(strata: Vec<RockLayer>) -> Result<Layers, TerrainError> {
        if strata.is_empty() {
            return Err(TerrainError::EmptyLayers);
        }
        Ok(Layers { strata })
    }

    /// Uniform single-rock column extending across all elevations.
    pub fn uniform(rock: RockKind) -> Layers {
        Layers {
            strata: vec![RockLayer::from_catalog(rock, f64::INFINITY)],
        }
    }

    /// Uniform single-rock column with custom erodibility `K` and talus angle.
    pub fn uniform_custom(
        rock: RockKind,
        erodibility: f64,
        talus_angle: f64,
    ) -> Result<Layers, TerrainError> {
        let layer = RockLayer::from_catalog(rock, f64::INFINITY)
            .with_erodibility(erodibility)?
            .with_talus_angle(talus_angle)?;
        Ok(Layers {
            strata: vec![layer],
        })
    }

    /// Classic mesa stratigraphy: resistant slate basement (`< 35 m`), soft
    /// sandstone (`35..105 m`), soft soil/shale (`105..145 m`), capped by a
    /// hard granite table (`>= 145 m`).
    pub fn mesa_cap() -> Layers {
        Layers {
            strata: vec![
                RockLayer::from_catalog(RockKind::Slate, 35.0),
                RockLayer::from_catalog(RockKind::Sandstone, 105.0),
                RockLayer::from_catalog(RockKind::Soil, 145.0),
                RockLayer::from_catalog(RockKind::Granite, f64::INFINITY),
            ],
        }
    }

    /// Layered sedimentary bedrock typical of canyon plateaus: granite
    /// basement (`< 40 m`), limestone band (`40..95 m`), sandstone (`95..160 m`),
    /// thin soil cover above (`>= 160 m`).
    pub fn sedimentary_stack() -> Layers {
        Layers {
            strata: vec![
                RockLayer::from_catalog(RockKind::Granite, 40.0),
                RockLayer::from_catalog(RockKind::Limestone, 95.0),
                RockLayer::from_catalog(RockKind::Sandstone, 160.0),
                RockLayer::from_catalog(RockKind::Soil, f64::INFINITY),
            ],
        }
    }

    /// All strata in bottom-to-top order.
    pub fn strata(&self) -> &[RockLayer] {
        &self.strata
    }

    /// Looks up the exposed rock stratum at elevation `h` (metres), returning
    /// `(rock_code, &RockLayer)`.
    #[inline]
    pub fn at_elevation(&self, h: f64) -> (u8, &RockLayer) {
        for layer in &self.strata {
            if h <= layer.top_elevation {
                return (layer.rock.code(), layer);
            }
        }
        // `Layers::new` guarantees non-empty `strata`.
        let last = &self.strata[self.strata.len() - 1];
        (last.rock.code(), last)
    }

    /// Scales every stratum's erodibility by `factor` (must be finite and `>= 0`).
    pub fn scale_erodibility(&mut self, factor: f64) -> Result<(), TerrainError> {
        if !factor.is_finite() || factor < 0.0 {
            return Err(TerrainError::InvalidParameter("erodibility_scale"));
        }
        for s in &mut self.strata {
            s.erodibility *= factor;
        }
        Ok(())
    }
}
