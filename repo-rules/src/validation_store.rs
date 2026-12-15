//! Real-world validation manifests (`crates/*/validation/*.toml`) and
//! provenance-checked CSV datasets (`crates/*/validation/data/*.csv`).
//!
//! Each manifest records one published real-world measurement or reference
//! table, the engine's deterministically pinned `measured` value, the
//! agreement metric and tolerance, and the Rust test (`proves`) that
//! recomputes and verifies the pin. Every dataset CSV must carry machine-
//! checked provenance header lines and stay within [`MAX_DATASET_BYTES`].

pub use crate::validation_store_check::{
    check_dataset_provenance, check_workspace, load_all, load_crate,
};
pub use crate::validation_store_parse::parse;

/// Maximum allowed size of a committed validation dataset CSV (16 KiB).
pub const MAX_DATASET_BYTES: usize = 16 * 1024;

/// A bibliographic reference for a validation check.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ValidationReference {
    /// Authors, title, and publication venue.
    pub title: String,
    /// Four-digit publication year.
    pub year: u16,
    /// Stable `https://` DOI or archive URL.
    pub url: String,
}

/// How the engine's measurement is compared against the published reference.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ValidationMetric {
    /// Dimensionless ratio `simulated / published` (target `1.0`).
    Ratio,
    /// Absolute difference `|simulated - published|` (or direct magnitude error).
    AbsError,
    /// Relative error `|simulated - published| / |published|`.
    RelError,
    /// Root-mean-square error in the stated physical unit.
    Rms,
    /// CIEDE2000 perceptual colour difference ΔE₀₀.
    DeltaE,
}

impl ValidationMetric {
    /// Canonical manifest and JSON string name.
    pub fn as_str(self) -> &'static str {
        match self {
            ValidationMetric::Ratio => "ratio",
            ValidationMetric::AbsError => "abs_error",
            ValidationMetric::RelError => "rel_error",
            ValidationMetric::Rms => "rms",
            ValidationMetric::DeltaE => "deltaE",
        }
    }

    pub(crate) fn parse(s: &str) -> Result<Self, String> {
        match s {
            "ratio" => Ok(ValidationMetric::Ratio),
            "abs_error" => Ok(ValidationMetric::AbsError),
            "rel_error" => Ok(ValidationMetric::RelError),
            "rms" => Ok(ValidationMetric::Rms),
            "deltaE" => Ok(ValidationMetric::DeltaE),
            other => Err(format!(
                "unknown metric `{other}` (expected ratio, abs_error, rel_error, rms, or deltaE)"
            )),
        }
    }
}

/// Enforcement level of a validation check.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ValidationLevel {
    /// Hard requirement; failure breaks CI and turns the status row red.
    Required,
    /// Target agreement band; misses are reported clearly.
    Target,
    /// Observational comparison with expected model-structure scatter; shown in amber.
    Advisory,
}

impl ValidationLevel {
    /// Canonical manifest and JSON string name.
    pub fn as_str(self) -> &'static str {
        match self {
            ValidationLevel::Required => "required",
            ValidationLevel::Target => "target",
            ValidationLevel::Advisory => "advisory",
        }
    }

    pub(crate) fn parse(s: &str) -> Result<Self, String> {
        match s {
            "required" => Ok(ValidationLevel::Required),
            "target" => Ok(ValidationLevel::Target),
            "advisory" => Ok(ValidationLevel::Advisory),
            other => Err(format!(
                "unknown level `{other}` (expected required, target, or advisory)"
            )),
        }
    }
}

/// Whether the check validates against a published model table or physical observations.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ValidationKind {
    /// Reproduces a published reference table or closed-form definition.
    Fidelity,
    /// Compares against laboratory or field observations.
    Observation,
}

impl ValidationKind {
    /// Canonical manifest and JSON string name.
    pub fn as_str(self) -> &'static str {
        match self {
            ValidationKind::Fidelity => "fidelity",
            ValidationKind::Observation => "observation",
        }
    }

    pub(crate) fn parse(s: &str) -> Result<Self, String> {
        match s {
            "fidelity" => Ok(ValidationKind::Fidelity),
            "observation" => Ok(ValidationKind::Observation),
            other => Err(format!(
                "unknown kind `{other}` (expected fidelity or observation)"
            )),
        }
    }
}

/// One `(x, published, simulated)` point for expandable curve comparisons on the status page.
#[derive(Clone, Debug, PartialEq)]
pub struct ValidationCurvePoint {
    /// Independent coordinate (e.g. dimensionless time `T`).
    pub x: f64,
    /// Published experimental or reference value.
    pub published: f64,
    /// Value produced by the simbiguity engine.
    pub simulated: f64,
}

/// Parsed contents of one `crates/<engine>/validation/<slug>.toml` manifest.
#[derive(Clone, Debug, PartialEq)]
pub struct ValidationManifest {
    /// Unique kebab-case identifier (matches the manifest filename stem).
    pub id: String,
    /// Owning crate directory name (populated when loaded from disk).
    pub krate: String,
    /// Human-readable check title shown on the status page.
    pub title: String,
    /// Physical quantity being compared.
    pub quantity: String,
    /// Physical unit (or `"dimensionless"`).
    pub unit: String,
    /// Scalar published reference value, if the comparison reduces to one target number.
    pub published: Option<f64>,
    /// Relative dataset path under `crates/<engine>/validation/` (e.g. `"data/foo.csv"`).
    pub dataset: Option<String>,
    /// Deterministically computed value pinned by the crate's validation test.
    pub measured: f64,
    /// Agreement metric relating `measured` to `published` or `dataset`.
    pub metric: ValidationMetric,
    /// Allowed error ceiling (or factor ceiling `>= 1.0` / symmetric `±` band `< 1.0` for `ratio`).
    pub tolerance: f64,
    /// Enforcement tier (`required`, `target`, or `advisory`).
    pub level: ValidationLevel,
    /// Whether this check is `fidelity` or `observation`.
    pub kind: ValidationKind,
    /// Published sources for this check.
    pub references: Vec<ValidationReference>,
    /// Rust test path (in `capabilities::proves` shape) that verifies the pin.
    pub proves: String,
    /// Optional explanatory note rendered alongside the row on the status page.
    pub note: Option<String>,
    /// Optional published-vs-simulated curve points for expandable inspection.
    pub curve: Vec<ValidationCurvePoint>,
}

impl ValidationManifest {
    /// Computes the scalar error reported for this check.
    ///
    /// - For `ratio`, returns `|measured - 1.0|`.
    /// - For `abs_error` with a scalar `published` target, returns `|measured - published|`.
    /// - Otherwise returns `measured` directly (already an aggregated error, RMS, or ΔE₀₀).
    pub fn error_value(&self) -> f64 {
        match self.metric {
            ValidationMetric::Ratio => (self.measured - 1.0).abs(),
            ValidationMetric::AbsError => match self.published {
                Some(p) => (self.measured - p).abs(),
                None => self.measured,
            },
            ValidationMetric::RelError | ValidationMetric::Rms | ValidationMetric::DeltaE => {
                self.measured
            }
        }
    }

    /// Whether `measured` satisfies the manifest's declared `tolerance`.
    pub fn within_tolerance(&self) -> bool {
        if !self.measured.is_finite() || !self.tolerance.is_finite() || self.tolerance <= 0.0 {
            return false;
        }
        match self.metric {
            ValidationMetric::Ratio => {
                if self.tolerance >= 1.0 {
                    self.measured >= (1.0 / self.tolerance) && self.measured <= self.tolerance
                } else {
                    (self.measured - 1.0).abs() <= self.tolerance
                }
            }
            ValidationMetric::AbsError => self.error_value() <= self.tolerance,
            ValidationMetric::RelError | ValidationMetric::Rms | ValidationMetric::DeltaE => {
                self.measured <= self.tolerance
            }
        }
    }
}
