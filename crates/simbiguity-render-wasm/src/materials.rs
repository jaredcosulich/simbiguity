//! The materials demo's browser bridge: rough wood, polished brass and
//! plaster under real light bulbs, exposed like a camera would expose them.
//! The scene itself is built in [`crate::materials_scene`].
//!
//! Exports (`render_materials_*`) follow the same rules as the circuit view: plain
//! numbers in, status codes out, bulk data through linear memory.

use std::cell::RefCell;
use std::string::String;
use std::vec::Vec;

use simbiguity_math::Vec3;
use simbiguity_render::brdf::{illuminance, point_candela};
use simbiguity_render::commands::LIGHT_STRIDE;
use simbiguity_render::{
    encode_frame, Command, CommandBuffer, DecodeError, FrameBuf, LightSource, Mesh, OrbitCamera,
    Scene, MAX_LIGHTS,
};

pub use crate::materials_scene::materials_scene;
use crate::status::{fail, ERR_HANDLE, ERR_INDEX, OK};

/// Error code for a ninth light.
pub const ERR_TOO_MANY_LIGHTS: i32 = -6;

/// Values `render_materials_readouts` reports, in order.
pub const MAT_READOUT_COUNT: usize = 5;

/// One materials scene and its frame buffers.
#[derive(Debug, Clone)]
pub struct MaterialsView {
    /// The scene.
    pub scene: Scene,
    /// The camera.
    pub camera: OrbitCamera,
    /// How far above the spheres the bulb hangs, metres.
    pub distance: f64,
    buf: FrameBuf,
    out: CommandBuffer,
}

impl MaterialsView {
    /// A view of [`materials_scene`] from the front.
    pub fn new(distance: f64, lights: u32) -> MaterialsView {
        MaterialsView {
            scene: materials_scene(distance, lights),
            camera: OrbitCamera {
                target: Vec3::new(0.0, 0.35, 0.0),
                yaw: 0.0,
                pitch: 18f64.to_radians(),
                distance: 3.2,
                min_distance: 1.5,
                max_distance: 8.0,
                ..OrbitCamera::default()
            },
            distance,
            buf: FrameBuf::new(),
            out: CommandBuffer::new(),
        }
    }

    /// Encodes one frame; returns its words.
    pub fn encode(&mut self, width: u32, height: u32) -> &[u32] {
        encode_frame(
            &self.scene,
            &self.camera,
            width,
            height,
            &mut self.buf,
            &mut self.out,
        );
        self.out.words()
    }

    /// The numbers the page shows: `[lights, lumens of the first light,
    /// its candela, lux it puts on a surface facing it `distance` metres
    /// away, EV₁₀₀]`.
    pub fn readouts(&self) -> [f64; MAT_READOUT_COUNT] {
        let first = self.scene.lights.first().copied();
        let (lumens, lux) = match first {
            Some(
                l @ LightSource::Point {
                    position, lumens, ..
                },
            ) => {
                let below = position - Vec3::new(0.0, self.distance, 0.0);
                (lumens, illuminance(&l, below, Vec3::Y))
            }
            _ => (0.0, 0.0),
        };
        [
            self.scene.lights.len() as f64,
            lumens,
            point_candela(lumens),
            lux,
            self.scene.ev100,
        ]
    }
}

/// Encodes a `SetLights` command with `n` lights and decodes it again, the
/// way any backend would: `OK` up to [`MAX_LIGHTS`], otherwise
/// [`ERR_TOO_MANY_LIGHTS`] with the decoder's reason as the last error.
pub fn check_lights(n: u32) -> i32 {
    let mut b = CommandBuffer::new();
    b.push(&Command::SetLights(std::vec![
        [0.0; LIGHT_STRIDE];
        n as usize
    ]));
    match CommandBuffer::decode(b.words()) {
        Ok(_) => OK,
        Err(e) => fail(ERR_TOO_MANY_LIGHTS, light_refusal(&e)),
    }
}

/// The decoder's refusal of a light array, worded for a learner reading
/// the demo page rather than for a programmer reading a stack trace.
/// The shader's light array has room for [`MAX_LIGHTS`]; anything beyond
/// would be silently dropped on the GPU, so the decoder refuses it.
pub fn light_refusal(e: &DecodeError) -> String {
    match e {
        DecodeError::TooManyLights { count, .. } => {
            std::format!("a frame may carry at most {MAX_LIGHTS} lights; this one had {count}")
        }
        other => std::format!("the decoder refused the light array: {other:?}"),
    }
}

/// A live view and the readouts buffer `render_materials_readouts` fills for it.
type Slot = (MaterialsView, [f64; MAT_READOUT_COUNT]);

thread_local! {
    static VIEWS: RefCell<Vec<Option<Slot>>> = const { RefCell::new(Vec::new()) };
}

fn with(h: u32, f: impl FnOnce(&mut MaterialsView, &mut [f64; MAT_READOUT_COUNT]) -> i32) -> i32 {
    VIEWS.with(|t| {
        let mut t = t.borrow_mut();
        match (h as usize)
            .checked_sub(1)
            .and_then(|i| t.get_mut(i))
            .and_then(Option::as_mut)
        {
            Some((v, r)) => f(v, r),
            None => fail(
                ERR_HANDLE,
                std::format!("no materials view with handle {h}"),
            ),
        }
    })
}

/// Builds a materials scene: bulb `distance` m above the spheres, `lights`
/// bulbs (1 = one tungsten bulb, 2..=8 = a coloured ring). Returns a handle
/// (never `0`).
#[no_mangle]
pub extern "C" fn render_materials_new(distance: f64, lights: u32) -> u32 {
    VIEWS.with(|t| {
        let mut t = t.borrow_mut();
        t.push(Some((
            MaterialsView::new(distance, lights),
            [0.0; MAT_READOUT_COUNT],
        )));
        t.len() as u32
    })
}

/// Frees a materials view.
#[no_mangle]
pub extern "C" fn render_materials_free(h: u32) -> i32 {
    VIEWS.with(|t| {
        let mut t = t.borrow_mut();
        match (h as usize).checked_sub(1).and_then(|i| t.get_mut(i)) {
            Some(slot @ Some(_)) => {
                *slot = None;
                OK
            }
            _ => fail(
                ERR_HANDLE,
                std::format!("no materials view with handle {h}"),
            ),
        }
    })
}

/// Encodes the current frame; returns its length in words.
#[no_mangle]
pub extern "C" fn render_materials_encode(h: u32, width: u32, height: u32) -> i32 {
    with(h, |v, _| v.encode(width, height).len() as i32)
}

/// Address of the frame [`render_materials_encode`] wrote.
#[no_mangle]
pub extern "C" fn render_materials_commands_ptr(h: u32) -> *const u32 {
    let mut ptr = core::ptr::null();
    with(h, |v, _| {
        ptr = v.out.words().as_ptr();
        OK
    });
    ptr
}

/// Orbits the camera by degrees.
#[no_mangle]
pub extern "C" fn render_materials_orbit(h: u32, d_yaw_deg: f64, d_pitch_deg: f64) -> i32 {
    with(h, |v, _| {
        v.camera
            .orbit(d_yaw_deg.to_radians(), d_pitch_deg.to_radians());
        OK
    })
}

/// Multiplies the camera distance by `factor` (clamped).
#[no_mangle]
pub extern "C" fn render_materials_zoom(h: u32, factor: f64) -> i32 {
    with(h, |v, _| {
        v.camera.zoom(factor);
        OK
    })
}

/// Fills the readouts buffer; returns [`MAT_READOUT_COUNT`].
#[no_mangle]
pub extern "C" fn render_materials_readouts(h: u32) -> i32 {
    with(h, |v, r| {
        *r = v.readouts();
        MAT_READOUT_COUNT as i32
    })
}

/// Address of the readouts [`render_materials_readouts`] filled.
#[no_mangle]
pub extern "C" fn render_materials_readouts_ptr(h: u32) -> *const f64 {
    let mut ptr = core::ptr::null();
    with(h, |_, r| {
        ptr = r.as_ptr();
        OK
    });
    ptr
}

/// See [`check_lights`].
#[no_mangle]
pub extern "C" fn render_materials_check_lights(n: u32) -> i32 {
    check_lights(n)
}

fn with_mesh(h: u32, i: u32, f: impl FnOnce(&Mesh) -> i32) -> i32 {
    with(h, |v, _| match v.scene.meshes.get(i as usize) {
        Some(m) => f(m),
        None => fail(ERR_INDEX, std::format!("no mesh {i}")),
    })
}

/// Number of meshes in the scene.
#[no_mangle]
pub extern "C" fn render_materials_mesh_count(h: u32) -> i32 {
    with(h, |v, _| v.scene.meshes.len() as i32)
}

/// Address of mesh `i`'s interleaved vertices.
#[no_mangle]
pub extern "C" fn render_materials_mesh_vertices_ptr(h: u32, i: u32) -> *const f32 {
    let mut ptr = core::ptr::null();
    with_mesh(h, i, |m| {
        ptr = m.vertices.as_ptr();
        OK
    });
    ptr
}

/// Number of `f32`s at [`render_materials_mesh_vertices_ptr`].
#[no_mangle]
pub extern "C" fn render_materials_mesh_vertices_len(h: u32, i: u32) -> i32 {
    with_mesh(h, i, |m| m.vertices.len() as i32)
}

/// Address of mesh `i`'s indices.
#[no_mangle]
pub extern "C" fn render_materials_mesh_indices_ptr(h: u32, i: u32) -> *const u32 {
    let mut ptr = core::ptr::null();
    with_mesh(h, i, |m| {
        ptr = m.indices.as_ptr();
        OK
    });
    ptr
}

/// Number of indices at [`render_materials_mesh_indices_ptr`].
#[no_mangle]
pub extern "C" fn render_materials_mesh_indices_len(h: u32, i: u32) -> i32 {
    with_mesh(h, i, |m| m.indices.len() as i32)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::status::last_error;

    fn close(a: f64, b: f64, tol: f64) -> bool {
        (a - b).abs() <= tol
    }

    /// An 800 lm bulb shines Φ / 4π ≈ 63.66 candela in every direction,
    /// and a surface facing it 1 m away receives I / d² ≈ 63.66 lux: the
    /// two numbers the page shows under the picture.
    #[test]
    fn readouts_at_one_metre_match_hand_calculation() {
        let v = MaterialsView::new(1.0, 1);
        let r = v.readouts();
        let cd = 800.0 / (4.0 * core::f64::consts::PI);
        assert_eq!(r[0], 1.0);
        assert_eq!(r[1], 800.0);
        assert!(close(r[2], cd, 1e-9), "candela {}", r[2]);
        assert!(close(r[3], cd, 1e-9), "lux {}", r[3]);
        assert_eq!(r[4], crate::materials_scene::EV100);
    }

    /// Moving the bulb from 1 m to 2 m keeps its candela but quarters the
    /// lux (63.66 → 15.92): the inverse-square law, read off the page.
    #[test]
    fn readouts_at_two_metres_are_a_quarter() {
        let near = MaterialsView::new(1.0, 1).readouts();
        let far = MaterialsView::new(2.0, 1).readouts();
        assert_eq!(near[2], far[2]);
        assert!(close(far[3] / near[3], 0.25, 1e-12));
        assert!(close(far[3], 15.915, 1e-3));
    }

    /// Eight lights fit in one PBR draw, so the check accepts them.
    #[test]
    fn eight_lights_are_accepted() {
        assert_eq!(check_lights(8), OK);
        assert_eq!(check_lights(1), OK);
    }

    /// A ninth light is refused with its own error code and a sentence a
    /// learner can read, not the decoder's internal debug text.
    #[test]
    fn ninth_light_is_refused_in_plain_words() {
        assert_eq!(check_lights(9), ERR_TOO_MANY_LIGHTS);
        assert_eq!(
            last_error(),
            "a frame may carry at most 8 lights; this one had 9"
        );
    }

    /// Any other decoder failure still says what went wrong, so a bug in
    /// the light encoding is never reported as "too many lights".
    #[test]
    fn other_refusals_name_the_decoder_error() {
        let msg = light_refusal(&DecodeError::Truncated);
        assert!(msg.contains("Truncated"), "{msg}");
        assert!(!msg.contains("at most"), "{msg}");
    }

    /// The bridge round trip: make a view, encode a frame, read its
    /// readouts and meshes, then free it. A freed or never-issued handle is
    /// refused with `ERR_HANDLE` instead of touching memory.
    #[test]
    fn bridge_round_trip_and_bad_handles() {
        let h = render_materials_new(1.0, 8);
        assert!(h > 0);
        assert!(render_materials_encode(h, 64, 48) > 2);
        assert!(!render_materials_commands_ptr(h).is_null());
        assert_eq!(render_materials_readouts(h), MAT_READOUT_COUNT as i32);
        assert!(!render_materials_readouts_ptr(h).is_null());
        assert_eq!(render_materials_mesh_count(h), 3);
        assert!(render_materials_mesh_vertices_len(h, 0) > 0);
        assert!(render_materials_mesh_indices_len(h, 0) > 0);
        assert_eq!(render_materials_mesh_vertices_len(h, 99), ERR_INDEX);
        assert_eq!(render_materials_orbit(h, 10.0, 5.0), OK);
        assert_eq!(render_materials_zoom(h, 1.1), OK);
        assert_eq!(render_materials_free(h), OK);
        assert_eq!(render_materials_free(h), ERR_HANDLE);
        assert_eq!(render_materials_encode(h, 64, 48), ERR_HANDLE);
        assert_eq!(render_materials_readouts(0), ERR_HANDLE);
        assert!(render_materials_commands_ptr(0).is_null());
    }

    /// The page asks the bridge, not the Rust function, whether a light
    /// count will fit. Zero, one and eight lights are all accepted (the
    /// shader's array holds up to eight); nine and twenty are refused with
    /// `ERR_TOO_MANY_LIGHTS` and a sentence that names the real count.
    #[test]
    fn the_light_check_export_accepts_up_to_eight() {
        for n in [0, 1, 8] {
            assert_eq!(render_materials_check_lights(n), OK, "{n} lights");
        }
        assert_eq!(render_materials_check_lights(9), ERR_TOO_MANY_LIGHTS);
        assert_eq!(
            last_error(),
            "a frame may carry at most 8 lights; this one had 9"
        );
        assert_eq!(render_materials_check_lights(20), ERR_TOO_MANY_LIGHTS);
        assert_eq!(
            last_error(),
            "a frame may carry at most 8 lights; this one had 20"
        );
    }

    /// The page uploads every mesh by reading its vertices and indices
    /// straight out of WASM linear memory. Read through the pointer and
    /// length exports, each mesh must be exactly the mesh the view holds,
    /// its vertex floats must come in whole vertices (six floats: position
    /// and normal), and every index must name a vertex that exists, or the
    /// GPU would draw garbage. A mesh or view that is not there gives a
    /// null pointer instead of an address.
    #[test]
    fn mesh_buffers_read_through_linear_memory_match_the_scene() {
        let h = render_materials_new(1.0, 1);
        let count = render_materials_mesh_count(h);
        assert_eq!(count, 3);
        for i in 0..count as u32 {
            let nv = render_materials_mesh_vertices_len(h, i) as usize;
            let ni = render_materials_mesh_indices_len(h, i) as usize;
            // SAFETY: the view is alive and mesh `i` holds `nv` floats and
            // `ni` indices, as the length exports just reported.
            let (verts, idx) = unsafe {
                (
                    core::slice::from_raw_parts(render_materials_mesh_vertices_ptr(h, i), nv),
                    core::slice::from_raw_parts(render_materials_mesh_indices_ptr(h, i), ni),
                )
            };
            let stride = simbiguity_render::mesh::VERTEX_STRIDE;
            assert_eq!(nv % stride, 0, "mesh {i}");
            assert_eq!(ni % 3, 0, "mesh {i}");
            assert!(idx.iter().all(|&k| (k as usize) < nv / stride), "mesh {i}");
            with(h, |v, _| {
                let m = &v.scene.meshes[i as usize];
                assert_eq!(verts, m.vertices.as_slice(), "mesh {i}");
                assert_eq!(idx, m.indices.as_slice(), "mesh {i}");
                OK
            });
        }
        assert!(render_materials_mesh_vertices_ptr(h, 99).is_null());
        assert!(render_materials_mesh_indices_ptr(h, 99).is_null());
        assert_eq!(render_materials_free(h), OK);
        assert!(render_materials_mesh_vertices_ptr(h, 0).is_null());
        assert!(render_materials_mesh_indices_ptr(h, 0).is_null());
    }
}
