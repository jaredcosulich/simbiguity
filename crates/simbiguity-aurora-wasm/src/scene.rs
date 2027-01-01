//! Live 3D nocturnal arctic fjord & Dipole Magnetic Bottle showcase view
//! composing `simbiguity-aurora`, `simbiguity-colour`, and `simbiguity-render`.

use std::string::String;

use simbiguity_aurora::{AuroraConfig, AuroraCurtainSim, AuroraError, AuroraInput};
use simbiguity_core::{Seconds, Simulation};
use simbiguity_render::{
    encode_frame, CommandBuffer, FrameBuf, Look, LookFlags, OrbitCamera, Scene,
};

use crate::dipole_mesh::bake_earth_oval_texture_into;
use crate::dipole_scene::DipoleBottleState;
use crate::dipole_view::{build_dipole_scene, refresh_dipole_visuals, DipoleHandles};
use crate::fjord_view::{
    build_fjord_scene, refresh_fjord_visuals, refresh_fjord_water, FjordHandles,
};
use crate::presets::{preset_camera, PresetKind};
use crate::readouts::{format_readouts, ReadoutCache};
use crate::spectral::SpectralPrimaries;
use crate::versions::ResourceVersions;

/// Configures realistic HDR + dual-filter bloom + filmic tone mapping while
/// omitting heavy software-WebGL ray-marching passes (SSR/GTAO/shadows/TAA/probes).
fn configure_aurora_look(scene: &mut Scene) {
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
    .apply_to_scene(scene);
    scene.post.bloom = 0.085;
    scene.post.spread = 0.58;
    scene.post.glow = 0.40;
}

/// Allocates an empty `Scene` configured with the aurora `Look::teaching` preset.
#[cfg(test)]
pub(crate) fn new_aurora_scene() -> Scene {
    let mut scene = Scene::new();
    configure_aurora_look(&mut scene);
    scene
}

/// Running 3D aurora showcase scene (either nocturnal arctic fjord with HDR
/// spectral curtains or 3D Earth dipole magnetic bottle).
pub struct AuroraView {
    /// Active preset (`Quiet`, `Substorm`, `Sar`, or `Dipole`).
    pub kind: PresetKind,
    /// Kelvin-Helmholtz folding aurora curtain engine (`simbiguity-aurora`).
    pub sim: AuroraCurtainSim,
    /// Live Boris-integrated dipole magnetic bottle state (allocated only for `Dipole` preset).
    dipole_state: Option<DipoleBottleState>,
    /// CIE 1931 spectral primaries from `simbiguity-colour`.
    primaries: SpectralPrimaries,
    /// 3D HDR/PBR scene.
    pub scene: Scene,
    /// Orbitable camera.
    pub camera: OrbitCamera,
    fjord: FjordHandles,
    dipole: DipoleHandles,
    versions: ResourceVersions,
    readout_cache: ReadoutCache,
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

        let dipole_state = if kind.is_fjord() {
            None
        } else {
            Some(DipoleBottleState::new())
        };
        let primaries = SpectralPrimaries::compute();
        let camera = preset_camera(kind);

        let mut scene = Scene::new();
        configure_aurora_look(&mut scene);

        let mut view = Self {
            kind,
            sim,
            dipole_state,
            primaries,
            scene,
            camera,
            fjord: FjordHandles::default(),
            dipole: DipoleHandles::default(),
            versions: ResourceVersions::new(),
            readout_cache: ReadoutCache::default(),
            buf: FrameBuf::new(),
            out: CommandBuffer::new(),
            text: String::with_capacity(1024),
        };

        if kind.is_fjord() {
            view.fjord = build_fjord_scene(&mut view.scene, kind, &view.sim, &view.primaries);
        } else if let Some(ref ds) = view.dipole_state {
            view.dipole = build_dipole_scene(
                &mut view.scene,
                view.sim.state().kp_index,
                ds,
                &view.primaries,
            );
        }
        view.versions
            .init(view.scene.meshes.len(), view.scene.textures.len());
        if kind.is_fjord() {
            view.sync_fjord();
        } else {
            view.sync_dipole();
        }
        Ok(view)
    }

    /// Constructs an `AuroraView` from pre-built components (used by the
    /// test-only legacy boot reference to compare bit-exact parity and cost).
    #[cfg(test)]
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn from_built_parts(
        kind: PresetKind,
        sim: AuroraCurtainSim,
        dipole_state: DipoleBottleState,
        primaries: SpectralPrimaries,
        scene: Scene,
        camera: OrbitCamera,
        fjord: FjordHandles,
        dipole: DipoleHandles,
        run_sync: bool,
    ) -> Self {
        let mut view = Self {
            kind,
            sim,
            dipole_state: Some(dipole_state),
            primaries,
            scene,
            camera,
            fjord,
            dipole,
            versions: ResourceVersions::new(),
            readout_cache: ReadoutCache::default(),
            buf: FrameBuf::new(),
            out: CommandBuffer::new(),
            text: String::with_capacity(1024),
        };
        view.versions
            .init(view.scene.meshes.len(), view.scene.textures.len());
        if run_sync {
            if kind.is_fjord() {
                view.sync_fjord();
            } else {
                view.sync_dipole();
            }
        } else {
            view.refresh_readouts();
        }
        view
    }

    fn sync_fjord(&mut self) {
        let eye = self.camera.eye();
        let dirty = refresh_fjord_visuals(
            &mut self.scene,
            &mut self.fjord,
            &self.sim,
            &self.primaries,
            eye,
        );
        if dirty.curtain_meshes {
            for i in 0..self.fjord.curtain_meshes.len() {
                let mesh_id = self.fjord.curtain_meshes[i].0;
                self.versions.bump_mesh(mesh_id);
            }
        }
        if dirty.curtain_tex {
            if let Some(tex_id) = self.fjord.curtain_tex {
                self.versions.bump_texture(tex_id);
            }
        }
        if dirty.water_tex {
            if let Some(tex_id) = self.fjord.water_tex {
                self.versions.bump_texture(tex_id);
            }
        }
        if dirty.curtain_meshes || dirty.curtain_tex || dirty.water_tex {
            self.versions.bump_global();
        }
        self.refresh_readouts();
    }

    fn sync_dipole(&mut self) {
        if let Some(ref ds) = self.dipole_state {
            refresh_dipole_visuals(&mut self.scene, &mut self.dipole, ds);
        }
        for id in [self.dipole.trapped_trail_mesh, self.dipole.loss_trail_mesh]
            .into_iter()
            .flatten()
        {
            self.versions.bump_mesh(id);
        }
        self.versions.bump_global();
        self.refresh_readouts();
    }

    fn sync_fjord_water_if_needed(&mut self) {
        if !self.kind.is_fjord() {
            return;
        }
        let eye = self.camera.eye();
        if refresh_fjord_water(
            &mut self.scene,
            &mut self.fjord,
            &self.sim,
            &self.primaries,
            eye,
        ) {
            if let Some(tex_id) = self.fjord.water_tex {
                self.versions.bump_texture(tex_id);
            }
            self.versions.bump_global();
        }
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
            if let Some(ref mut ds) = self.dipole_state {
                ds.advance(h);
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
        let prev_kp = self.sim.state().kp_index.to_bits();
        let prev_e0 = self.sim.state().electron_energy_kev.to_bits();
        self.sim.apply(AuroraInput::SetKp(kp));
        self.sim.apply(AuroraInput::SetElectronEnergyKev(e0_kev));
        if self.sim.state().kp_index.to_bits() == prev_kp
            && self.sim.state().electron_energy_kev.to_bits() == prev_e0
        {
            return;
        }
        if self.kind.is_fjord() {
            self.sync_fjord();
        } else {
            let new_kp = self.sim.state().kp_index;
            let kp_bits = new_kp.to_bits();
            if self.dipole.last_earth_kp_bits != Some(kp_bits) {
                if let Some(tex_id) = self.dipole.earth_tex {
                    if let Some(tex) = self.scene.textures.get_mut(tex_id.0 as usize) {
                        bake_earth_oval_texture_into(tex, new_kp, &self.primaries);
                        self.dipole.last_earth_kp_bits = Some(kp_bits);
                        self.versions.bump_texture(tex_id);
                    }
                }
            }
            self.sync_dipole();
        }
    }

    /// Triggers a geomagnetic substorm injection pulse.
    pub fn trigger_substorm(&mut self, strength: f64) {
        self.sim.apply(AuroraInput::TriggerSubstormPulse(strength));
        if self.kind.is_fjord() {
            self.fjord.last_water_key = None;
            self.sync_fjord();
        } else {
            self.sync_dipole();
        }
    }

    /// Orbits the camera by `(d_yaw, d_pitch)` radians, re-baking the fjord
    /// water reflection texture only when the eye position moves.
    pub fn orbit(&mut self, d_yaw: f64, d_pitch: f64) {
        self.camera.orbit(d_yaw, d_pitch);
        self.sync_fjord_water_if_needed();
    }

    /// Zooms the camera by multiplicative `factor`, re-baking the fjord water
    /// reflection texture only when the eye position moves.
    pub fn zoom(&mut self, factor: f64) {
        self.camera.zoom(factor);
        self.sync_fjord_water_if_needed();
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
        self.sync_fjord_water_if_needed();
    }

    /// Monotonic global mesh/texture revision counter for GPU upload caching.
    pub fn mesh_version(&self) -> u32 {
        self.versions.global()
    }

    /// Monotonic per-mesh revision counter (`0` if `id` is out of range).
    pub fn mesh_version_at(&self, id: u32) -> u32 {
        self.versions.mesh(id)
    }

    /// Monotonic per-texture revision counter (`0` if `id` is out of range).
    pub fn texture_version(&self, id: u32) -> u32 {
        self.versions.texture(id)
    }

    /// Bit-exact 64-bit state fingerprint for native-vs-WASM determinism checks.
    pub fn fingerprint(&self) -> u64 {
        let dipole_fp = self.dipole_state.as_ref().map_or(
            DipoleBottleState::INITIAL_FINGERPRINT,
            DipoleBottleState::fingerprint,
        );
        self.sim.fingerprint() ^ dipole_fp.rotate_left(13)
    }

    fn refresh_readouts(&mut self) {
        format_readouts(
            self.kind,
            &self.sim,
            self.dipole_state.as_ref(),
            &mut self.readout_cache,
            &mut self.text,
        );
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
