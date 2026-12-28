//! [`WalkScene`] implementations driving every `simbiguity-physics-view` demo
//! through the deterministic 600-frame walk-path stutter budget.
//!
//! Each scene starts in an actively animating configuration (using its own
//! scripted actions or live presets where `new()` starts paused or at rest)
//! so the walk measures steady per-frame simulation and render-encoding cost
//! rather than idle sleep frames.

use simbiguity_physics_view::breakage::Breakage;
use simbiguity_physics_view::granular::GranularDemo;
use simbiguity_physics_view::hands::{Hands, Preset as HandsPreset};
use simbiguity_physics_view::mechanisms::{Action as MechanismsAction, Mechanisms};
use simbiguity_physics_view::smooth::Smooth;
use simbiguity_physics_view::softbody::SoftBodies;

/// One `simbiguity-physics-view` demo scene driven through the deterministic
/// walk-path frame budget.
pub trait WalkScene: Sized {
    /// Human-readable scene name used in error and diagnostic messages.
    const NAME: &'static str;

    /// Builds the scene ready to animate without further user input.
    fn build() -> Result<Self, String>;

    /// Advances the scene by one fixed display frame (`real_dt` seconds).
    fn step_frame(&mut self, real_dt: f64) -> Result<(), String>;

    /// Encodes the current frame at `width × height` pixels and returns the
    /// draw command words.
    fn encode_frame(&mut self, width: u32, height: u32) -> &[u32];
}

impl WalkScene for Smooth {
    const NAME: &'static str = "smoothness";

    fn build() -> Result<Self, String> {
        Smooth::new().map_err(|e| format!("smoothness scene: {e:?}"))
    }

    fn step_frame(&mut self, real_dt: f64) -> Result<(), String> {
        self.frame(real_dt)
            .map(|_| ())
            .map_err(|e| format!("physics step: {e:?}"))
    }

    fn encode_frame(&mut self, width: u32, height: u32) -> &[u32] {
        self.encode(width, height)
    }
}

impl WalkScene for Mechanisms {
    const NAME: &'static str = "mechanisms";

    fn build() -> Result<Self, String> {
        let mut view = Mechanisms::new().map_err(|e| format!("mechanisms scene: {e:?}"))?;
        // Drive the room and clockwork bench so neither sits asleep during the walk.
        view.act(MechanismsAction::StartClock);
        view.act(MechanismsAction::BumpLamp);
        view.act(MechanismsAction::PushDoor);
        Ok(view)
    }

    fn step_frame(&mut self, real_dt: f64) -> Result<(), String> {
        self.frame(real_dt)
            .map(|_| ())
            .map_err(|e| format!("mechanisms step: {e:?}"))
    }

    fn encode_frame(&mut self, width: u32, height: u32) -> &[u32] {
        self.encode(width, height)
    }
}

impl WalkScene for Breakage {
    const NAME: &'static str = "breakage";

    fn build() -> Result<Self, String> {
        let mut view = Breakage::new().map_err(|e| format!("breakage scene: {e:?}"))?;
        // Advance past the one-time impact shatter and initial 2 s bounce-to-rest
        // transition so the 600-frame walk measures steady per-frame simulation,
        // shard-mesh packing, and 1440p render encoding across all 16 shards
        // rather than a transient active-to-sleeping regime drop.
        view.seek_steps(120)
            .map_err(|e| format!("breakage seek_steps: {e:?}"))?;
        view.set_paused(false);
        Ok(view)
    }

    fn step_frame(&mut self, real_dt: f64) -> Result<(), String> {
        self.orbit(0.005, 0.0);
        self.frame(real_dt)
            .map(|_| ())
            .map_err(|e| format!("breakage step: {e:?}"))
    }

    fn encode_frame(&mut self, width: u32, height: u32) -> &[u32] {
        self.encode(width, height)
    }
}

impl WalkScene for GranularDemo {
    const NAME: &'static str = "granular";

    fn build() -> Result<Self, String> {
        let mut view = GranularDemo::new().map_err(|e| format!("granular scene: {e:?}"))?;
        // `GranularDemo::new()` pauses on the Hourglass showcase frame; unpause
        // so sand flows steadily through the hourglass neck during the walk.
        view.set_paused(false);
        Ok(view)
    }

    fn step_frame(&mut self, real_dt: f64) -> Result<(), String> {
        self.frame(real_dt)
            .map(|_| ())
            .map_err(|e| format!("granular step: {e:?}"))
    }

    fn encode_frame(&mut self, width: u32, height: u32) -> &[u32] {
        self.encode(width, height)
    }
}

impl WalkScene for SoftBodies {
    const NAME: &'static str = "softbody";

    fn build() -> Result<Self, String> {
        // `SoftBodies::new()` starts unpaused on `BallBounce`.
        SoftBodies::new().map_err(|e| format!("softbody scene: {e:?}"))
    }

    fn step_frame(&mut self, real_dt: f64) -> Result<(), String> {
        self.frame(real_dt)
            .map(|_| ())
            .map_err(|e| format!("softbody step: {e:?}"))
    }

    fn encode_frame(&mut self, width: u32, height: u32) -> &[u32] {
        self.encode(width, height)
    }
}

impl WalkScene for Hands {
    const NAME: &'static str = "hands";

    fn build() -> Result<Self, String> {
        let mut view = Hands::new().map_err(|e| format!("hands scene: {e:?}"))?;
        // `Hands::new()` starts at rest; lift and tilt the puzzle box so the
        // hand grip and rolling marble stay active throughout the walk.
        view.preset(HandsPreset::BoxTilted)
            .map_err(|e| format!("hands preset: {e:?}"))?;
        Ok(view)
    }

    fn step_frame(&mut self, real_dt: f64) -> Result<(), String> {
        self.frame(real_dt)
            .map(|_| ())
            .map_err(|e| format!("hands step: {e:?}"))
    }

    fn encode_frame(&mut self, width: u32, height: u32) -> &[u32] {
        self.encode(width, height)
    }
}
