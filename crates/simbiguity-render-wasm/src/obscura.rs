//! The "camera obscura" demo's browser bridge: a dark room with a hole in
//! the wall ([`crate::obscura_scene`]), whose hole size, screen distance
//! and sky the page sets, with the optics engine's numbers read back.
//!
//! Exports (`render_obscura_*`) follow the same rules as the other views:
//! plain numbers in, status codes out, bulk data through linear memory.

use std::boxed::Box;

use simbiguity_render::{encode_frame, CommandBuffer, FrameBuf, OrbitCamera, Scene};

use crate::obscura_scene::{
    clamp_or, obscura_camera, obscura_scene, optics, Sky, HOLE_MAX, HOLE_MIN, SCREEN_ALBEDO,
    SCREEN_MAX, SCREEN_MIN,
};
use crate::status::{BridgeSlot, ViewTable};

/// Values `render_obscura_readouts` reports, in order.
pub const OBSCURA_READOUT_COUNT: usize = 10;

/// The room seen one way, and its frame buffers.
#[derive(Debug, Clone)]
pub struct ObscuraView {
    /// The scene.
    pub scene: Scene,
    /// Where the viewer stands.
    pub camera: OrbitCamera,
    /// The hole's diameter, metres.
    pub hole: f64,
    /// From the hole to the screen, metres.
    pub screen: f64,
    /// The garden's light.
    pub sky: Sky,
    /// Whether the viewer's eyes have adjusted to the dark.
    pub adjusted: bool,
    buf: FrameBuf,
    out: CommandBuffer,
}

impl ObscuraView {
    /// The room with a `hole` metres across, the screen `screen` metres
    /// away, under `sky` (inputs clamped to the sliders' ranges), seen by
    /// eyes that have just walked in or have `adjusted` to the dark.
    pub fn new(hole: f64, screen: f64, sky: Sky, adjusted: bool) -> ObscuraView {
        let hole = clamp_or(hole, HOLE_MIN, HOLE_MAX, 2.44e-3);
        let screen = clamp_or(screen, SCREEN_MIN, SCREEN_MAX, 3.0);
        ObscuraView {
            scene: obscura_scene(hole, screen, sky, adjusted),
            camera: obscura_camera(screen),
            hole,
            screen,
            sky,
            adjusted,
            buf: FrameBuf::with_shadow_cache(),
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

    /// The numbers the page shows: `[hole (mm), screen distance (m), sky,
    /// illuminance at the picture's centre from white paint (lux), blur
    /// (mm), the sharpest hole (mm), f-number, the white screen's
    /// luminance there (cd/m²), the garden's magnification, eyes adjusted
    /// (1/0)]`.
    pub fn readouts(&self) -> [f64; OBSCURA_READOUT_COUNT] {
        let img = optics(self.hole, self.screen, self.sky);
        [
            self.hole * 1e3,
            self.screen,
            self.sky as u32 as f64,
            img.illuminance,
            img.blur * 1e3,
            img.optimum_hole * 1e3,
            img.f_number,
            img.illuminance * f64::from(SCREEN_ALBEDO) / core::f64::consts::PI,
            img.magnification,
            if self.adjusted { 1.0 } else { 0.0 },
        ]
    }
}

type Slot = (ObscuraView, [f64; OBSCURA_READOUT_COUNT]);

impl BridgeSlot for Slot {
    fn scene(&self) -> &Scene {
        &self.0.scene
    }
    fn camera_mut(&mut self) -> Option<&mut OrbitCamera> {
        Some(&mut self.0.camera)
    }
    fn encode_len(&mut self, width: u32, height: u32) -> i32 {
        self.0.encode(width, height).len() as i32
    }
    fn commands_ptr(&self) -> *const u32 {
        self.0.out.words().as_ptr()
    }
    fn fill_readouts(&mut self) -> i32 {
        self.1 = self.0.readouts();
        OBSCURA_READOUT_COUNT as i32
    }
    fn readouts_ptr(&self) -> *const f64 {
        self.1.as_ptr()
    }
    fn as_any_mut(&mut self) -> &mut dyn core::any::Any {
        self
    }
}

thread_local! {
    static VIEWS: ViewTable = const { ViewTable::new("obscura") };
}

/// Creates a view: a hole `hole_mm` millimetres across, the screen
/// `screen_m` metres away, `sky` 0 sunny, 1 overcast, 2 dusk, 3 moonlight,
/// `adjusted` 1 for eyes adjusted to the dark. Returns its handle (≥ 1),
/// or `ERR_INDEX` for an unknown sky.
#[no_mangle]
pub extern "C" fn render_obscura_new(hole_mm: f64, screen_m: f64, sky: u32, adjusted: u32) -> i32 {
    let Some(sky) = Sky::from_index(sky) else {
        return crate::status::fail_index("sky", sky);
    };
    VIEWS.with(|t| {
        t.push(Box::new((
            ObscuraView::new(hole_mm * 1e-3, screen_m, sky, adjusted != 0),
            [0.0; OBSCURA_READOUT_COUNT],
        )))
    })
}

/// Frees view `h`.
#[no_mangle]
pub extern "C" fn render_obscura_free(h: u32) -> i32 {
    VIEWS.with(|t| t.free(h))
}

/// Encodes view `h` at `width × height`; returns the word count.
#[no_mangle]
pub extern "C" fn render_obscura_encode(h: u32, width: u32, height: u32) -> i32 {
    VIEWS.with(|t| t.encode(h, width, height))
}

/// Where view `h`'s last frame's words start.
#[no_mangle]
pub extern "C" fn render_obscura_commands_ptr(h: u32) -> *const u32 {
    VIEWS.with(|t| t.commands_ptr(h))
}

/// Orbits view `h`'s camera by degrees.
#[no_mangle]
pub extern "C" fn render_obscura_orbit(h: u32, d_yaw_deg: f64, d_pitch_deg: f64) -> i32 {
    VIEWS.with(|t| t.orbit(h, d_yaw_deg, d_pitch_deg))
}

/// Zooms view `h`'s camera by `factor`.
#[no_mangle]
pub extern "C" fn render_obscura_zoom(h: u32, factor: f64) -> i32 {
    VIEWS.with(|t| t.zoom(h, factor))
}

/// Fills view `h`'s readouts ([`ObscuraView::readouts`]); returns how many.
#[no_mangle]
pub extern "C" fn render_obscura_readouts(h: u32) -> i32 {
    VIEWS.with(|t| t.readouts(h))
}

/// Where view `h`'s readouts are.
#[no_mangle]
pub extern "C" fn render_obscura_readouts_ptr(h: u32) -> *const f64 {
    VIEWS.with(|t| t.readouts_ptr(h))
}

/// How many meshes view `h`'s scene has.
#[no_mangle]
pub extern "C" fn render_obscura_mesh_count(h: u32) -> i32 {
    VIEWS.with(|t| t.mesh_count(h))
}

/// Where mesh `i`'s vertex floats start.
#[no_mangle]
pub extern "C" fn render_obscura_mesh_vertices_ptr(h: u32, i: u32) -> *const f32 {
    VIEWS.with(|t| t.mesh_ptr(h, i, 0)).cast()
}

/// How many vertex floats mesh `i` has.
#[no_mangle]
pub extern "C" fn render_obscura_mesh_vertices_len(h: u32, i: u32) -> i32 {
    VIEWS.with(|t| t.mesh_stat(h, i, 0))
}

/// Where mesh `i`'s indices start.
#[no_mangle]
pub extern "C" fn render_obscura_mesh_indices_ptr(h: u32, i: u32) -> *const u32 {
    VIEWS.with(|t| t.mesh_ptr(h, i, 2)).cast()
}

/// How many indices mesh `i` has.
#[no_mangle]
pub extern "C" fn render_obscura_mesh_indices_len(h: u32, i: u32) -> i32 {
    VIEWS.with(|t| t.mesh_stat(h, i, 2))
}

/// How many textures view `h`'s scene has (one: the garden picture).
#[no_mangle]
pub extern "C" fn render_obscura_texture_count(h: u32) -> i32 {
    VIEWS.with(|t| t.tex_count(h))
}

/// Texture `i`'s width, texels.
#[no_mangle]
pub extern "C" fn render_obscura_texture_width(h: u32, i: u32) -> i32 {
    VIEWS.with(|t| t.tex_stat(h, i, 0))
}

/// Texture `i`'s height, texels.
#[no_mangle]
pub extern "C" fn render_obscura_texture_height(h: u32, i: u32) -> i32 {
    VIEWS.with(|t| t.tex_stat(h, i, 1))
}

/// 1 if texture `i` is sRGB-encoded colour, 0 for data.
#[no_mangle]
pub extern "C" fn render_obscura_texture_srgb(h: u32, i: u32) -> i32 {
    VIEWS.with(|t| t.tex_stat(h, i, 2))
}

/// Where texture `i`'s RGBA8 bytes start.
#[no_mangle]
pub extern "C" fn render_obscura_texture_pixels_ptr(h: u32, i: u32) -> *const u8 {
    VIEWS.with(|t| t.tex_ptr(h, i))
}

/// How many bytes texture `i` has.
#[no_mangle]
pub extern "C" fn render_obscura_texture_pixels_len(h: u32, i: u32) -> i32 {
    VIEWS.with(|t| t.tex_stat(h, i, 3))
}

#[cfg(test)]
mod tests {
    use std::vec::Vec;

    use super::*;
    use crate::status::{ERR_HANDLE, ERR_INDEX, OK};
    use simbiguity_render::Command;

    fn frame(h: u32) -> Vec<Command> {
        let n = render_obscura_encode(h, 320, 200);
        assert!(n > 0);
        // SAFETY: the view is alive and its buffer holds `n` words until the
        // next encode on this thread.
        let words =
            unsafe { core::slice::from_raw_parts(render_obscura_commands_ptr(h), n as usize) };
        CommandBuffer::decode(words).unwrap_or_default()
    }

    fn readouts(h: u32) -> [f64; OBSCURA_READOUT_COUNT] {
        assert_eq!(render_obscura_readouts(h), OBSCURA_READOUT_COUNT as i32);
        let mut r = [0.0; OBSCURA_READOUT_COUNT];
        // SAFETY: the readouts buffer of a live view is OBSCURA_READOUT_COUNT long.
        r.copy_from_slice(unsafe {
            core::slice::from_raw_parts(render_obscura_readouts_ptr(h), OBSCURA_READOUT_COUNT)
        });
        r
    }

    /// The page's whole life through the exports: make the room, draw a
    /// frame that binds the garden picture for the projector, read the
    /// readouts, orbit and zoom, free it, and find the handle gone after.
    #[test]
    fn a_view_projects_the_garden_and_frees() {
        let h = render_obscura_new(2.44, 3.0, 0, 0);
        assert!(h > 0);
        let h = h as u32;
        let cs = frame(h);
        assert!(cs.contains(&Command::BindProjector(0)), "{cs:?}");
        let r = readouts(h);
        assert!((r[0] - 2.44).abs() < 1e-9 && r[1] == 3.0 && r[2] == 0.0);
        assert!((r[5] - 2.44).abs() < 0.01, "optimum {}", r[5]);
        assert_eq!(render_obscura_texture_count(h), 1);
        assert_eq!(render_obscura_texture_width(h, 0), 384);
        assert_eq!(render_obscura_texture_pixels_len(h, 0), 384 * 256 * 4);
        assert_eq!(render_obscura_texture_srgb(h, 0), 1);
        assert_eq!(render_obscura_orbit(h, 10.0, 5.0), OK);
        assert_eq!(render_obscura_zoom(h, 0.9), OK);
        assert_eq!(render_obscura_free(h), OK);
        assert_eq!(render_obscura_encode(h, 320, 200), ERR_HANDLE);
        assert_eq!(render_obscura_free(h), ERR_HANDLE);
    }

    /// An unknown sky is refused, and unknown handles, meshes and textures
    /// report an error rather than reading another view's memory.
    #[test]
    fn bad_skies_and_handles_are_refused() {
        assert_eq!(render_obscura_new(2.0, 3.0, 9, 0), ERR_INDEX);
        assert!(render_obscura_readouts_ptr(9999).is_null());
        let h = render_obscura_new(2.0, 3.0, 1, 1) as u32;
        assert!(render_obscura_mesh_count(h) > 0);
        assert_eq!(render_obscura_mesh_vertices_len(h, 999), ERR_INDEX);
        assert_eq!(render_obscura_texture_width(h, 5), ERR_INDEX);
        assert!(render_obscura_mesh_indices_len(h, 0) > 0);
        render_obscura_free(h);
    }

    /// The readouts follow the optics: a 2.44 mm hole 3 m from the screen
    /// in sun is f/1230 and a few hundredths of a lux; the screen's
    /// luminance is that times 0.85/π.
    #[test]
    fn readouts_follow_the_optics() {
        let r = ObscuraView::new(2.44e-3, 3.0, Sky::Sunny, false).readouts();
        assert!((r[6] - 3.0 / 2.44e-3).abs() < 1e-6);
        let e = 10_000.0 * core::f64::consts::PI * (1.22e-3f64).powi(2) / 9.0;
        assert!((r[3] - e).abs() < 1e-12, "{}", r[3]);
        assert!((r[7] - e * 0.85 / core::f64::consts::PI).abs() < 1e-6);
        assert!((r[8] + 3.0 / 20.0).abs() < 1e-12);
    }

    /// The page uploads the room's meshes by reading them straight out of
    /// WASM linear memory. Read through the pointer and length exports,
    /// each mesh must be exactly the mesh the view holds, its floats must
    /// come in whole vertices (six: position and normal), and every index
    /// must name a vertex that exists. A mesh or view that is not there
    /// gives a null pointer instead of an address.
    #[test]
    fn mesh_buffers_read_through_linear_memory_match_the_scene() {
        let h = render_obscura_new(2.44, 3.0, 0, 0) as u32;
        let count = render_obscura_mesh_count(h);
        assert!(count > 0);
        for i in 0..count as u32 {
            let nv = render_obscura_mesh_vertices_len(h, i) as usize;
            let ni = render_obscura_mesh_indices_len(h, i) as usize;
            // SAFETY: the view is alive and mesh `i` holds `nv` floats and
            // `ni` indices, as the length exports just reported.
            let (verts, idx) = unsafe {
                (
                    core::slice::from_raw_parts(render_obscura_mesh_vertices_ptr(h, i), nv),
                    core::slice::from_raw_parts(render_obscura_mesh_indices_ptr(h, i), ni),
                )
            };
            let stride = simbiguity_render::mesh::VERTEX_STRIDE;
            assert_eq!(nv % stride, 0, "mesh {i}");
            assert_eq!(ni % 3, 0, "mesh {i}");
            assert!(idx.iter().all(|&k| (k as usize) < nv / stride), "mesh {i}");
            VIEWS.with(|t| {
                t.with_slot(h, &mut |s| {
                    let m = &s.scene().meshes[i as usize];
                    assert_eq!(verts, m.vertices.as_slice(), "mesh {i}");
                    assert_eq!(idx, m.indices.as_slice(), "mesh {i}");
                    OK
                })
            });
        }
        assert!(render_obscura_mesh_vertices_ptr(h, 999).is_null());
        assert!(render_obscura_mesh_indices_ptr(h, 999).is_null());
        assert_eq!(render_obscura_free(h), OK);
        assert!(render_obscura_mesh_vertices_ptr(h, 0).is_null());
        assert!(render_obscura_mesh_indices_ptr(h, 0).is_null());
    }

    /// The garden picture the projector throws through the hole is an RGBA8
    /// image 384 texels wide and 256 high, so the page must find exactly
    /// 384 × 256 × 4 = 393,216 bytes at the pixel pointer, and they must be
    /// the very bytes the scene holds. Asking for a texture that does not
    /// exist, or a view that was freed, gives `ERR_INDEX`/`ERR_HANDLE` and a
    /// null pointer rather than an address into someone else's memory.
    #[test]
    fn the_garden_texture_reads_through_linear_memory() {
        let h = render_obscura_new(2.44, 3.0, 0, 0) as u32;
        let (w, ht) = (
            render_obscura_texture_width(h, 0),
            render_obscura_texture_height(h, 0),
        );
        assert_eq!((w, ht), (384, 256));
        let n = render_obscura_texture_pixels_len(h, 0) as usize;
        assert_eq!(n, 384 * 256 * 4);
        // SAFETY: the view is alive and texture 0 holds `n` bytes, as the
        // length export just reported.
        let pixels =
            unsafe { core::slice::from_raw_parts(render_obscura_texture_pixels_ptr(h, 0), n) };
        VIEWS.with(|t| {
            t.with_slot(h, &mut |s| {
                assert_eq!(pixels, s.scene().textures[0].pixels.as_slice());
                OK
            })
        });
        assert_eq!(render_obscura_texture_height(h, 1), ERR_INDEX);
        assert!(render_obscura_texture_pixels_ptr(h, 1).is_null());
        assert_eq!(render_obscura_free(h), OK);
        assert_eq!(render_obscura_texture_height(h, 0), ERR_HANDLE);
        assert!(render_obscura_texture_pixels_ptr(h, 0).is_null());
    }
}
