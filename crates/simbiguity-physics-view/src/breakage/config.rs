//! Configuration types and boot parameter resolution for [`super::Breakage`].

use super::scenes::showcase_steps;

/// Selectable floor materials for the Breakage demo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FloorKind {
    /// Granite stone floor (`E = 52 GPa`): hard impact, high Hertz stress.
    Stone,
    /// Oak hardwood floor (`E = 12.3 GPa`): moderate compliance.
    Oak,
    /// Plush wool carpet (`E = 200 kPa`): cushions impacts, glass survives.
    Carpet,
}

impl FloorKind {
    /// Maps a numeric ABI index (`0..=2`) to a floor material.
    pub fn from_index(i: u32) -> Option<Self> {
        match i {
            0 => Some(Self::Stone),
            1 => Some(Self::Oak),
            2 => Some(Self::Carpet),
            _ => None,
        }
    }

    /// Numeric ABI index of this floor material.
    pub fn index(self) -> u32 {
        match self {
            Self::Stone => 0,
            Self::Oak => 1,
            Self::Carpet => 2,
        }
    }

    /// Catalog material id used by `simbiguity-physics`.
    pub fn material_id(self) -> &'static str {
        match self {
            Self::Stone => "granite",
            Self::Oak => "oak",
            Self::Carpet => "wool-carpet",
        }
    }

    /// Floor restitution for rigid-body bounces.
    pub(crate) fn restitution(self) -> f64 {
        match self {
            Self::Stone => 0.22,
            Self::Oak => 0.30,
            Self::Carpet => 0.12,
        }
    }
}

/// Selectable showcase scenes in the Breakage demo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BreakagePreset {
    /// Glass knocked off a 0.75 m table onto granite stone (shatters).
    GlassOnStone,
    /// Same glass knocked off the 0.75 m table onto wool carpet (survives).
    GlassOnCarpet,
    /// Porcelain cups dropped from three heights: chip → split → shatter.
    PorcelainHeights,
    /// Steel ball launched through a framed glass window pane.
    WindowPane,
    /// Interactive drop bench: glass, porcelain and brass cups from a slider height.
    DropBench,
}

impl BreakagePreset {
    /// Maps a numeric ABI index (`0..=4`) to a preset.
    pub fn from_index(i: u32) -> Option<Self> {
        match i {
            0 => Some(Self::GlassOnStone),
            1 => Some(Self::GlassOnCarpet),
            2 => Some(Self::PorcelainHeights),
            3 => Some(Self::WindowPane),
            4 => Some(Self::DropBench),
            _ => None,
        }
    }

    /// Default floor for this preset.
    pub fn default_floor(self) -> FloorKind {
        match self {
            Self::GlassOnStone | Self::WindowPane | Self::DropBench => FloorKind::Stone,
            Self::GlassOnCarpet => FloorKind::Carpet,
            Self::PorcelainHeights => FloorKind::Oak,
        }
    }
}

/// Initial boot configuration for [`super::Breakage::with_config`].
///
/// Leaving `floor`, `drop_height`, `seed`, and `steps` as `None` reproduces
/// `Breakage::new()` followed by `load_preset(preset)` (fast-forwarding to the
/// showcase moment and pausing). Setting any override reproduces calling the
/// corresponding setter(s) after `load_preset` while building the physics world
/// and furnished kitchen only once.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BreakageConfig {
    /// Active showcase preset (default: [`BreakagePreset::GlassOnStone`]).
    pub preset: BreakagePreset,
    /// Optional floor override (`None` uses `preset.default_floor()`).
    pub floor: Option<FloorKind>,
    /// Optional drop height override in metres (`None` uses `0.75`).
    pub drop_height: Option<f64>,
    /// Optional deterministic Weibull/Voronoi seed override (`None` uses `42`).
    pub seed: Option<u64>,
    /// Optional explicit fixed-step seek count (`None` fast-forwards to the
    /// preset's showcase moment when no setter overrides are given, or `0` when
    /// `floor`, `drop_height`, or `seed` is overridden).
    pub steps: Option<usize>,
}

impl Default for BreakageConfig {
    fn default() -> Self {
        Self {
            preset: BreakagePreset::GlassOnStone,
            floor: None,
            drop_height: None,
            seed: None,
            steps: None,
        }
    }
}

/// Normalized boot parameters derived from [`BreakageConfig`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct ResolvedBreakageConfig {
    pub(crate) preset: BreakagePreset,
    pub(crate) floor: FloorKind,
    pub(crate) drop_height: f64,
    pub(crate) seed: u64,
    pub(crate) initial_steps: usize,
    pub(crate) initial_paused: bool,
}

impl BreakageConfig {
    /// Resolves defaults, clamping bounds, and initial fast-forward/pause
    /// behavior so [`super::Breakage::with_config`] matches legacy boot calls.
    pub(crate) fn resolve(self) -> ResolvedBreakageConfig {
        let floor = self.floor.unwrap_or_else(|| self.preset.default_floor());
        let drop_height = match self.drop_height {
            Some(h) if h.is_finite() => h.clamp(0.10, 2.50),
            _ => 0.75,
        };
        let seed = self.seed.map_or(42, |s| s.max(1));
        let has_override = self.floor.is_some()
            || self.drop_height.is_some()
            || self.seed.is_some()
            || self.steps.is_some();
        let (initial_steps, initial_paused) = match self.steps {
            Some(steps) => (steps, false),
            None if has_override => (0, false),
            None => (showcase_steps(self.preset), true),
        };
        ResolvedBreakageConfig {
            preset: self.preset,
            floor,
            drop_height,
            seed,
            initial_steps,
            initial_paused,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `BreakageConfig::resolve` applies preset default floors and showcase
    /// fast-forward steps when no overrides are given, matching legacy
    /// `load_preset` boot state.
    #[test]
    fn resolve_defaults_match_preset_showcase_state() {
        let def = BreakageConfig::default().resolve();
        assert_eq!(def.preset, BreakagePreset::GlassOnStone);
        assert_eq!(def.floor, FloorKind::Stone);
        assert_eq!(def.drop_height, 0.75);
        assert_eq!(def.seed, 42);
        assert_eq!(
            def.initial_steps,
            showcase_steps(BreakagePreset::GlassOnStone)
        );
        assert!(def.initial_paused);

        let carpet = BreakageConfig {
            preset: BreakagePreset::GlassOnCarpet,
            ..BreakageConfig::default()
        }
        .resolve();
        assert_eq!(carpet.floor, FloorKind::Carpet);
        assert_eq!(
            carpet.initial_steps,
            showcase_steps(BreakagePreset::GlassOnCarpet)
        );
        assert!(carpet.initial_paused);

        let porcelain = BreakageConfig {
            preset: BreakagePreset::PorcelainHeights,
            ..BreakageConfig::default()
        }
        .resolve();
        assert_eq!(porcelain.floor, FloorKind::Oak);
        assert_eq!(
            porcelain.initial_steps,
            showcase_steps(BreakagePreset::PorcelainHeights)
        );
        assert!(porcelain.initial_paused);
    }

    /// `BreakageConfig::resolve` clamps finite drop heights to `0.10..=2.50`,
    /// ignores non-finite heights, clamps zero seed to `1`, and disables
    /// showcase fast-forward whenever a setter override or explicit step count
    /// is supplied.
    #[test]
    fn resolve_clamps_overrides_and_sets_step_policy() {
        let low = BreakageConfig {
            preset: BreakagePreset::DropBench,
            floor: Some(FloorKind::Oak),
            drop_height: Some(0.01),
            seed: Some(0),
            steps: None,
        }
        .resolve();
        assert_eq!(low.floor, FloorKind::Oak);
        assert_eq!(low.drop_height, 0.10);
        assert_eq!(low.seed, 1);
        assert_eq!(low.initial_steps, 0);
        assert!(!low.initial_paused);

        let high = BreakageConfig {
            preset: BreakagePreset::DropBench,
            floor: None,
            drop_height: Some(9.5),
            seed: Some(99),
            steps: Some(25),
        }
        .resolve();
        assert_eq!(high.floor, FloorKind::Stone);
        assert_eq!(high.drop_height, 2.50);
        assert_eq!(high.seed, 99);
        assert_eq!(high.initial_steps, 25);
        assert!(!high.initial_paused);

        let nan_h = BreakageConfig {
            preset: BreakagePreset::WindowPane,
            floor: None,
            drop_height: Some(f64::NAN),
            seed: None,
            steps: None,
        }
        .resolve();
        assert_eq!(nan_h.drop_height, 0.75);
        assert_eq!(nan_h.initial_steps, 0);
        assert!(!nan_h.initial_paused);
    }

    /// `FloorKind` and `BreakagePreset` index mappings round-trip cleanly and
    /// return `None` for out-of-range indices.
    #[test]
    fn enum_index_roundtrips_and_bounds() {
        for (idx, floor, mat) in [
            (0, FloorKind::Stone, "granite"),
            (1, FloorKind::Oak, "oak"),
            (2, FloorKind::Carpet, "wool-carpet"),
        ] {
            assert_eq!(FloorKind::from_index(idx), Some(floor));
            assert_eq!(floor.index(), idx);
            assert_eq!(floor.material_id(), mat);
            assert!(floor.restitution() > 0.0 && floor.restitution() < 1.0);
        }
        assert_eq!(FloorKind::from_index(3), None);

        for (idx, preset) in [
            (0, BreakagePreset::GlassOnStone),
            (1, BreakagePreset::GlassOnCarpet),
            (2, BreakagePreset::PorcelainHeights),
            (3, BreakagePreset::WindowPane),
            (4, BreakagePreset::DropBench),
        ] {
            assert_eq!(BreakagePreset::from_index(idx), Some(preset));
        }
        assert_eq!(BreakagePreset::from_index(5), None);
    }
}
