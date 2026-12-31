//! Feature toggle flags for [`crate::look::Look`].

/// Which realistic effects a [`crate::look::Look`] switches on.
///
/// Start from [`LookFlags::ALL`] and turn individual effects off with
/// `without_*` for teaching comparisons.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LookFlags {
    /// Shadow maps for scene lights (budgeted by [`crate::shadow_pass::ShadowBudget`]).
    pub shadows: bool,
    /// Automatic irradiance probes for diffuse bounce light.
    pub probes: bool,
    /// Ground-truth screen-space ambient occlusion (GTAO).
    pub ao: bool,
    /// Screen-space reflections (SSR).
    pub reflections: bool,
    /// Short screen-space ray-marched contact shadows grounding objects.
    pub contact_shadows: bool,
    /// Temporal anti-aliasing (TAA) and upsampling.
    pub taa: bool,
    /// Energy-preserving dual-filter lens bloom.
    pub bloom: bool,
    /// Filmic tone mapping (AgX-style curve) in physical light units.
    pub filmic: bool,
    /// Histogram-driven camera auto-exposure ([`crate::eye::AutoExposure`]).
    pub auto_exposure: bool,
    /// Frame-time-driven dynamic resolution ([`crate::taa::RenderScaleGovernor`]).
    pub dynamic_resolution: bool,
    /// Physical camera lens & sensor effects (depth of field, motion blur,
    /// vignetting, grain and grading LUT) with tasteful defaults.
    pub camera_effects: bool,
    /// Volumetric light in the air (froxel shafts, fog and aerial perspective).
    pub air: bool,
}

impl LookFlags {
    /// Every realistic effect switched on.
    pub const ALL: LookFlags = LookFlags {
        shadows: true,
        probes: true,
        ao: true,
        reflections: true,
        contact_shadows: true,
        taa: true,
        bloom: true,
        filmic: true,
        auto_exposure: true,
        dynamic_resolution: true,
        camera_effects: true,
        air: true,
    };

    /// Every optional effect switched off (filmic tone mapping still controllable).
    pub const NONE: LookFlags = LookFlags {
        shadows: false,
        probes: false,
        ao: false,
        reflections: false,
        contact_shadows: false,
        taa: false,
        bloom: false,
        filmic: false,
        auto_exposure: false,
        dynamic_resolution: false,
        camera_effects: false,
        air: false,
    };

    /// Returns a copy with shadow maps set to `on`.
    pub const fn with_shadows(mut self, on: bool) -> LookFlags {
        self.shadows = on;
        self
    }

    /// Returns a copy with shadow maps switched off.
    pub const fn without_shadows(self) -> LookFlags {
        self.with_shadows(false)
    }

    /// Returns a copy with irradiance probes set to `on`.
    pub const fn with_probes(mut self, on: bool) -> LookFlags {
        self.probes = on;
        self
    }

    /// Returns a copy with irradiance probes switched off.
    pub const fn without_probes(self) -> LookFlags {
        self.with_probes(false)
    }

    /// Returns a copy with screen-space ambient occlusion set to `on`.
    pub const fn with_ao(mut self, on: bool) -> LookFlags {
        self.ao = on;
        self
    }

    /// Returns a copy with screen-space ambient occlusion switched off.
    pub const fn without_ao(self) -> LookFlags {
        self.with_ao(false)
    }

    /// Returns a copy with screen-space reflections set to `on`.
    pub const fn with_reflections(mut self, on: bool) -> LookFlags {
        self.reflections = on;
        self
    }

    /// Returns a copy with screen-space reflections switched off.
    pub const fn without_reflections(self) -> LookFlags {
        self.with_reflections(false)
    }

    /// Returns a copy with screen-space contact shadows set to `on`.
    pub const fn with_contact_shadows(mut self, on: bool) -> LookFlags {
        self.contact_shadows = on;
        self
    }

    /// Returns a copy with screen-space contact shadows switched off.
    pub const fn without_contact_shadows(self) -> LookFlags {
        self.with_contact_shadows(false)
    }

    /// Returns a copy with temporal anti-aliasing set to `on`.
    pub const fn with_taa(mut self, on: bool) -> LookFlags {
        self.taa = on;
        self
    }

    /// Returns a copy with temporal anti-aliasing switched off.
    pub const fn without_taa(self) -> LookFlags {
        self.with_taa(false)
    }

    /// Returns a copy with lens bloom set to `on`.
    pub const fn with_bloom(mut self, on: bool) -> LookFlags {
        self.bloom = on;
        self
    }

    /// Returns a copy with lens bloom switched off.
    pub const fn without_bloom(self) -> LookFlags {
        self.with_bloom(false)
    }

    /// Returns a copy with filmic tone mapping set to `on`.
    pub const fn with_filmic(mut self, on: bool) -> LookFlags {
        self.filmic = on;
        self
    }

    /// Returns a copy with filmic tone mapping switched off.
    pub const fn without_filmic(self) -> LookFlags {
        self.with_filmic(false)
    }

    /// Returns a copy with auto-exposure set to `on`.
    pub const fn with_auto_exposure(mut self, on: bool) -> LookFlags {
        self.auto_exposure = on;
        self
    }

    /// Returns a copy with auto-exposure switched off.
    pub const fn without_auto_exposure(self) -> LookFlags {
        self.with_auto_exposure(false)
    }

    /// Returns a copy with dynamic resolution set to `on`.
    pub const fn with_dynamic_resolution(mut self, on: bool) -> LookFlags {
        self.dynamic_resolution = on;
        self
    }

    /// Returns a copy with dynamic resolution switched off.
    pub const fn without_dynamic_resolution(self) -> LookFlags {
        self.with_dynamic_resolution(false)
    }

    /// Returns a copy with physical camera effects set to `on`.
    pub const fn with_camera_effects(mut self, on: bool) -> LookFlags {
        self.camera_effects = on;
        self
    }

    /// Returns a copy with physical camera effects switched off.
    pub const fn without_camera_effects(self) -> LookFlags {
        self.with_camera_effects(false)
    }

    /// Returns a copy with volumetric air set to `on`.
    pub const fn with_air(mut self, on: bool) -> LookFlags {
        self.air = on;
        self
    }

    /// Returns a copy with volumetric air switched off.
    pub const fn without_air(self) -> LookFlags {
        self.with_air(false)
    }
}

impl Default for LookFlags {
    fn default() -> LookFlags {
        LookFlags::ALL
    }
}
