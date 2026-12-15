//! Live 3D nocturnal arctic fjord & Dipole Magnetic Bottle showcase view
//! composing `simbiguity-aurora`, `simbiguity-colour`, and `simbiguity-render`.

use std::string::String;

use simbiguity_aurora::{AuroraConfig, AuroraCurtainSim, AuroraError, AuroraInput};
use simbiguity_core::{Seconds, Simulation};
use simbiguity_render::{
    encode_frame, CommandBuffer, FrameBuf, Look, LookFlags, OrbitCamera, Scene,
};

use crate::dipole_mesh::bake_earth_oval_texture;
use crate::dipole_scene::DipoleBottleState;
use crate::dipole_view::{build_dipole_scene, refresh_dipole_visuals, DipoleHandles};
use crate::fjord_view::{
    build_fjord_scene, refresh_fjord_visuals, refresh_fjord_water, FjordHandles,
};
use crate::presets::{preset_camera, PresetKind};
use crate::readouts::format_readouts;
use crate::spectral::SpectralPrimaries;

/// Running 3D aurora showcase scene (either nocturnal arctic fjord with HDR
/// spectral curtains or 3D Earth dipole magnetic bottle).
pub struct AuroraView {
    /// Active preset (`Quiet`, `Substorm`, `Sar`, or `Dipole`).
    pub kind: PresetKind,
    /// Kelvin-Helmholtz folding aurora curtain engine (`simbiguity-aurora`).
    pub sim: AuroraCurtainSim,
    /// Live Boris-integrated dipole magnetic bottle state.
    dipole_state: DipoleBottleState,
    /// CIE 1931 spectral primaries from `simbiguity-colour`.
    primaries: SpectralPrimaries,
    /// 3D HDR/PBR scene.
    pub scene: Scene,
    /// Orbitable camera.
    pub camera: OrbitCamera,
    fjord: FjordHandles,
    dipole: DipoleHandles,
    mesh_version: u32,
    buf: FrameBuf,
    out: CommandBuffer,
    text: String,
}

impl AuroraView {
    /// Constructs a new 3D aurora showcase scene for `kind` and pre-warms the
    /// curtain folds so the opening frame looks richly alive.
    pub fn new(kind: PresetKind) -> Result<Self, AuroraError> {
        let (kp, e0, shear) = kind.default_params();
        let config = AuroraConfig {
            ray_count: 96,
            kp_index: kp,
            electron_energy_kev: e0,
            shear_rate: shear,
            span: 112.0,
            seed: 0xA050_5A01 ^ ((kind as u64) << 16),
        };
        let mut sim = AuroraCurtainSim::new(config)?;
        // Advance 3.5 seconds so Kelvin-Helmholtz folds & Alfvénic rays are developed.
        for _ in 0..35 {
            sim.step(Seconds(0.1));
        }

        let dipole_state = DipoleBottleState::new();
        let primaries = SpectralPrimaries::compute();
        let camera = preset_camera(kind);

        let mut scene = Scene::new();
        // Realistic HDR + dual-filter bloom + filmic tone mapping; omit heavy
        // software-WebGL ray-marching passes (SSR/GTAO/shadows/TAA/probes) so
        // interactive frames stay responsive while the fjord water renders
        // live Fresnel-rippled aurora reflections + clearcoat.
        Look::teaching(
            LookFlags::ALL
                .without_shadows()
                .without_probes()
                .without_ao()
                .without_reflections()
                .without_contact_shadows()
                .without_taa()
                .without_auto_exposure()
                .without_dynamic_resolution()
                .without_camera_effects(),
        )
        .apply_to_scene(&mut scene);
        scene.post.bloom = 0.085;
        scene.post.spread = 0.58;
        scene.post.glow = 0.40;

        let mut view = Self {
            kind,
            sim,
            dipole_state,
            primaries,
            scene,
            camera,
            fjord: FjordHandles::default(),
            dipole: DipoleHandles::default(),
            mesh_version: 1,
            buf: FrameBuf::new(),
            out: CommandBuffer::new(),
            text: String::new(),
        };

        if kind.is_fjord() {
            view.fjord = build_fjord_scene(&mut view.scene, kind, &view.sim);
            view.sync_fjord();
        } else {
            view.dipole = build_dipole_scene(
                &mut view.scene,
                view.sim.state().kp_index,
                &view.dipole_state,
            );
            view.sync_dipole();
        }
        Ok(view)
    }

    fn sync_fjord(&mut self) {
        let eye = self.camera.eye();
        refresh_fjord_visuals(
            &mut self.scene,
            &self.fjord,
            &self.sim,
            &self.primaries,
            eye,
        );
        self.mesh_version = self.mesh_version.wrapping_add(1).max(1);
        self.refresh_readouts();
    }

    fn sync_dipole(&mut self) {
        refresh_dipole_visuals(&mut self.scene, &self.dipole, &self.dipole_state);
        self.mesh_version = self.mesh_version.wrapping_add(1).max(1);
        self.refresh_readouts();
    }

    /// Advances the active aurora simulation by `dt_s` seconds.
    pub fn step(&mut self, dt_s: f64) {
        if !(dt_s.is_finite() && dt_s > 0.0) {
            return;
        }
        let clamped = dt_s.min(2.0);
        let sub = 0.05;
        let mut rem = clamped;
        while rem > 1e-6 {
            let h = rem.min(sub);
            self.sim.step(Seconds(h));
            if !self.kind.is_fjord() {
                self.dipole_state.advance(h);
            }
            rem -= h;
        }
        if self.kind.is_fjord() {
            self.sync_fjord();
        } else {
            self.sync_dipole();
        }
    }

    /// Updates geomagnetic `kp` (`0..=9`) and characteristic electron energy `e0_kev` (`0.2..=25.0`).
    pub fn set_params(&mut self, kp: f64, e0_kev: f64) {
        self.sim.apply(AuroraInput::SetKp(kp));
        self.sim.apply(AuroraInput::SetElectronEnergyKev(e0_kev));
        if self.kind.is_fjord() {
            self.sync_fjord();
        } else {
            if let Some(tex_id) = self.dipole.earth_tex {
                if let Some(tex) = self.scene.textures.get_mut(tex_id.0 as usize) {
                    *tex = bake_earth_oval_texture(self.sim.state().kp_index);
                }
            }
            self.sync_dipole();
        }
    }

    /// Triggers a geomagnetic substorm injection pulse.
    pub fn trigger_substorm(&mut self, strength: f64) {
        self.sim.apply(AuroraInput::TriggerSubstormPulse(strength));
        if self.kind.is_fjord() {
            self.sync_fjord();
        } else {
            self.sync_dipole();
        }
    }

    /// Sets orbit camera angles/distance directly (used by URL `#cam=yaw,pitch,dist`).
    pub fn set_camera(&mut self, yaw: f64, pitch: f64, distance: f64) {
        if yaw.is_finite() {
            self.camera.yaw = yaw;
        }
        if pitch.is_finite() {
            self.camera.pitch = pitch;
        }
        if distance.is_finite() && distance > 0.0 {
            self.camera.distance = distance;
        }
        self.camera.clamp();
        if self.kind.is_fjord() {
            let eye = self.camera.eye();
            if refresh_fjord_water(
                &mut self.scene,
                &self.fjord,
                &self.sim,
                &self.primaries,
                eye,
            ) {
                self.mesh_version = self.mesh_version.wrapping_add(1).max(1);
            }
        }
    }

    /// Monotonic mesh/texture revision counter for GPU upload caching.
    pub fn mesh_version(&self) -> u32 {
        self.mesh_version
    }

    /// Bit-exact 64-bit state fingerprint for native-vs-WASM determinism checks.
    pub fn fingerprint(&self) -> u64 {
        self.sim.fingerprint() ^ self.dipole_state.fingerprint().rotate_left(13)
    }

    fn refresh_readouts(&mut self) {
        format_readouts(self.kind, &self.sim, &self.dipole_state, &mut self.text);
    }

    /// Encodes one WebGL2 draw-command buffer frame for viewport `width × height`.
    pub fn encode(&mut self, width: u32, height: u32) -> usize {
        encode_frame(
            &self.scene,
            &self.camera,
            width.max(1),
            height.max(1),
            &mut self.buf,
            &mut self.out,
        );
        self.out.words().len()
    }

    /// Pointer to the encoded draw-command buffer.
    pub fn commands_ptr(&self) -> *const u32 {
        self.out.words().as_ptr()
    }

    /// Pointer to the formatted JSON readouts buffer.
    pub fn text_ptr(&self) -> *const u8 {
        self.text.as_ptr()
    }

    /// Byte length of the formatted JSON readouts buffer.
    pub fn text_len(&self) -> usize {
        self.text.len()
    }
}
