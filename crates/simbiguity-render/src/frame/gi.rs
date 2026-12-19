//! The frame's indirect-light work: sending the probe atlas when it has
//! changed, the probe and screen-space uniforms the PBR and reflection
//! shaders read, and the ambient-occlusion and reflection passes
//! ([`crate::screen_gi`]) between drawing the scene and tone mapping it.

use super::{Encoder, FrameBuf};
use crate::commands::{CommandBuffer, Program, Uniform};
use crate::ltc::{LtcTables, LIGHT_LUT_WIDTH, LTC_TABLE_SIZE};
use crate::pipeline::HdrPipeline;
use crate::portals::Level;
#[cfg(feature = "probes")]
use crate::probes::Probes;
#[cfg(feature = "reflection-probes")]
use crate::reflection_probes::ReflectionProbes;
use crate::scene::{LightShape, LightSource, Scene};

/// Ensures `scene` has automatic irradiance probes placed from its room bounds
/// (or portal `level` cell bounds when provided) if none are attached yet.
///
/// No-op when the `probes` feature is disabled.
pub fn ensure_auto_probes(scene: &mut Scene, level: Option<&Level>) -> bool {
    #[cfg(feature = "probes")]
    {
        if scene.probes.is_some() {
            return true;
        }
        scene.probes = match level {
            Some(lvl) => Probes::auto_for_level(scene, lvl),
            None => Probes::auto_for(scene),
        };
        scene.probes.is_some()
    }
    #[cfg(not(feature = "probes"))]
    {
        let _ = level;
        scene.probes.is_some()
    }
}

/// Ensures `scene` has automatic live local reflection probes placed from its
/// room bounds (or portal `level` cell bounds when provided) if none are
/// attached yet.
#[cfg(feature = "reflection-probes")]
pub fn ensure_auto_reflection_probes(scene: &mut Scene, level: Option<&Level>) -> bool {
    if scene.reflection_probes.is_some() {
        return true;
    }
    scene.reflection_probes = match level {
        Some(lvl) => ReflectionProbes::auto_for_level(scene, lvl),
        None => ReflectionProbes::auto_for(scene),
    };
    scene.reflection_probes.is_some()
}

/// Sends `scene`'s probe atlas to the GPU only when the probes have
/// changed since `sent` (the version last sent, updated here). A scene
/// without probes forgets what was sent, so the next probes go across.
#[cfg(feature = "probes")]
pub(super) fn upload_probes(scene: &Scene, sent: &mut Option<u64>, out: &mut CommandBuffer) {
    match &scene.probes {
        Some(p) if *sent != Some(p.version()) && !p.texels().is_empty() => {
            let (aw, ah) = p.atlas_size();
            out.push_upload_probes(aw, ah, p.texels());
            *sent = Some(p.version());
        }
        Some(_) => {}
        None => *sent = None,
    }
}

#[cfg(not(feature = "probes"))]
pub(super) fn upload_probes(_scene: &Scene, sent: &mut Option<u64>, _out: &mut CommandBuffer) {
    *sent = None;
}

/// Sends `scene`'s prefiltered sky IBL octahedral atlas only when its version
/// changes since `sent`.
pub(super) fn upload_sky_ibl(scene: &Scene, sent: &mut Option<u64>, out: &mut CommandBuffer) {
    match &scene.sky_ibl {
        Some(ibl) if *sent != Some(ibl.version) && !ibl.texels.is_empty() => {
            out.push_upload_sky_ibl(ibl.atlas_width, ibl.atlas_height, &ibl.texels);
            *sent = Some(ibl.version);
        }
        Some(_) => {}
        None => *sent = None,
    }
}

/// Sends `scene`'s live local reflection-probe GGX mip-pyramid atlas only when
/// its version changes since `sent`.
#[cfg(feature = "reflection-probes")]
pub(super) fn upload_reflection_probes(
    scene: &Scene,
    sent: &mut Option<u64>,
    out: &mut CommandBuffer,
) {
    match &scene.reflection_probes {
        Some(rp) if *sent != Some(rp.version()) && rp.version() > 0 && !rp.texels().is_empty() => {
            let (aw, ah) = rp.atlas_size();
            out.push_upload_reflection_probes(aw, ah, rp.texels());
            *sent = Some(rp.version());
        }
        Some(_) => {}
        None => *sent = None,
    }
}

/// Sends `scene`'s baked lightmap, reflection-probe, and irradiance-volume
/// 2D-array atlases to the GPU only when [`crate::BakedLight::version`]
/// changes (updating live mixing weights never re-uploads any textures).
#[cfg(feature = "baked-light")]
pub(super) fn upload_baked_light(scene: &Scene, sent: &mut Option<u64>, out: &mut CommandBuffer) {
    match &scene.baked_light {
        Some(b) if *sent != Some(b.version()) && b.light_count > 0 => {
            let (aw, ah, texels) = b.pack_gpu_atlas();
            out.push_upload_baked_atlas(aw, ah, b.light_count as u32, &texels);
            *sent = Some(b.version());
        }
        Some(_) => {}
        None => *sent = None,
    }
}

#[cfg(not(feature = "baked-light"))]
pub(super) fn upload_baked_light(_scene: &Scene, sent: &mut Option<u64>, _out: &mut CommandBuffer) {
    *sent = None;
}

/// Returns `true` when `scene` uses LTC area lights (rect / tube) or IES
/// profiles and ensures the combined LTC + IES float atlas has been uploaded
/// (cached across frames). Scenes with only IES profiles skip the expensive
/// GGX LTC table fit and pack identity LTC rows alongside the IES polar rows.
pub(super) fn upload_light_lut(scene: &Scene, buf: &mut FrameBuf, out: &mut CommandBuffer) -> bool {
    let needs_ltc = scene.lights.iter().any(|l| {
        matches!(
            l,
            LightSource::Area {
                shape: LightShape::Rect { .. } | LightShape::Tube { .. },
                ..
            }
        )
    });
    let needs = needs_ltc || !scene.ies_profiles.is_empty();
    if !needs {
        buf.light_lut_sent = None;
        return false;
    }
    let key = (
        scene.ies_version ^ if needs_ltc { 1u64 << 63 } else { 0 },
        scene.ies_profiles.len(),
    );
    if buf.light_lut_sent != Some(key) {
        let ies_rows: alloc::vec::Vec<_> = scene
            .ies_profiles
            .iter()
            .map(|p| p.bake_polar_row(LIGHT_LUT_WIDTH as usize))
            .collect();
        let (w, h, texels) = if needs_ltc {
            let tables = buf.ltc_tables.get_or_insert_with(LtcTables::default_tables);
            tables.pack_atlas(&ies_rows)
        } else {
            let cells = LTC_TABLE_SIZE * LTC_TABLE_SIZE;
            let stub = LtcTables {
                size: LTC_TABLE_SIZE,
                m_inv: alloc::vec![[1.0, 0.0, 0.0, 1.0]; cells],
                amp: alloc::vec![[1.0, 0.0, 1.0, 1.0]; cells],
            };
            stub.pack_atlas(&ies_rows)
        };
        out.push_upload_light_lut(w, h, &texels);
        buf.light_lut_sent = Some(key);
    }
    true
}

impl Encoder<'_> {
    /// The `u_gi` uniform: split on, occlusion radius (0 = off),
    /// reflection distance, reflections on.
    pub(super) fn gi_uniform(&self) -> [f32; 4] {
        let g = &self.scene.screen_gi;
        let on = |b: bool| if b { 1.0 } else { 0.0 };
        [
            on(self.gi),
            if g.ao { g.ao_radius as f32 } else { 0.0 },
            g.reflection_distance as f32,
            on(g.reflections),
        ]
    }

    /// The probes and the screen-space switches, for the programs that
    /// read them. A scene without probes sends a grid of zero probes, which
    /// the shader reads as "off".
    pub(super) fn push_probe_uniforms(&mut self) {
        #[cfg(feature = "probes")]
        let probe = self.scene.probes.as_ref().map_or(
            [[0.0; 4], [1.0, 1.0, 1.0, 1.0], [0.0; 4]],
            crate::probes::Probes::uniforms,
        );
        #[cfg(not(feature = "probes"))]
        let probe = [[0.0; 4], [1.0, 1.0, 1.0, 1.0], [0.0; 4]];
        let gi = self.gi_uniform();
        let o = &mut *self.out;
        o.push_vec4(Uniform::ProbeOrigin, probe[0]);
        o.push_vec4(Uniform::ProbeSpacing, probe[1]);
        o.push_vec4(Uniform::ProbeCounts, probe[2]);
        o.push_vec4(Uniform::Gi, gi);
        o.push_vec4(
            Uniform::ContactShadow,
            self.scene.screen_gi.contact_shadow_uniform(),
        );
        self.push_baked_light_uniforms();
    }

    /// Pushes baked-light parameters and live per-light RGB mixing weights for
    /// [`Program::Pbr`] and [`Program::Ssr`]. Sends `BakedParams = [0; 4]` when
    /// no baked lighting is attached.
    #[cfg(feature = "baked-light")]
    pub(super) fn push_baked_light_uniforms(&mut self) {
        let o = &mut *self.out;
        if let Some(b) = &self.scene.baked_light {
            let scene_u = b.scene_uniforms(true);
            for (slot, val) in Uniform::BAKED_SCENE.iter().zip(scene_u.iter()) {
                o.push_vec4(*slot, *val);
            }
            let weights = b.weight_uniforms();
            for (slot, val) in Uniform::BAKED_WEIGHTS.iter().zip(weights.iter()) {
                o.push_vec4(*slot, *val);
            }
        } else {
            o.push_vec4(Uniform::BakedParams, [0.0; 4]);
        }
    }

    #[cfg(not(feature = "baked-light"))]
    pub(super) fn push_baked_light_uniforms(&mut self) {
        self.out.push_vec4(Uniform::BakedParams, [0.0; 4]);
    }

    /// Pushes the sky IBL SH irradiance polynomial (`u_skySh0..u_skySh6`) and
    /// prefiltered octahedral atlas parameters (`u_skyIblParams`).
    pub(super) fn push_sky_ibl_uniforms(&mut self) {
        let (sh, params) = match &self.scene.sky_ibl {
            Some(ibl) => (ibl.sh.pack_uniforms(true), ibl.params_uniform()),
            None => ([[0.0f32; 4]; 7], [0.0; 4]),
        };
        let o = &mut *self.out;
        for (slot, val) in Uniform::SKY_SH.iter().zip(sh.iter()) {
            o.push_vec4(*slot, *val);
        }
        o.push_vec4(Uniform::SkyIblParams, params);
    }

    /// Pushes live local reflection-probe box-parallax parameters for
    /// [`Program::Pbr`] and [`Program::Ssr`]. Sends `ReflProbeParams = [0; 4]`
    /// when no local reflection probes are attached.
    #[cfg(feature = "reflection-probes")]
    pub(super) fn push_reflection_probe_uniforms(&mut self) {
        if !self.emit_refl_probes {
            return;
        }
        let o = &mut *self.out;
        if let Some(rp) = &self.scene.reflection_probes {
            let u = rp.uniforms();
            o.push_vec4(Uniform::ReflProbeParams, u.params);
            if u.params[0] > 0.5 {
                for (slot, val) in Uniform::REFL_PROBE_POS.iter().zip(u.pos.iter()) {
                    o.push_vec4(*slot, *val);
                }
                for (slot, val) in Uniform::REFL_PROBE_MIN.iter().zip(u.box_min.iter()) {
                    o.push_vec4(*slot, *val);
                }
                for (slot, val) in Uniform::REFL_PROBE_MAX.iter().zip(u.box_max.iter()) {
                    o.push_vec4(*slot, *val);
                }
            }
        } else {
            o.push_vec4(Uniform::ReflProbeParams, [0.0; 4]);
        }
    }

    /// Ambient occlusion (if on), then reflections, over the drawn scene;
    /// `inv` un-projects depth back to world positions. Returns the target
    /// holding the result.
    pub(super) fn gi_passes(&mut self, p: &HdrPipeline, inv: [f32; 16]) -> u32 {
        p.gi_begin(self.out);
        let g = self.gi_uniform();
        if self.scene.screen_gi.ao {
            self.use_program(Program::Gtao);
            self.out.push_mat4(Uniform::InvViewProj, inv);
            self.out.push_vec4(Uniform::Gi, g);
            p.gtao_pass(self.out);
        }
        self.use_program(Program::Ssr);
        self.out.push_mat4(Uniform::InvViewProj, inv);
        self.push_ssr_weather_anim();
        p.gi_passes(self.out)
    }
}

#[cfg(test)]
mod tests {
    use super::super::{encode_frame, FrameBuf};
    use super::ensure_auto_probes;
    use crate::camera::OrbitCamera;
    use crate::commands::{Command, CommandBuffer, Program, Uniform};
    use crate::mesh::Mesh;
    use crate::pipeline::Post;
    use crate::portals::Level;
    use crate::probes::{GiScene, ProbeGrid, ProbeSettings, Probes};
    use crate::scene::{Material, Scene};
    use crate::screen_gi::ScreenGi;
    use alloc::vec::Vec;
    use simbiguity_geometry::Aabb;
    use simbiguity_math::{Mat4, Vec3};

    /// One PBR box under the physical camera, with probes that have
    /// updated once, and both screen-space passes on.
    fn scene() -> Scene {
        let mut s = Scene::new();
        let m = s.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0)));
        s.add_node(m, Mat4::IDENTITY, Material::pbr([0.8; 3], 0.5, 0.0));
        s.post = Post::filmic();
        s.screen_gi = ScreenGi::on();
        let room = Aabb {
            min: Vec3::new(-2.0, -2.0, -2.0),
            max: Vec3::new(2.0, 2.0, 2.0),
        };
        let mut p = Probes::new(ProbeGrid::in_cell(&room, 2.0), ProbeSettings::default());
        p.update(&GiScene::from_scene(&s));
        s.probes = Some(p);
        s
    }

    fn frame(s: &Scene, buf: &mut FrameBuf) -> Vec<Command> {
        let mut out = CommandBuffer::new();
        encode_frame(s, &OrbitCamera::default(), 320, 200, buf, &mut out);
        CommandBuffer::decode(out.words()).unwrap()
    }

    fn uploads(cs: &[Command]) -> usize {
        cs.iter()
            .filter(|c| matches!(c, Command::UploadProbes { .. }))
            .count()
    }

    /// The probe atlas is the biggest thing a frame can carry, so it
    /// crosses to the GPU only when the probes have changed: once on the
    /// first frame, not again on the second, and again after an update.
    #[cfg(feature = "probes")]
    #[test]
    fn probe_atlas_is_sent_only_when_it_changes() {
        let mut s = scene();
        let mut buf = FrameBuf::new();
        assert_eq!(uploads(&frame(&s, &mut buf)), 1);
        assert_eq!(uploads(&frame(&s, &mut buf)), 0);
        let gi = GiScene::from_scene(&s);
        s.probes.as_mut().unwrap().update(&gi);
        assert_eq!(uploads(&frame(&s, &mut buf)), 1);
    }

    /// Taking the probes away forgets what was sent, so probes that come
    /// back (the demo's "Probes" toggle) are sent again even if their
    /// version did not change.
    #[cfg(feature = "probes")]
    #[test]
    fn removing_probes_forgets_the_upload() {
        let mut s = scene();
        let mut buf = FrameBuf::new();
        frame(&s, &mut buf);
        let parked = s.probes.take();
        frame(&s, &mut buf);
        assert_eq!(buf.probes_sent, None);
        s.probes = parked;
        assert_eq!(uploads(&frame(&s, &mut buf)), 1);
    }

    /// With both screen-space passes on, the frame runs ambient occlusion
    /// then reflections, and tells the shaders so through `u_gi`: split on,
    /// the occlusion radius, the reflection distance, reflections on.
    #[test]
    fn gi_passes_run_in_order_with_their_uniform() {
        let cs = frame(&scene(), &mut FrameBuf::new());
        let at = |p: Program| cs.iter().position(|c| *c == Command::FullscreenPass(p));
        let (gtao, ssr) = (at(Program::Gtao).unwrap(), at(Program::Ssr).unwrap());
        assert!(gtao < ssr);
        let g = ScreenGi::on();
        let want = [1.0, g.ao_radius as f32, g.reflection_distance as f32, 1.0];
        assert!(cs.contains(&Command::SetUniformVec4(Uniform::Gi, want)));
    }

    /// Occlusion off: the GTAO pass is skipped and `u_gi` carries a zero
    /// radius, but reflections still run.
    #[test]
    fn ao_off_skips_its_pass() {
        let mut s = scene();
        s.screen_gi.ao = false;
        let cs = frame(&s, &mut FrameBuf::new());
        assert!(!cs.contains(&Command::FullscreenPass(Program::Gtao)));
        assert!(cs.contains(&Command::FullscreenPass(Program::Ssr)));
        assert!(cs.iter().any(|c| matches!(
            c,
            Command::SetUniformVec4(Uniform::Gi, [1.0, r, _, 1.0]) if *r == 0.0
        )));
    }

    /// The PBR shader is told where the probes are: their three uniforms
    /// (from [`Probes::uniforms`]) go out with the program. Without probes
    /// it gets a grid of zero probes, which it reads as "none".
    #[cfg(feature = "probes")]
    #[test]
    fn pbr_gets_the_probe_uniforms() {
        let s = scene();
        let u = s.probes.as_ref().unwrap().uniforms();
        let cs = frame(&s, &mut FrameBuf::new());
        assert!(cs.contains(&Command::SetUniformVec4(Uniform::ProbeOrigin, u[0])));
        assert!(cs.contains(&Command::SetUniformVec4(Uniform::ProbeCounts, u[2])));
        let mut bare = scene();
        bare.probes = None;
        let cs = frame(&bare, &mut FrameBuf::new());
        assert!(cs.contains(&Command::SetUniformVec4(Uniform::ProbeCounts, [0.0; 4])));
    }

    /// The display look (no physical camera) never runs the screen-space
    /// passes: they need real light units.
    #[test]
    fn display_look_skips_screen_space_passes() {
        let mut s = scene();
        s.post = Post::default();
        let cs = frame(&s, &mut FrameBuf::new());
        assert!(!cs.contains(&Command::FullscreenPass(Program::Gtao)));
        assert!(!cs.contains(&Command::FullscreenPass(Program::Ssr)));
    }

    /// `ensure_auto_probes` populates missing probes from either scene bounds
    /// or portal level bounds and preserves existing probes.
    #[cfg(feature = "probes")]
    #[test]
    fn ensure_auto_probes_places_probes_from_scene_and_level() {
        let mut s = scene();
        s.probes = None;
        assert!(ensure_auto_probes(&mut s, None));
        assert!(s.probes.is_some());
        let ver = s.probes.as_ref().unwrap().version();
        assert!(ensure_auto_probes(&mut s, None));
        assert_eq!(s.probes.as_ref().unwrap().version(), ver);

        let mut lvl = Level::new();
        lvl.add_cell(crate::pick::Aabb {
            min: Vec3::new(-2.0, 0.0, -2.0),
            max: Vec3::new(2.0, 3.0, 2.0),
        });
        s.probes = None;
        assert!(ensure_auto_probes(&mut s, Some(&lvl)));
        assert!(s.probes.is_some());
    }

    /// With `feature = "probes"` disabled, `ensure_auto_probes` does not place
    /// new probes, `upload_probes` sends zero `UploadProbes` commands and
    /// clears `probes_sent`, and PBR shaders receive a zero probe grid.
    #[cfg(not(feature = "probes"))]
    #[test]
    fn probes_disabled_skips_auto_placement_upload_and_sends_zero_grid() {
        let mut s = scene();
        let mut buf = FrameBuf::new();
        buf.probes_sent = Some(42);
        let cs = frame(&s, &mut buf);
        assert_eq!(uploads(&cs), 0);
        assert_eq!(buf.probes_sent, None);
        assert!(cs.contains(&Command::SetUniformVec4(Uniform::ProbeCounts, [0.0; 4])));

        // Existing probes return true without mutating; absent probes remain None.
        assert!(ensure_auto_probes(&mut s, None));
        s.probes = None;
        assert!(!ensure_auto_probes(&mut s, None));
        assert!(s.probes.is_none());

        let mut lvl = Level::new();
        lvl.add_cell(crate::pick::Aabb {
            min: Vec3::new(-2.0, 0.0, -2.0),
            max: Vec3::new(2.0, 3.0, 2.0),
        });
        assert!(!ensure_auto_probes(&mut s, Some(&lvl)));
        assert!(s.probes.is_none());
    }

    /// `ensure_auto_reflection_probes` places probes from scene or level bounds,
    /// preserves existing probes, uploads `Command::UploadReflectionProbes` only
    /// when `version()` advances, resets tracking when cleared, and pushes
    /// `Uniform::ReflProbeParams` + per-probe box uniforms to PBR/SSR.
    #[cfg(feature = "reflection-probes")]
    #[test]
    fn reflection_probes_auto_place_upload_on_change_and_push_uniforms() {
        use super::ensure_auto_reflection_probes;

        let mut s = scene();
        s.reflection_probes = None;
        assert!(ensure_auto_reflection_probes(&mut s, None));
        assert!(s.reflection_probes.is_some());
        let ver = s.reflection_probes.as_ref().unwrap().version();
        assert!(ensure_auto_reflection_probes(&mut s, None));
        assert_eq!(s.reflection_probes.as_ref().unwrap().version(), ver);

        let refl_uploads = |cs: &[Command]| {
            cs.iter()
                .filter(|c| matches!(c, Command::UploadReflectionProbes { .. }))
                .count()
        };
        let mut buf = FrameBuf::new();
        let cs1 = frame(&s, &mut buf);
        assert_eq!(refl_uploads(&cs1), 1);
        assert!(cs1.iter().any(|c| matches!(
            c,
            Command::SetUniformVec4(Uniform::ReflProbeParams, p) if p[0] >= 1.0
        )));
        assert_eq!(refl_uploads(&frame(&s, &mut buf)), 0);

        let gi = GiScene::from_scene(&s);
        let mut rp = s.reflection_probes.take().unwrap();
        assert!(rp.capture_one_face_gi(&gi, &s));
        s.reflection_probes = Some(rp);
        assert_eq!(refl_uploads(&frame(&s, &mut buf)), 1);

        let parked = s.reflection_probes.take();
        let cs_off = frame(&s, &mut buf);
        assert_eq!(buf.refl_probes_sent, None);
        assert!(cs_off.contains(&Command::SetUniformVec4(Uniform::ReflProbeParams, [0.0; 4])));
        s.reflection_probes = parked;
        assert_eq!(refl_uploads(&frame(&s, &mut buf)), 1);

        let mut lvl = Level::new();
        lvl.add_cell(crate::pick::Aabb {
            min: Vec3::new(-2.0, 0.0, -2.0),
            max: Vec3::new(2.0, 3.0, 2.0),
        });
        s.reflection_probes = None;
        assert!(ensure_auto_reflection_probes(&mut s, Some(&lvl)));
        assert!(s.reflection_probes.is_some());
    }

    /// Enabling the `reflection-probes` feature is additive: a scene that never
    /// attaches `reflection_probes` emits zero `ReflProbeParams` uniforms, and
    /// `Look::realistic().apply_to_scene` does not silently auto-place reflection
    /// probes on crates compiled with unified workspace features.
    #[cfg(feature = "reflection-probes")]
    #[test]
    fn reflection_probes_feature_is_additive_when_scene_has_none() {
        let mut s = scene();
        s.reflection_probes = None;
        crate::Look::realistic().apply_to_scene(&mut s);
        assert!(s.reflection_probes.is_none());

        let mut buf = FrameBuf::new();
        let cs = frame(&s, &mut buf);
        assert!(!cs.iter().any(|c| matches!(
            c,
            Command::SetUniformVec4(Uniform::ReflProbeParams, _)
                | Command::UploadReflectionProbes { .. }
        )));
    }
}
