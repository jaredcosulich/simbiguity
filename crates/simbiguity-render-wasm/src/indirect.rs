//! The indirect light demo's browser bridge: the Foyer
//! ([`crate::indirect_scene`]) lit by a chandelier you can switch, its
//! bounce light carried by irradiance probes that update while you watch,
//! with ground-truth ambient occlusion and screen-space reflections.
//!
//! Exports (`render_indirect_*`) follow the same rules as the other views:
//! plain numbers in, status codes out, bulk data through linear memory.
//!
//! Time runs in fixed 1/60 s steps ([`STEP`]): each step cools or heats
//! the chandelier's filaments and updates the probes once, so the same
//! switch at the same step always gives the same picture.

use std::cell::RefCell;
use std::vec::Vec;

use simbiguity_math::{float, Vec3};
use simbiguity_render::{
    encode_frame, CommandBuffer, FrameBuf, GiScene, LightSource, Look, LookFlags, OrbitCamera,
    Probes, ReflectionProbes,
};

use crate::indirect_scene::{
    foyer, foyer_reflection_probes, step_foyer_reflection_probe, sync_foyer_probes, Foyer,
    BULB_DARK, BULB_LIT, CHANDELIER, CHANDELIER_LUMENS, FOYER, NIGHT_SKY,
};
#[cfg(test)]
use crate::status::ERR_HANDLE;
use crate::status::OK;

/// `f64`s in the readouts buffer.
pub const GI_READOUT_COUNT: usize = 10;

/// One simulation step, seconds.
pub const STEP: f64 = 1.0 / 60.0;

/// How fast a candle bulb's filament heats or cools, seconds: its glow
/// closes 63 % of the gap to its target in this time. A tungsten filament
/// has very little heat to lose, so it is quick, but not instant.
pub const FILAMENT_TAU: f64 = 0.08;

/// Steps run before the first picture, so the probes start out settled
/// (two seconds of updates).
pub const WARM_STEPS: usize = 120;

/// Which screen-space and probe effects are on, as bits.
pub const FLAG_PROBES: u32 = 1;
/// Ground-truth ambient occlusion.
pub const FLAG_AO: u32 = 2;
/// Screen-space reflections.
pub const FLAG_REFLECTIONS: u32 = 4;
/// Everything.
pub const FLAG_ALL: u32 = FLAG_PROBES | FLAG_AO | FLAG_REFLECTIONS;

/// The demo's camera positions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum Shot {
    /// Standing in the Foyer looking up at the chandelier, the ceiling and
    /// the doorway.
    Foyer = 0,
    /// Low, looking across the polished floor at the lit doorway.
    Floor = 1,
}

impl Shot {
    /// The shot numbered `i`, if any.
    pub fn from_index(i: u32) -> Option<Shot> {
        match i {
            0 => Some(Shot::Foyer),
            1 => Some(Shot::Floor),
            _ => None,
        }
    }

    /// Where the camera starts.
    pub fn camera(self) -> OrbitCamera {
        let base = OrbitCamera {
            fov_y: 62f64.to_radians(),
            near: 0.05,
            far: 40.0,
            min_pitch: -0.6,
            max_pitch: 0.7,
            ..OrbitCamera::default()
        };
        match self {
            Shot::Foyer => OrbitCamera {
                target: Vec3::new(2.6, 2.0, -3.4),
                yaw: 0.62,
                pitch: -0.32,
                distance: 2.7,
                min_distance: 0.8,
                max_distance: 2.8,
                ..base
            },
            Shot::Floor => OrbitCamera {
                target: Vec3::new(3.0, 0.55, -4.4),
                yaw: 0.0,
                pitch: 0.1,
                distance: 3.5,
                min_distance: 1.0,
                max_distance: 3.6,
                ..base
            },
        }
    }
}

/// The Foyer, its probes and camera, and the switch.
#[derive(Debug, Clone)]
pub struct IndirectView {
    /// The room and its chandelier bulbs.
    pub foyer: Foyer,
    /// The world as the probes see it.
    pub gi: GiScene,
    /// The camera.
    pub camera: OrbitCamera,
    /// Which shot it started from.
    pub shot: Shot,
    /// Whether the chandelier is switched on.
    pub on: bool,
    /// How brightly its filaments glow, `0..1`.
    pub glow: f64,
    /// Which effects are on ([`FLAG_ALL`] bits).
    pub flags: u32,
    /// Seconds since the switch last changed (or since the view began).
    pub since_switch: f64,
    /// The probes while they are switched off (out of the scene).
    parked: Option<Probes>,
    parked_refl: Option<ReflectionProbes>,
    pending: f64,
    buf: FrameBuf,
    out: CommandBuffer,
}

impl IndirectView {
    /// The Foyer from `shot`, chandelier on, the probes warmed up for
    /// [`WARM_STEPS`] steps, with `flags` effects on.
    pub fn new(shot: Shot, flags: u32) -> IndirectView {
        let foyer = foyer();
        let mut gi = GiScene::from_scene(&foyer.scene);
        gi.sky = NIGHT_SKY;
        let mut v = IndirectView {
            foyer,
            gi,
            camera: shot.camera(),
            shot,
            on: true,
            glow: 1.0,
            flags: FLAG_ALL,
            since_switch: 0.0,
            parked: None,
            parked_refl: None,
            pending: 0.0,
            buf: FrameBuf::new(),
            out: CommandBuffer::new(),
        };
        for _ in 0..WARM_STEPS.saturating_sub(6) {
            v.step();
        }
        v.foyer.scene.reflection_probes = Some(foyer_reflection_probes());
        for _ in 0..6 {
            v.step();
        }
        v.since_switch = 0.0;
        v.set_flags(flags);
        v
    }

    /// The probes, wherever they are (in the scene or parked).
    pub fn probes(&self) -> Option<&Probes> {
        self.foyer.scene.probes.as_ref().or(self.parked.as_ref())
    }

    /// Switches the chandelier on or off. The filaments and the probes
    /// follow over the next steps.
    pub fn set_light(&mut self, on: bool) {
        if on != self.on {
            self.on = on;
            self.since_switch = 0.0;
        }
    }

    /// Turns effects on and off ([`FLAG_PROBES`], [`FLAG_AO`],
    /// [`FLAG_REFLECTIONS`]) as teaching opt-outs from [`Look::realistic`].
    /// Without probes, surfaces get the even ambient light; the probes keep
    /// their state, parked, for when they come back.
    pub fn set_flags(&mut self, flags: u32) {
        self.flags = flags & FLAG_ALL;
        let s = &mut self.foyer.scene;
        let want_probes = self.flags & FLAG_PROBES != 0;
        let want_ao = self.flags & FLAG_AO != 0;
        let want_refl = self.flags & FLAG_REFLECTIONS != 0;
        sync_foyer_probes(s, &mut self.parked, &mut self.parked_refl, want_probes);
        let look_flags = LookFlags::ALL
            .with_probes(want_probes)
            .with_ao(want_ao)
            .with_reflections(want_refl);
        Look::teaching(look_flags).apply_to_scene(s);
    }

    /// One fixed step: the filaments heat or cool toward the switch, the
    /// chandelier's light and bulbs follow them, and the probes update
    /// once (while they are on).
    pub fn step(&mut self) {
        let target = if self.on { 1.0 } else { 0.0 };
        self.glow += (target - self.glow) * (1.0 - float::exp(-STEP / FILAMENT_TAU));
        let s = &mut self.foyer.scene;
        if let Some(LightSource::Point { lumens, .. }) = s.lights.get_mut(CHANDELIER) {
            *lumens = CHANDELIER_LUMENS * self.glow;
        }
        let g = self.glow as f32;
        for &b in &self.foyer.bulbs {
            let m = &mut s.node_mut(b).material;
            for k in 0..3 {
                m.color[k] = BULB_DARK[k] + (BULB_LIT[k] - BULB_DARK[k]) * g;
            }
        }
        self.gi.lights.clone_from(&s.lights);
        if let Some(p) = s.probes.as_mut() {
            p.update(&self.gi);
        }
        step_foyer_reflection_probe(s, &self.gi);
        self.since_switch += STEP;
    }

    /// Lets `seconds` pass, in whole steps (a remainder waits for the next
    /// call). A long pause (a hidden tab) is capped at one second.
    pub fn advance(&mut self, seconds: f64) {
        if !(seconds.is_finite() && seconds > 0.0) {
            return;
        }
        self.pending += seconds.min(1.0);
        while self.pending >= STEP {
            self.step();
            self.pending -= STEP;
        }
    }

    /// Encodes one frame; returns its words.
    pub fn encode(&mut self, width: u32, height: u32) -> &[u32] {
        encode_frame(
            &self.foyer.scene,
            &self.camera,
            width,
            height,
            &mut self.buf,
            &mut self.out,
        );
        self.out.words()
    }

    /// The probes' indirect light (lux, rgb) at `point` facing `normal`.
    fn indirect_at(&self, point: Vec3, normal: Vec3) -> [f64; 3] {
        self.probes()
            .map_or([0.0; 3], |p| p.irradiance(point, normal))
    }

    /// The numbers the page shows: `[shot, chandelier on (1/0), filament
    /// glow 0..1, probes, rays per frame (0 with probes off), indirect
    /// light on the ceiling (lux), its red ÷ green (the wallpaper's tint),
    /// indirect light on the floor (lux), seconds since the switch, effect
    /// flags]`.
    pub fn readouts(&self) -> [f64; GI_READOUT_COUNT] {
        let lum = |e: [f64; 3]| 0.2126 * e[0] + 0.7152 * e[1] + 0.0722 * e[2];
        let corner = Vec3::new(FOYER.min.x + 0.4, FOYER.max.y, FOYER.min.z + 0.4);
        let ceiling = self.indirect_at(corner, -Vec3::Y);
        let mid = Vec3::new(3.0, 0.0, -3.0);
        let floor = self.indirect_at(mid, Vec3::Y);
        let (count, rays) = self.probes().map_or((0, 0), |p| {
            let rays = if self.flags & FLAG_PROBES != 0 {
                p.probes_per_frame() * p.settings.rays_per_probe
            } else {
                0
            };
            (p.grid.len(), rays)
        });
        [
            self.shot as u32 as f64,
            if self.on { 1.0 } else { 0.0 },
            self.glow,
            count as f64,
            rays as f64,
            lum(ceiling),
            if ceiling[1] > 1e-12 {
                ceiling[0] / ceiling[1]
            } else {
                0.0
            },
            lum(floor),
            self.since_switch,
            f64::from(self.flags),
        ]
    }
}

type Slot = (IndirectView, [f64; GI_READOUT_COUNT]);

thread_local! {
    static VIEWS: RefCell<Vec<Option<Slot>>> = const { RefCell::new(Vec::new()) };
}

fn with(h: u32, mut f: impl FnMut(&mut IndirectView, &mut [f64; GI_READOUT_COUNT]) -> i32) -> i32 {
    with_dyn(h, &mut f)
}

#[inline(never)]
fn with_dyn(
    h: u32,
    f: &mut dyn FnMut(&mut IndirectView, &mut [f64; GI_READOUT_COUNT]) -> i32,
) -> i32 {
    VIEWS.with(|t| {
        let mut t = t.borrow_mut();
        match (h as usize)
            .checked_sub(1)
            .and_then(|i| t.get_mut(i))
            .and_then(Option::as_mut)
        {
            Some((v, r)) => f(v, r),
            None => crate::status::fail_handle("indirect", h),
        }
    })
}

#[inline(never)]
fn with_fn(h: u32, f: fn(&mut IndirectView, &mut [f64; GI_READOUT_COUNT]) -> i32) -> i32 {
    with_dyn(h, &mut |v, r| f(v, r))
}

#[inline(never)]
fn with_u32_fn(h: u32, a: u32, f: fn(&mut IndirectView, u32) -> i32) -> i32 {
    with_dyn(h, &mut |v, _| f(v, a))
}

#[inline(never)]
fn with_f64_fn(h: u32, a: f64, f: fn(&mut IndirectView, f64) -> i32) -> i32 {
    with_dyn(h, &mut |v, _| f(v, a))
}

#[inline(never)]
fn with_ptr_fn(
    h: u32,
    f: fn(&mut IndirectView, &mut [f64; GI_READOUT_COUNT]) -> *const (),
) -> *const () {
    let mut ptr = core::ptr::null();
    with_dyn(h, &mut |v, r| {
        ptr = f(v, r);
        OK
    });
    ptr
}

#[inline(never)]
fn indirect_mesh_len(h: u32, i: u32, kind: u32) -> i32 {
    with_dyn(h, &mut |v, _| match v.foyer.scene.meshes.get(i as usize) {
        Some(m) => match kind {
            0 => m.vertices.len() as i32,
            _ => m.indices.len() as i32,
        },
        None => crate::status::fail_index("mesh", i),
    })
}

#[inline(never)]
fn indirect_mesh_ptr(h: u32, i: u32, kind: u32) -> *const () {
    let mut ptr = core::ptr::null();
    with_dyn(h, &mut |v, _| match v.foyer.scene.meshes.get(i as usize) {
        Some(m) => {
            ptr = match kind {
                0 => m.vertices.as_ptr().cast(),
                _ => m.indices.as_ptr().cast(),
            };
            OK
        }
        None => crate::status::fail_index("mesh", i),
    });
    ptr
}

/// Makes a view of the Foyer from shot `shot` (0 Foyer, 1 Floor) with
/// effect `flags`, chandelier on and probes warmed up; returns its handle.
#[no_mangle]
pub extern "C" fn render_indirect_new(shot: u32, flags: u32) -> i32 {
    let Some(shot) = Shot::from_index(shot) else {
        return crate::status::fail_index("shot", shot);
    };
    VIEWS.with(|t| {
        let mut t = t.borrow_mut();
        t.push(Some((
            IndirectView::new(shot, flags),
            [0.0; GI_READOUT_COUNT],
        )));
        t.len() as i32
    })
}

/// Frees view `h`.
#[no_mangle]
pub extern "C" fn render_indirect_free(h: u32) -> i32 {
    VIEWS.with(|t| {
        let mut t = t.borrow_mut();
        match (h as usize).checked_sub(1).and_then(|i| t.get_mut(i)) {
            Some(slot @ Some(_)) => {
                *slot = None;
                OK
            }
            _ => crate::status::fail_handle("indirect", h),
        }
    })
}

/// Switches the chandelier on (`1`) or off (`0`).
#[no_mangle]
pub extern "C" fn render_indirect_set_light(h: u32, on: i32) -> i32 {
    with_u32_fn(h, u32::from(on != 0), |v, flag| {
        v.set_light(flag != 0);
        OK
    })
}

/// Sets the effect flags ([`FLAG_PROBES`] | [`FLAG_AO`] | [`FLAG_REFLECTIONS`]).
#[no_mangle]
pub extern "C" fn render_indirect_set_flags(h: u32, flags: u32) -> i32 {
    with_u32_fn(h, flags, |v, fl| {
        v.set_flags(fl);
        OK
    })
}

/// Lets `seconds` of simulated time pass.
#[no_mangle]
pub extern "C" fn render_indirect_advance(h: u32, seconds: f64) -> i32 {
    with_f64_fn(h, seconds, |v, s| {
        v.advance(s);
        OK
    })
}

/// Encodes one frame; returns its word count.
#[no_mangle]
pub extern "C" fn render_indirect_encode(h: u32, width: u32, height: u32) -> i32 {
    with(h, |v, _| v.encode(width, height).len() as i32)
}

/// Where the last encoded frame's words are.
#[no_mangle]
pub extern "C" fn render_indirect_commands_ptr(h: u32) -> *const u32 {
    with_ptr_fn(h, |v, _| v.out.words().as_ptr().cast()).cast()
}

/// Orbits the camera.
#[no_mangle]
pub extern "C" fn render_indirect_orbit(h: u32, d_yaw_deg: f64, d_pitch_deg: f64) -> i32 {
    with(h, |v, _| {
        v.camera
            .orbit(d_yaw_deg.to_radians(), d_pitch_deg.to_radians());
        OK
    })
}

/// Zooms the camera.
#[no_mangle]
pub extern "C" fn render_indirect_zoom(h: u32, factor: f64) -> i32 {
    with_f64_fn(h, factor, |v, f| {
        v.camera.zoom(f);
        OK
    })
}

/// Fills the readouts buffer; returns its length.
#[no_mangle]
pub extern "C" fn render_indirect_readouts(h: u32) -> i32 {
    with_fn(h, |v, r| {
        *r = v.readouts();
        GI_READOUT_COUNT as i32
    })
}

/// Where the readouts buffer is.
#[no_mangle]
pub extern "C" fn render_indirect_readouts_ptr(h: u32) -> *const f64 {
    with_ptr_fn(h, |_, r| r.as_ptr().cast()).cast()
}

/// How many meshes the view has.
#[no_mangle]
pub extern "C" fn render_indirect_mesh_count(h: u32) -> i32 {
    with_fn(h, |v, _| v.foyer.scene.meshes.len() as i32)
}

/// Mesh `i`'s vertex floats.
#[no_mangle]
pub extern "C" fn render_indirect_mesh_vertices_ptr(h: u32, i: u32) -> *const f32 {
    indirect_mesh_ptr(h, i, 0).cast()
}

/// How many vertex floats mesh `i` has.
#[no_mangle]
pub extern "C" fn render_indirect_mesh_vertices_len(h: u32, i: u32) -> i32 {
    indirect_mesh_len(h, i, 0)
}

/// Mesh `i`'s triangle indices.
#[no_mangle]
pub extern "C" fn render_indirect_mesh_indices_ptr(h: u32, i: u32) -> *const u32 {
    indirect_mesh_ptr(h, i, 1).cast()
}

/// How many indices mesh `i` has.
#[no_mangle]
pub extern "C" fn render_indirect_mesh_indices_len(h: u32, i: u32) -> i32 {
    indirect_mesh_len(h, i, 1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::status::ERR_INDEX;
    use simbiguity_render::{Command, Program};

    fn frame(h: u32) -> Vec<Command> {
        let n = render_indirect_encode(h, 320, 200);
        assert!(n > 0);
        // SAFETY: the view is alive and its buffer holds `n` words until the
        // next encode on this thread.
        let words =
            unsafe { core::slice::from_raw_parts(render_indirect_commands_ptr(h), n as usize) };
        CommandBuffer::decode(words).unwrap_or_default()
    }

    fn readouts(h: u32) -> [f64; GI_READOUT_COUNT] {
        assert_eq!(render_indirect_readouts(h), GI_READOUT_COUNT as i32);
        let mut r = [0.0; GI_READOUT_COUNT];
        // SAFETY: the readouts buffer of a live view is GI_READOUT_COUNT long.
        r.copy_from_slice(unsafe {
            core::slice::from_raw_parts(render_indirect_readouts_ptr(h), GI_READOUT_COUNT)
        });
        r
    }

    /// The light on the ceiling's corner, the readout the page shows.
    fn ceiling(v: &IndirectView) -> f64 {
        v.readouts()[5]
    }

    /// The page's whole life through the exports: make the Foyer, copy out
    /// its meshes, draw a frame (which carries the probe atlas and runs
    /// the occlusion and reflection passes), orbit, zoom, switch the
    /// chandelier off, let time pass, free it — and find the handle gone.
    #[test]
    fn a_view_draws_its_indirect_light_and_frees() {
        let h = render_indirect_new(0, FLAG_ALL);
        assert!(h > 0);
        let h = h as u32;
        let meshes = render_indirect_mesh_count(h);
        assert!(meshes >= 3);
        for i in 0..meshes as u32 {
            assert!(render_indirect_mesh_vertices_len(h, i) > 0);
            assert!(render_indirect_mesh_indices_len(h, i) > 0);
            assert!(!render_indirect_mesh_vertices_ptr(h, i).is_null());
            assert!(!render_indirect_mesh_indices_ptr(h, i).is_null());
        }
        assert_eq!(
            render_indirect_mesh_vertices_len(h, meshes as u32),
            ERR_INDEX
        );
        let cs = frame(h);
        assert!(cs.iter().any(|c| matches!(c, Command::UploadProbes { .. })));
        assert!(cs.contains(&Command::FullscreenPass(Program::Gtao)));
        assert!(cs.contains(&Command::FullscreenPass(Program::Ssr)));
        assert_eq!(render_indirect_orbit(h, 10.0, -5.0), OK);
        assert_eq!(render_indirect_zoom(h, 1.1), OK);
        assert_eq!(render_indirect_set_light(h, 0), OK);
        assert_eq!(render_indirect_advance(h, 0.5), OK);
        assert_eq!(readouts(h)[1], 0.0);
        assert_eq!(render_indirect_free(h), OK);
        assert_eq!(render_indirect_free(h), ERR_HANDLE);
        assert_eq!(render_indirect_set_light(h, 1), ERR_HANDLE);
        assert!(render_indirect_commands_ptr(h).is_null());
    }

    /// Only two shots exist; asking for a third is an error, not a view.
    #[test]
    fn unknown_shot_is_refused() {
        assert_eq!(render_indirect_new(2, FLAG_ALL), ERR_INDEX);
        assert_eq!(Shot::from_index(1), Some(Shot::Floor));
        assert_eq!(Shot::from_index(9), None);
    }

    /// A fresh view has the chandelier on, its filaments fully lit and
    /// the probes settled: 108 probes shading 5,184 rays a frame, real
    /// bounce light on the ceiling and floor, and the ceiling redder than
    /// it is green — the red wallpaper's light, bounced.
    #[test]
    fn readouts_show_the_red_walls_tinting_the_ceiling() {
        let v = IndirectView::new(Shot::Floor, FLAG_ALL);
        let r = v.readouts();
        assert_eq!(r[0], 1.0);
        assert_eq!(r[1], 1.0);
        assert!(r[2] > 0.999);
        assert_eq!(r[3], 108.0);
        assert_eq!(r[4], 5184.0);
        assert!(r[5] > 1.0, "ceiling {}", r[5]);
        assert!(r[6] > 1.0, "tint {}", r[6]);
        assert!(r[7] > 0.1, "floor {}", r[7]);
        assert_eq!(r[8], 0.0);
        assert_eq!(r[9], f64::from(FLAG_ALL));
    }

    /// The plan's target: after the chandelier is switched off, the bounce
    /// light on the ceiling is 90 % of the way to where it settles within
    /// half a second. (The filaments take 0.08 s to cool and each probe
    /// update keeps 80 % of the old light, so it is quick but never a
    /// pop.)
    #[test]
    fn probe_update_after_light_switch() {
        let mut v = IndirectView::new(Shot::Foyer, FLAG_ALL);
        let on = ceiling(&v);
        v.set_light(false);
        let mut settled = v.clone();
        settled.advance(1.0);
        settled.advance(1.0);
        settled.advance(1.0);
        let off = ceiling(&settled);
        assert!(
            off < 0.2 * on,
            "the chandelier carries most of it: {on} → {off}"
        );
        let mut t = 0.0;
        while float::abs(ceiling(&v) - off) > 0.1 * float::abs(on - off) && t < 2.0 {
            v.step();
            t += STEP;
        }
        assert!(t <= 0.5 + 1e-9, "90 % after {t:.2} s ({on} → {off})");
        // And not instantly: one step in, the light is still on its way.
        let mut one = settled.clone();
        one.set_light(true);
        one.step();
        assert!(ceiling(&one) < 0.9 * on);
    }

    /// Advisory budget: measures raw per-frame CPU GI probe stepping (shading
    /// 5,184 rays per step) over 120 steps after one warm-up step, asserting
    /// raw p99 ≤ 250.0 ms and raw max ≤ 250.0 ms (reporting median too) with
    /// no averaging across passes. GPU execution time is not measured here;
    /// an unoptimised test build is many times slower than the ~1.3 ms
    /// optimised target, so 250.0 ms guards against order-of-magnitude
    /// regressions while checking exact ray count.
    /// Calibrated for the reference machine; run in the serial real-time group.
    #[test]
    #[ignore = "realtime_budget"]
    fn gi_cpu_step_pacing() {
        const BUDGET_MS: f64 = 250.0;
        const FRAMES: usize = 120;
        let mut v = IndirectView::new(Shot::Foyer, FLAG_ALL);
        let rays = v
            .probes()
            .map(|p| p.probes_per_frame() * p.settings.rays_per_probe);
        assert_eq!(rays, Some(5184));
        // One warm-up step before recording raw per-step CPU durations.
        v.step();
        let stats = simbiguity_core::timing::FramePacingStats::record(FRAMES, |_| {
            v.step();
        });
        std::println!("{}", stats.summary("gi_cpu_step_pacing"));
        if cfg!(not(coverage)) {
            stats
                .check_budget(BUDGET_MS, true, "gi_cpu_step_pacing")
                .unwrap_or_else(|e| panic!("{e}"));
        }
    }

    /// Turning the probes off parks them: the scene draws without probes
    /// (flat ambient instead), the readouts report no rays, and turning
    /// them back on brings back exactly the light they held.
    #[test]
    fn probes_off_parks_and_restores_them() {
        let mut v = IndirectView::new(Shot::Foyer, FLAG_ALL);
        let before = v.readouts();
        v.set_flags(FLAG_AO | FLAG_REFLECTIONS);
        assert!(v.foyer.scene.probes.is_none());
        let r = v.readouts();
        assert_eq!(r[4], 0.0);
        assert_eq!(r[3], 108.0);
        assert_eq!(r[9], f64::from(FLAG_AO | FLAG_REFLECTIONS));
        // While parked the probes do not update: time passing changes nothing.
        v.advance(0.5);
        v.since_switch = 0.0;
        v.set_flags(FLAG_ALL);
        assert_eq!(v.readouts(), before);
    }

    /// Flags turn the screen-space passes on and off one by one, and stray
    /// bits beyond the three effects are dropped.
    #[test]
    fn flags_switch_each_effect() {
        let mut v = IndirectView::new(Shot::Foyer, FLAG_ALL);
        v.set_flags(FLAG_PROBES | 64);
        assert_eq!(v.flags, FLAG_PROBES);
        let s = &v.foyer.scene.screen_gi;
        assert!(!s.ao && !s.reflections);
        v.set_flags(FLAG_AO);
        assert!(v.foyer.scene.screen_gi.ao && !v.foyer.scene.screen_gi.reflections);
    }

    /// The page's effect checkboxes go through `render_indirect_set_flags`.
    /// The change shows up in the next readouts (slot 9 reports the flags;
    /// slot 4, rays a frame, drops to 0 with the probes off) and in the next
    /// frame (no occlusion pass once AO is off). Turning everything back on
    /// restores the probe light exactly. A freed handle is refused with a
    /// handle error and changes nothing.
    #[test]
    fn set_flags_export_switches_effects() {
        let h = render_indirect_new(0, FLAG_ALL) as u32;
        let before = readouts(h);
        assert_eq!(before[9], f64::from(FLAG_ALL));
        assert_eq!(before[4], 5184.0);

        assert_eq!(render_indirect_set_flags(h, FLAG_REFLECTIONS), OK);
        let r = readouts(h);
        assert_eq!(r[9], f64::from(FLAG_REFLECTIONS));
        assert_eq!(r[4], 0.0);
        let cs = frame(h);
        assert!(!cs.contains(&Command::FullscreenPass(Program::Gtao)));
        assert!(cs.contains(&Command::FullscreenPass(Program::Ssr)));

        assert_eq!(render_indirect_set_flags(h, FLAG_ALL), OK);
        assert_eq!(readouts(h), before);

        assert_eq!(render_indirect_free(h), OK);
        assert_eq!(render_indirect_set_flags(h, 0), ERR_HANDLE);
        assert_eq!(render_indirect_set_flags(0, 0), ERR_HANDLE);
    }

    /// Time runs in whole 1/60 s steps: a part step waits for the next
    /// call, nonsense (negative, NaN) is ignored, and a long pause (a
    /// hidden tab) counts as one second at most.
    #[test]
    fn advance_runs_whole_fixed_steps() {
        let mut v = IndirectView::new(Shot::Foyer, FLAG_ALL);
        v.advance(STEP * 0.5);
        assert_eq!(v.since_switch, 0.0);
        v.advance(STEP * 0.6);
        assert!(float::abs(v.since_switch - STEP) < 1e-12);
        v.advance(-1.0);
        v.advance(f64::NAN);
        assert!(float::abs(v.since_switch - STEP) < 1e-12);
        v.advance(100.0);
        assert!(v.since_switch < 1.0 + 2.0 * STEP);
    }

    /// Determinism: two views switched off at the same step and run the
    /// same time hold the same light and draw bit-identical frames.
    #[test]
    fn same_steps_same_frames() {
        let mut a = IndirectView::new(Shot::Foyer, FLAG_ALL);
        let mut b = IndirectView::new(Shot::Foyer, FLAG_ALL);
        for v in [&mut a, &mut b] {
            v.set_light(false);
            v.advance(0.25);
        }
        assert_eq!(a.readouts(), b.readouts());
        let fa = a.encode(160, 100).to_vec();
        assert_eq!(fa, b.encode(160, 100));
    }

    /// Switching off dims the chandelier's light and its bulbs together,
    /// following the filament: after a second it is dark.
    #[test]
    fn switching_off_cools_the_filaments() {
        let mut v = IndirectView::new(Shot::Foyer, FLAG_ALL);
        v.set_light(false);
        v.advance(1.0);
        assert!(v.glow < 1e-3);
        match v.foyer.scene.lights[CHANDELIER] {
            LightSource::Point { lumens, .. } => assert!(lumens < 1.0),
            _ => panic!("the chandelier is a point light"),
        }
        let bulb = v.foyer.scene.node(v.foyer.bulbs[0]).material.color;
        assert!((bulb[0] - BULB_DARK[0]).abs() < 1e-3);
    }

    /// `IndirectView::step` refreshes the Foyer's live local reflection probe
    /// one cube face per step via `capture_one_face_gi`, so switching the
    /// chandelier off visibly dims the captured reflection radiance over the
    /// subsequent steps.
    #[test]
    fn live_reflection_probe_refreshes_one_face_per_step_on_switch() {
        let mut v = IndirectView::new(Shot::Foyer, FLAG_ALL);
        let rp0 = v
            .foyer
            .scene
            .reflection_probes
            .as_ref()
            .expect("live Foyer reflection probe");
        assert!(rp0.probes()[0].is_ready());
        let v0 = rp0.version();
        let (lit_rad, cov) = rp0.sample(Vec3::new(3.0, 1.5, -3.0), Vec3::Y, 0.1);
        assert!(cov > 0.9);
        assert!(lit_rad[0] > 0.1, "lit ceiling reflection={lit_rad:?}");

        v.set_light(false);
        for step in 0..6usize {
            assert_eq!(
                v.foyer.scene.reflection_probes.as_ref().unwrap().probes()[0].next_face(),
                step
            );
            v.step();
        }
        assert_eq!(
            v.foyer.scene.reflection_probes.as_ref().unwrap().version(),
            v0 + 6
        );
        v.advance(1.0);
        let (dark_rad, _) = v.foyer.scene.reflection_probes.as_ref().unwrap().sample(
            Vec3::new(3.0, 1.5, -3.0),
            Vec3::Y,
            0.1,
        );
        assert!(
            dark_rad[0] < lit_rad[0] * 0.25,
            "switching chandelier off should dim live reflection probe: lit={lit_rad:?} -> dark={dark_rad:?}"
        );
    }
}
