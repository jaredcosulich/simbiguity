//! Session table, handle management, error mapping, and shared [`Session`]
//! construction/refresh helpers for `simbiguity-physics-wasm`.

use std::cell::RefCell;
use std::vec::Vec;

use simbiguity_physics::{error::PhysicsError, World};
use simbiguity_physics_view::PhysicsView;
use simbiguity_render::FrameBuf;

use crate::status::{fail, ERR_HANDLE, ERR_INDEX, OK};
use crate::trackers::{ChainTracker, FlipTracker};

/// One running demo: a physics world, the view that draws it, and the
/// buffers JavaScript reads (draw commands, energies, positions). JavaScript
/// refers to it by the handle the `physics_new_*` function returned.
pub struct Session {
    pub(crate) world: World,
    pub(crate) view: PhysicsView,
    pub(crate) commands: simbiguity_render::CommandBuffer,
    pub(crate) frame_buf: FrameBuf,
    pub(crate) time: f64,
    pub(crate) step_time_ms: f64,
    pub(crate) results: [f64; 4],
    pub(crate) positions_buf: Vec<f64>,
    pub(crate) impacts_buf: Vec<f64>,
    pub(crate) flip_tracker: Option<FlipTracker>,
    pub(crate) chain_tracker: Option<ChainTracker>,
}

impl Session {
    /// Builds a [`Session`] from `world` using a default [`PhysicsView`],
    /// populating initial energy results and particle positions.
    pub(crate) fn from_world(world: World) -> Self {
        Self::from_world_with_view(world, PhysicsView::new())
    }

    /// Builds a [`Session`] from `world` and a preconfigured [`PhysicsView`],
    /// populating initial energy results and particle positions.
    pub(crate) fn from_world_with_view(world: World, view: PhysicsView) -> Self {
        let mut s = Self {
            world,
            view,
            commands: simbiguity_render::CommandBuffer::new(),
            frame_buf: FrameBuf::new(),
            time: 0.0,
            step_time_ms: 0.0,
            results: [0.0; 4],
            positions_buf: Vec::new(),
            impacts_buf: Vec::with_capacity(simbiguity_physics::MAX_IMPACTS * 5),
            flip_tracker: None,
            chain_tracker: None,
        };
        s.refresh_buffers();
        s
    }

    /// Initializes intermediate-axis flip tracking and records the Landau
    /// closed-form flip interval for `world.bodies[0]`.
    pub(crate) fn init_flip_tracker(&mut self) {
        self.flip_tracker = FlipTracker::from_world(&self.world);
    }

    /// Records linearly interpolated sign-change times of the tracked body's
    /// intermediate-axis body-frame spin after each simulation step.
    pub(crate) fn update_flip_tracker(&mut self) {
        if let Some(tracker) = &mut self.flip_tracker {
            tracker.update(&self.world);
        }
    }

    /// Initializes hanging-chain zero-crossing period tracking and records
    /// Bernoulli's closed-form mode-1 period for `world.cloths[0]`.
    pub(crate) fn init_chain_tracker(&mut self) {
        self.chain_tracker = ChainTracker::from_world(&self.world);
    }

    /// Records linearly interpolated zero-crossing times of the tracked
    /// hanging chain's free end to compute its live swing period.
    pub(crate) fn update_chain_tracker(&mut self) {
        if let Some(tracker) = &mut self.chain_tracker {
            tracker.update(&self.world);
        }
    }

    /// Recomputes the `[KE, PE_g, PE_s, total]` energy summary, flat
    /// `[x, y, z, ...]` particle position buffer, and flat
    /// `[impulse, speed, x, y, kind, ...]` impact buffer from `self.world`.
    pub(crate) fn refresh_buffers(&mut self) {
        let e = self.world.compute_energy();
        self.results = [
            e.kinetic,
            e.potential_gravity,
            e.potential_spring,
            e.total(),
        ];
        self.positions_buf.clear();
        self.positions_buf.reserve(self.world.particles.len() * 3);
        for p in &self.world.particles {
            self.positions_buf.push(p.position.x);
            self.positions_buf.push(p.position.y);
            self.positions_buf.push(p.position.z);
        }
        self.impacts_buf.clear();
        for imp in self.world.impacts() {
            self.impacts_buf.push(imp.impulse);
            self.impacts_buf.push(imp.speed);
            self.impacts_buf.push(imp.position.x);
            self.impacts_buf.push(imp.position.y);
            self.impacts_buf.push(f64::from(imp.kind as u8));
        }
        let gravity_len = self.world.gravity.acceleration.length();
        let max_floats = simbiguity_physics::MAX_IMPACTS * 5;
        for c in &self.world.contacts.last_impacts {
            if self.impacts_buf.len() >= max_floats {
                break;
            }
            let resting = 1.5 * gravity_len * c.dt;
            if c.impulse > 0.0 && c.approach_speed > resting {
                self.impacts_buf.push(c.impulse);
                self.impacts_buf.push(c.approach_speed);
                self.impacts_buf.push(c.point.x);
                self.impacts_buf.push(c.point.y);
                self.impacts_buf
                    .push(if c.body_a.is_none() { 1.0 } else { 0.0 });
            }
        }
    }
}

/// Tennis-racket flip-interval readout in seconds: `0` returns the live
/// interval between the last two intermediate-axis sign changes (`NaN` before
/// two flips have occurred), and `1` returns the Landau elliptic-function
/// closed form. Returns `NaN` for invalid handles or unknown indices.
#[no_mangle]
pub extern "C" fn physics_tennis_racket_readout(h: u32, index: u32) -> f64 {
    with_session_ref(h, f64::NAN, |s| {
        s.flip_tracker.as_ref().map_or(f64::NAN, |t| match index {
            0 => t.live_interval(),
            1 => t.landau_interval(),
            _ => f64::NAN,
        })
    })
}

thread_local! {
    static SLOTS: RefCell<Vec<Option<Session>>> = const { RefCell::new(Vec::new()) };
}

/// Inserts `session` into the first free slot and returns its 1-based handle.
pub(crate) fn insert(session: Session) -> u32 {
    SLOTS.with(|slots| {
        let mut slots = slots.borrow_mut();
        for (i, slot) in slots.iter_mut().enumerate() {
            if slot.is_none() {
                *slot = Some(session);
                return (i as u32) + 1;
            }
        }
        slots.push(Some(session));
        slots.len() as u32
    })
}

/// Inserts `Ok(session)` and returns its handle, or records `Err(e)` as the
/// last error and returns `0`.
pub(crate) fn insert_or_fail(res: Result<Session, PhysicsError>) -> u32 {
    match res {
        Ok(s) => insert(s),
        Err(e) => {
            map_error(e);
            0
        }
    }
}

/// Removes the session behind `h`, returning [`OK`] or [`ERR_HANDLE`].
pub(crate) fn remove(h: u32) -> i32 {
    SLOTS.with(|slots| {
        let mut slots = slots.borrow_mut();
        match (h as usize).checked_sub(1).and_then(|i| slots.get_mut(i)) {
            Some(slot @ Some(_)) => {
                *slot = None;
                OK
            }
            _ => fail(ERR_HANDLE, "invalid handle".into()),
        }
    })
}

#[inline(never)]
fn with_session_dyn(h: u32, f: &mut dyn FnMut(&mut Session) -> i32) -> i32 {
    SLOTS.with(|slots| {
        let mut slots = slots.borrow_mut();
        let idx = (h as usize).wrapping_sub(1);
        if let Some(Some(session)) = slots.get_mut(idx) {
            f(session)
        } else {
            fail(ERR_HANDLE, "invalid handle".into())
        }
    })
}

/// Runs `f` mutably on the live session behind `h`, or records [`ERR_HANDLE`].
pub(crate) fn with_session<F>(h: u32, f: F) -> i32
where
    F: FnOnce(&mut Session) -> i32,
{
    let mut f = Some(f);
    with_session_dyn(h, &mut |s| match f.take() {
        Some(func) => func(s),
        None => OK,
    })
}

#[inline(never)]
fn with_session_ref_dyn(h: u32, f: &mut dyn FnMut(&Session)) {
    SLOTS.with(|slots| {
        let slots = slots.borrow();
        let idx = (h as usize).wrapping_sub(1);
        if let Some(Some(session)) = slots.get(idx) {
            f(session);
        }
    });
}

/// Runs `f` immutably on the live session behind `h`, or returns `default`.
pub(crate) fn with_session_ref<T>(h: u32, default: T, f: impl FnOnce(&Session) -> T) -> T {
    let mut out = default;
    let mut f = Some(f);
    with_session_ref_dyn(h, &mut |s| {
        if let Some(func) = f.take() {
            out = func(s);
        }
    });
    out
}

/// Maps a [`PhysicsError`] to its bridge status code and records a readable
/// error message in `physics_last_error_*`.
pub(crate) fn map_error(e: PhysicsError) -> i32 {
    match e {
        PhysicsError::IndexOutOfBounds => fail(ERR_INDEX, "index out of bounds".into()),
        PhysicsError::InvalidParameter => fail(-2, "invalid parameter".into()),
        PhysicsError::InvalidTimeStep => fail(-2, "invalid time step".into()),
        _ => fail(-3, "physics error".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::status::{physics_last_error_len, physics_last_error_ptr};
    use simbiguity_math::vec::Vec3;

    fn read_last_error() -> String {
        let len = physics_last_error_len() as usize;
        let bytes = unsafe { core::slice::from_raw_parts(physics_last_error_ptr(), len) };
        String::from_utf8(bytes.to_vec()).expect("valid UTF-8")
    }

    /// `Session::from_world` and `Session::refresh_buffers` populate particle
    /// positions and mechanical energy accurately, and reflect updates after
    /// world mutations.
    #[test]
    fn session_from_world_and_refresh_buffers_track_state() {
        let mut world = World::new();
        world
            .add_particle(2.0, Vec3::new(1.0, 3.0, -2.0), false)
            .expect("add particle");
        world.particles[0].velocity = Vec3::new(3.0, 0.0, 0.0);

        let mut s = Session::from_world(world);
        assert_eq!(s.positions_buf, vec![1.0, 3.0, -2.0]);
        assert!((s.results[0] - 9.0).abs() < 1e-9, "KE = 0.5*2*3^2 = 9 J");

        s.world.particles[0].position = Vec3::new(4.0, 5.0, 6.0);
        s.refresh_buffers();
        assert_eq!(s.positions_buf, vec![4.0, 5.0, 6.0]);
    }

    /// Dropping a rigid body (`box_drop`) emits real floor contact impulses
    /// into `impacts_buf` once the box hits the ground, while resting contact
    /// impulses below the `1.5 * g * dt` threshold are filtered out.
    #[test]
    fn box_drop_rigid_body_impacts_populate_impacts_buf_above_resting_threshold() {
        let mut world = World::new();
        world.setup_box_drop().expect("box_drop setup");
        let mut s = Session::from_world(world);

        let mut peak_impulse = 0.0_f64;
        let mut impact_steps = 0_usize;
        let dt = 1.0 / 60.0;
        for _ in 0..150 {
            s.world.step(dt).expect("step");
            s.refresh_buffers();
            assert_eq!(s.impacts_buf.len() % 5, 0);
            if !s.impacts_buf.is_empty() {
                impact_steps += 1;
                for chunk in s.impacts_buf.chunks_exact(5) {
                    assert!(chunk[0] > 0.0, "impulse must be positive");
                    assert!(
                        chunk[1] > 1.5 * 9.81 * dt,
                        "speed must exceed resting threshold"
                    );
                    assert_eq!(chunk[4], 1.0, "ground contact kind should be 1.0");
                    peak_impulse = peak_impulse.max(chunk[0]);
                }
            }
        }
        assert!(
            impact_steps >= 1,
            "expected at least one rigid-body floor impact"
        );
        assert!(
            peak_impulse > 1.0,
            "expected physical impulse > 1 N·s, got {peak_impulse}"
        );
    }

    /// `insert_or_fail`, `with_session`, `with_session_ref`, and `remove`
    /// manage handle lifecycles and report `ERR_HANDLE` after removal or on 0.
    #[test]
    fn session_table_lifecycle_and_error_mapping() {
        assert_eq!(insert_or_fail(Err(PhysicsError::InvalidParameter)), 0);
        assert_eq!(read_last_error(), "invalid parameter");
        assert_eq!(map_error(PhysicsError::IndexOutOfBounds), ERR_INDEX);
        assert_eq!(read_last_error(), "index out of bounds");
        assert_eq!(map_error(PhysicsError::InvalidTimeStep), -2);
        assert_eq!(read_last_error(), "invalid time step");

        let h = insert_or_fail(Ok(Session::from_world(World::new())));
        assert_ne!(h, 0);
        assert_eq!(with_session_ref(h, 99, |s| s.world.particles.len()), 0);
        assert_eq!(with_session(h, |_| OK), OK);
        assert_eq!(remove(h), OK);
        assert_eq!(remove(h), ERR_HANDLE);
        assert_eq!(with_session(h, |_| OK), ERR_HANDLE);
        assert_eq!(with_session_ref(h, 99, |s| s.world.particles.len()), 99);
        assert_eq!(with_session(0, |_| OK), ERR_HANDLE);
    }

    /// `init_flip_tracker`, `update_flip_tracker`, and
    /// `physics_tennis_racket_readout` expose the Landau period immediately,
    /// measure the live flip interval after two sign changes, and return `NaN`
    /// for out-of-range indices or invalid handles.
    #[test]
    fn flip_tracker_and_readout_measure_live_and_landau_intervals() {
        let mut world = World::new();
        world.setup_tennis_racket().unwrap();
        let mut s = Session::from_world(world);
        s.init_flip_tracker();
        let h = insert(s);

        assert!(physics_tennis_racket_readout(h, 0).is_nan());
        let landau = physics_tennis_racket_readout(h, 1);
        assert!((landau - 1.603897).abs() < 1e-4, "landau={landau}");
        assert!(physics_tennis_racket_readout(h, 2).is_nan());
        assert!(physics_tennis_racket_readout(0, 1).is_nan());

        let dt = 1.0 / 240.0;
        for _ in 0..960 {
            with_session(h, |s| {
                s.world.step(dt).unwrap();
                s.update_flip_tracker();
                OK
            });
        }
        let live = physics_tennis_racket_readout(h, 0);
        assert!(live.is_finite(), "expected finite live flip interval");
        assert!(
            ((live - landau) / landau).abs() < 0.01,
            "live={live} vs landau={landau}"
        );
        assert_eq!(remove(h), OK);
        assert!(physics_tennis_racket_readout(h, 1).is_nan());
    }
}
