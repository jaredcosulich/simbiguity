//! The material library demo's browser bridge: procedural wood, plaster,
//! wallpaper and brass under a moving bulb. The scenes are built in
//! [`crate::gallery_scene`].
//!
//! Exports (`render_gallery_*`) follow the same rules as the other views: plain
//! numbers in, status codes out, bulk data (meshes, texture pixels, the
//! frame) through linear memory. Meshes and textures are static: read them
//! once after `render_gallery_new` and upload them.

use std::cell::RefCell;
use std::vec::Vec;

use simbiguity_math::Vec3;
use simbiguity_render::{encode_frame, CommandBuffer, FrameBuf, OrbitCamera};

use crate::aging_scene::AgingFocus;
use crate::gallery_scene::{gallery_scene, GalleryScene, Mode};
use crate::status::{fail, OK};

/// Error code for a texture size the generator refuses.
pub const ERR_TEXTURE_SIZE: i32 = -7;

/// Values `render_gallery_readouts` reports, in order: mode, texture count, bulb
/// x, y, z, then the first two baked albedo hashes as (high, low) 32-bit
/// halves (`0` when there is no second material).
pub const GAL_READOUT_COUNT: usize = 9;

/// One gallery scene, its camera and its frame buffers.
#[derive(Debug, Clone)]
pub struct GalleryView {
    /// The scene and its baked materials.
    pub gallery: GalleryScene,
    /// The camera.
    pub camera: OrbitCamera,
    buf: FrameBuf,
    out: CommandBuffer,
}

impl GalleryView {
    /// Builds `mode` with textures baked at `size` from `seed`, and frames it.
    pub fn new(
        mode: Mode,
        seed: u64,
        size: u32,
    ) -> Result<GalleryView, simbiguity_texture::TextureError> {
        let gallery = gallery_scene(mode, seed, size)?;
        let camera = match mode {
            Mode::Gallery => OrbitCamera {
                target: Vec3::new(-0.2, 0.55, -0.6),
                yaw: 20f64.to_radians(),
                pitch: 16f64.to_radians(),
                distance: 3.4,
                min_distance: 1.0,
                max_distance: 6.0,
                ..OrbitCamera::default()
            },
            Mode::Aging(cfg) => match cfg.focus {
                AgingFocus::All => OrbitCamera {
                    target: Vec3::new(0.08, 0.48, -0.05),
                    yaw: 16f64.to_radians(),
                    pitch: 20f64.to_radians(),
                    distance: 2.35,
                    min_distance: 0.5,
                    max_distance: 5.5,
                    ..OrbitCamera::default()
                },
                AgingFocus::Chair => OrbitCamera {
                    target: Vec3::new(-0.55, 0.56, -0.06),
                    yaw: 32f64.to_radians(),
                    pitch: 24f64.to_radians(),
                    distance: 1.38,
                    min_distance: 0.4,
                    max_distance: 4.0,
                    ..OrbitCamera::default()
                },
                AgingFocus::Lamp => OrbitCamera {
                    target: Vec3::new(0.24, 0.58, -0.12),
                    yaw: 22f64.to_radians(),
                    pitch: 16f64.to_radians(),
                    distance: 0.96,
                    min_distance: 0.35,
                    max_distance: 3.5,
                    ..OrbitCamera::default()
                },
                AgingFocus::Pan => OrbitCamera {
                    target: Vec3::new(-0.02, 0.36, 0.04),
                    yaw: 4f64.to_radians(),
                    pitch: 34f64.to_radians(),
                    distance: 1.25,
                    min_distance: 0.4,
                    max_distance: 3.5,
                    ..OrbitCamera::default()
                },
                AgingFocus::Shelf => OrbitCamera {
                    target: Vec3::new(0.0, 0.63, -0.10),
                    yaw: 24f64.to_radians(),
                    pitch: 22f64.to_radians(),
                    distance: 1.35,
                    min_distance: 0.4,
                    max_distance: 4.0,
                    ..OrbitCamera::default()
                },
            },
            Mode::Parallax => OrbitCamera {
                target: Vec3::new(0.0, 0.04, -0.04),
                yaw: 8f64.to_radians(),
                pitch: 36f64.to_radians(),
                distance: 1.52,
                min_distance: 0.4,
                max_distance: 4.0,
                ..OrbitCamera::default()
            },
            _ => OrbitCamera {
                target: Vec3::ZERO,
                yaw: 0.0,
                pitch: 0.0,
                distance: 1.55,
                min_distance: 0.5,
                max_distance: 4.0,
                ..OrbitCamera::default()
            },
        };
        Ok(GalleryView {
            gallery,
            camera,
            buf: FrameBuf::new(),
            out: CommandBuffer::new(),
        })
    }

    /// Encodes one frame; returns its words.
    pub fn encode(&mut self, width: u32, height: u32) -> &[u32] {
        encode_frame(
            &self.gallery.scene,
            &self.camera,
            width,
            height,
            &mut self.buf,
            &mut self.out,
        );
        self.out.words()
    }

    /// The numbers the page shows (layout on [`GAL_READOUT_COUNT`]).
    pub fn readouts(&self) -> [f64; GAL_READOUT_COUNT] {
        let g = &self.gallery;
        let mode = match g.mode {
            Mode::Gallery => 0.0,
            Mode::Normals(_) => 1.0,
            Mode::Seeds => 2.0,
            Mode::Aging(_) => 3.0,
            Mode::Parallax => 4.0,
        };
        let at = g.scene.node(g.bulb).transform.transform_point(Vec3::ZERO);
        let halves = |i: usize| {
            g.baked.get(i).map_or((0.0, 0.0), |b| {
                (
                    f64::from((b.albedo_hash >> 32) as u32),
                    f64::from(b.albedo_hash as u32),
                )
            })
        };
        let (a_hi, a_lo) = halves(0);
        let (b_hi, b_lo) = halves(1);
        [
            mode,
            g.scene.textures.len() as f64,
            at.x,
            at.y,
            at.z,
            a_hi,
            a_lo,
            b_hi,
            b_lo,
        ]
    }
}

type Slot = (GalleryView, [f64; GAL_READOUT_COUNT]);

thread_local! {
    static VIEWS: RefCell<Vec<Option<Slot>>> = const { RefCell::new(Vec::new()) };
}

fn with(h: u32, mut f: impl FnMut(&mut GalleryView, &mut [f64; GAL_READOUT_COUNT]) -> i32) -> i32 {
    with_dyn(h, &mut f)
}

#[inline(never)]
fn with_dyn(
    h: u32,
    f: &mut dyn FnMut(&mut GalleryView, &mut [f64; GAL_READOUT_COUNT]) -> i32,
) -> i32 {
    VIEWS.with(|t| {
        let mut t = t.borrow_mut();
        match (h as usize)
            .checked_sub(1)
            .and_then(|i| t.get_mut(i))
            .and_then(Option::as_mut)
        {
            Some((v, r)) => f(v, r),
            None => crate::status::fail_handle("gallery", h),
        }
    })
}

/// Builds a gallery scene: `mode` `0` gallery, `1` normal-map comparison
/// of preset `material`, `2` two oak seeds; textures `size × size` baked
/// from `seed`. Returns a handle (never `0`), or `0` with the reason as the
/// last error when the size is refused.
#[no_mangle]
pub extern "C" fn render_gallery_new(mode: u32, material: u32, seed: u32, size: u32) -> u32 {
    render_gallery_new_weathered(mode, material, seed, size, 25.0, 0, 0)
}

/// Builds a gallery scene with aging parameters: `mode` `0` gallery, `1`
/// normals, `2` seeds, `3` aging, `4` parallax; `age_years` (`0..=100`),
/// `environment` (`0` dry room, `1` damp cellar, `2` outdoors) and `focus`
/// (`0` all, `1` chair, `2` lamp, `3` pan comparison, `4` dusty shelf).
#[no_mangle]
pub extern "C" fn render_gallery_new_weathered(
    mode: u32,
    material: u32,
    seed: u32,
    size: u32,
    age_years: f64,
    environment: u32,
    focus: u32,
) -> u32 {
    let m = Mode::from_weathered_ids(mode, material, age_years, environment, focus);
    match GalleryView::new(m, u64::from(seed), size) {
        Ok(v) => VIEWS.with(|t| {
            let mut t = t.borrow_mut();
            t.push(Some((v, [0.0; GAL_READOUT_COUNT])));
            t.len() as u32
        }),
        Err(_) => {
            fail(
                ERR_TEXTURE_SIZE,
                std::string::String::from("cannot bake textures"),
            );
            0
        }
    }
}

/// Frees a gallery view.
#[no_mangle]
pub extern "C" fn render_gallery_free(h: u32) -> i32 {
    VIEWS.with(|t| {
        let mut t = t.borrow_mut();
        match (h as usize).checked_sub(1).and_then(|i| t.get_mut(i)) {
            Some(slot @ Some(_)) => {
                *slot = None;
                OK
            }
            _ => crate::status::fail_handle("gallery", h),
        }
    })
}

/// Moves the bulb to where it is `t` seconds into its loop.
#[no_mangle]
pub extern "C" fn render_gallery_set_time(h: u32, t: f64) -> i32 {
    with(h, |v, _| {
        v.gallery.set_time(t);
        OK
    })
}

/// Encodes the current frame; returns its length in words.
#[no_mangle]
pub extern "C" fn render_gallery_encode(h: u32, width: u32, height: u32) -> i32 {
    with(h, |v, _| v.encode(width, height).len() as i32)
}

/// Address of the frame [`render_gallery_encode`] wrote.
#[no_mangle]
pub extern "C" fn render_gallery_commands_ptr(h: u32) -> *const u32 {
    let mut ptr = core::ptr::null();
    with(h, |v, _| {
        ptr = v.out.words().as_ptr();
        OK
    });
    ptr
}

/// Orbits the camera by degrees.
#[no_mangle]
pub extern "C" fn render_gallery_orbit(h: u32, d_yaw_deg: f64, d_pitch_deg: f64) -> i32 {
    with(h, |v, _| {
        v.camera
            .orbit(d_yaw_deg.to_radians(), d_pitch_deg.to_radians());
        OK
    })
}

/// Multiplies the camera distance by `factor` (clamped).
#[no_mangle]
pub extern "C" fn render_gallery_zoom(h: u32, factor: f64) -> i32 {
    with(h, |v, _| {
        v.camera.zoom(factor);
        OK
    })
}

/// Fills the readouts buffer; returns [`GAL_READOUT_COUNT`].
#[no_mangle]
pub extern "C" fn render_gallery_readouts(h: u32) -> i32 {
    with(h, |v, r| {
        *r = v.readouts();
        GAL_READOUT_COUNT as i32
    })
}

/// Address of the readouts [`render_gallery_readouts`] filled.
#[no_mangle]
pub extern "C" fn render_gallery_readouts_ptr(h: u32) -> *const f64 {
    let mut ptr = core::ptr::null();
    with(h, |_, r| {
        ptr = r.as_ptr();
        OK
    });
    ptr
}

#[inline(never)]
fn gallery_mesh_len(h: u32, i: u32, kind: u32) -> i32 {
    with_dyn(
        h,
        &mut |v, _| match v.gallery.scene.meshes.get(i as usize) {
            Some(m) => match kind {
                0 => m.vertices.len() as i32,
                1 => m.surface.len() as i32,
                _ => m.indices.len() as i32,
            },
            None => crate::status::fail_index("mesh", i),
        },
    )
}

#[inline(never)]
fn gallery_mesh_ptr(h: u32, i: u32, kind: u32) -> *const () {
    let mut ptr = core::ptr::null();
    with_dyn(
        h,
        &mut |v, _| match v.gallery.scene.meshes.get(i as usize) {
            Some(m) => {
                ptr = match kind {
                    0 => m.vertices.as_ptr().cast(),
                    1 => m.surface.as_ptr().cast(),
                    _ => m.indices.as_ptr().cast(),
                };
                OK
            }
            None => crate::status::fail_index("mesh", i),
        },
    );
    ptr
}

#[inline(never)]
fn gallery_tex_stat(h: u32, i: u32, kind: u32) -> i32 {
    with_dyn(
        h,
        &mut |v, _| match v.gallery.scene.textures.get(i as usize) {
            Some(t) => match kind {
                0 => t.width as i32,
                1 => t.height as i32,
                2 => i32::from(t.srgb),
                _ => t.pixels.len() as i32,
            },
            None => crate::status::fail_index("texture", i),
        },
    )
}

/// Number of meshes in the scene.
#[no_mangle]
pub extern "C" fn render_gallery_mesh_count(h: u32) -> i32 {
    with(h, |v, _| v.gallery.scene.meshes.len() as i32)
}

/// Address of mesh `i`'s interleaved position + normal floats.
#[no_mangle]
pub extern "C" fn render_gallery_mesh_vertices_ptr(h: u32, i: u32) -> *const f32 {
    gallery_mesh_ptr(h, i, 0).cast()
}

/// Number of `f32`s at [`render_gallery_mesh_vertices_ptr`].
#[no_mangle]
pub extern "C" fn render_gallery_mesh_vertices_len(h: u32, i: u32) -> i32 {
    gallery_mesh_len(h, i, 0)
}

/// Address of mesh `i`'s interleaved UV + tangent floats.
#[no_mangle]
pub extern "C" fn render_gallery_mesh_surface_ptr(h: u32, i: u32) -> *const f32 {
    gallery_mesh_ptr(h, i, 1).cast()
}

/// Number of `f32`s at [`render_gallery_mesh_surface_ptr`] (`0` for an untextured mesh).
#[no_mangle]
pub extern "C" fn render_gallery_mesh_surface_len(h: u32, i: u32) -> i32 {
    gallery_mesh_len(h, i, 1)
}

/// Address of mesh `i`'s indices.
#[no_mangle]
pub extern "C" fn render_gallery_mesh_indices_ptr(h: u32, i: u32) -> *const u32 {
    gallery_mesh_ptr(h, i, 2).cast()
}

/// Number of indices at [`render_gallery_mesh_indices_ptr`].
#[no_mangle]
pub extern "C" fn render_gallery_mesh_indices_len(h: u32, i: u32) -> i32 {
    gallery_mesh_len(h, i, 2)
}

/// Number of textures in the scene.
#[no_mangle]
pub extern "C" fn render_gallery_texture_count(h: u32) -> i32 {
    with(h, |v, _| v.gallery.scene.textures.len() as i32)
}

/// Width of texture `i`, texels.
#[no_mangle]
pub extern "C" fn render_gallery_texture_width(h: u32, i: u32) -> i32 {
    gallery_tex_stat(h, i, 0)
}

/// Height of texture `i`, texels.
#[no_mangle]
pub extern "C" fn render_gallery_texture_height(h: u32, i: u32) -> i32 {
    gallery_tex_stat(h, i, 1)
}

/// `1` if texture `i` is sRGB colour, `0` if it is linear data.
#[no_mangle]
pub extern "C" fn render_gallery_texture_srgb(h: u32, i: u32) -> i32 {
    gallery_tex_stat(h, i, 2)
}

/// Address of texture `i`'s RGBA8 bytes.
#[no_mangle]
pub extern "C" fn render_gallery_texture_pixels_ptr(h: u32, i: u32) -> *const u8 {
    let mut ptr = core::ptr::null();
    with_dyn(
        h,
        &mut |v, _| match v.gallery.scene.textures.get(i as usize) {
            Some(t) => {
                ptr = t.pixels.as_ptr();
                OK
            }
            None => crate::status::fail_index("texture", i),
        },
    );
    ptr
}

/// Number of bytes at [`render_gallery_texture_pixels_ptr`].
#[no_mangle]
pub extern "C" fn render_gallery_texture_pixels_len(h: u32, i: u32) -> i32 {
    gallery_tex_stat(h, i, 3)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::status::{last_error, ERR_HANDLE, ERR_INDEX};

    /// The whole round trip a page makes: build the normals view, read
    /// meshes (with UVs) and textures out, encode a frame that binds those
    /// textures, read the readouts, free. Calling the freed handle is an
    /// error, not a crash.
    #[test]
    fn gallery_bridge_round_trip() {
        let h = render_gallery_new(1, 3, 5, 16);
        assert_ne!(h, 0);
        let meshes = render_gallery_mesh_count(h);
        assert!(meshes >= 2);
        assert_eq!(
            render_gallery_mesh_surface_len(h, 0),
            render_gallery_mesh_vertices_len(h, 0)
        );
        assert!(render_gallery_mesh_indices_len(h, 0) > 0);
        assert_eq!(render_gallery_texture_count(h), 3);
        assert_eq!(
            (
                render_gallery_texture_width(h, 0),
                render_gallery_texture_height(h, 0)
            ),
            (16, 16)
        );
        assert_eq!(render_gallery_texture_pixels_len(h, 2), 16 * 16 * 4);
        assert_eq!(
            (
                render_gallery_texture_srgb(h, 0),
                render_gallery_texture_srgb(h, 2)
            ),
            (1, 0)
        );
        assert!(!render_gallery_texture_pixels_ptr(h, 0).is_null());

        assert_eq!(render_gallery_set_time(h, 1.5), OK);
        let words = render_gallery_encode(h, 320, 200);
        assert!(words > 2);
        let frame =
            unsafe { core::slice::from_raw_parts(render_gallery_commands_ptr(h), words as usize) };
        let cs = CommandBuffer::decode(frame).unwrap_or_default();
        assert!(cs
            .iter()
            .any(|c| matches!(c, simbiguity_render::Command::BindTextures([0, 1, 2]))));

        assert_eq!(render_gallery_readouts(h), GAL_READOUT_COUNT as i32);
        let r = unsafe {
            core::slice::from_raw_parts(render_gallery_readouts_ptr(h), GAL_READOUT_COUNT)
        };
        assert_eq!((r[0], r[1]), (1.0, 3.0));
        assert_eq!((r[7], r[8]), (0.0, 0.0), "no second material");

        assert_eq!(render_gallery_free(h), OK);
        assert_eq!(render_gallery_mesh_count(h), ERR_HANDLE);
        assert_eq!(render_gallery_free(h), ERR_HANDLE);
    }

    /// The readouts carry each 64-bit albedo hash as two 32-bit halves
    /// (an f64 holds any 32-bit integer exactly, but not every 64-bit one);
    /// putting the halves back together gives the hash.
    #[test]
    fn readouts_split_hashes_into_halves() {
        let Ok(v) = GalleryView::new(Mode::Seeds, 3, 8) else {
            panic!("bake failed")
        };
        let r = v.readouts();
        for (k, b) in v.gallery.baked.iter().enumerate() {
            let joined = ((r[5 + 2 * k] as u64) << 32) | r[6 + 2 * k] as u64;
            assert_eq!(joined, b.albedo_hash);
        }
        assert_eq!(r[0], 2.0);
    }

    /// A size the texture crate refuses (0) gives handle 0 and the reason
    /// as the last error; a mesh or texture index past the end is an index
    /// error.
    #[test]
    fn bad_size_and_bad_index_are_errors() {
        assert_eq!(render_gallery_new(0, 0, 1, 0), 0);
        assert!(last_error().contains("cannot bake"), "{}", last_error());
        let h = render_gallery_new(2, 0, 1, 8);
        assert_eq!(render_gallery_texture_width(h, 99), ERR_INDEX);
        assert_eq!(render_gallery_mesh_vertices_len(h, 99), ERR_INDEX);
        assert_eq!(render_gallery_free(h), OK);
    }

    /// Orbiting and zooming move the camera within its limits.
    #[test]
    fn orbit_and_zoom_move_the_camera() {
        let h = render_gallery_new(0, 0, 1, 8);
        let before = with_camera(h);
        assert_eq!(render_gallery_orbit(h, 30.0, 0.0), OK);
        assert_eq!(render_gallery_zoom(h, 100.0), OK);
        let after = with_camera(h);
        assert!((after.yaw - before.yaw - 30f64.to_radians()).abs() < 1e-9);
        assert_eq!(after.distance, after.max_distance);
        assert_eq!(render_gallery_free(h), OK);
    }

    /// A page uploads each mesh to the GPU by reading three buffers out of
    /// WebAssembly memory: positions + normals, UVs + tangents (the
    /// "surface" a normal map needs) and triangle indices. Read through
    /// their pointers, all three equal the mesh a native view of the same
    /// mode, seed and size builds. Every index names a vertex that exists,
    /// and a textured mesh has one six-float surface entry per vertex. A
    /// mesh past the end, or a freed handle, gives the null pointer.
    #[test]
    fn mesh_ptrs_read_back_each_mesh() {
        use simbiguity_render::mesh::{SURFACE_STRIDE, VERTEX_STRIDE};
        let h = render_gallery_new(1, 3, 5, 8);
        assert_ne!(h, 0);
        let Ok(native) = GalleryView::new(Mode::from_ids(1, 3), 5, 8) else {
            panic!("bake failed")
        };
        let n = render_gallery_mesh_count(h);
        assert_eq!(n as usize, native.gallery.scene.meshes.len());
        for i in 0..n as u32 {
            let m = &native.gallery.scene.meshes[i as usize];
            let vlen = render_gallery_mesh_vertices_len(h, i) as usize;
            let slen = render_gallery_mesh_surface_len(h, i) as usize;
            let ilen = render_gallery_mesh_indices_len(h, i) as usize;
            // SAFETY: the view is alive and mesh `i` holds `vlen`, `slen`
            // and `ilen` items in its three buffers.
            let (verts, surf, idx) = unsafe {
                (
                    core::slice::from_raw_parts(render_gallery_mesh_vertices_ptr(h, i), vlen),
                    core::slice::from_raw_parts(render_gallery_mesh_surface_ptr(h, i), slen),
                    core::slice::from_raw_parts(render_gallery_mesh_indices_ptr(h, i), ilen),
                )
            };
            assert_eq!(verts, m.vertices.as_slice());
            assert_eq!(surf, m.surface.as_slice());
            assert_eq!(idx, m.indices.as_slice());
            let vertex_count = vlen / VERTEX_STRIDE;
            assert!(idx.iter().all(|&k| (k as usize) < vertex_count));
            if slen > 0 {
                assert_eq!(slen, vertex_count * SURFACE_STRIDE);
            }
        }
        // Mesh 0 is textured here (see the round trip test).
        assert!(render_gallery_mesh_surface_len(h, 0) > 0);
        assert!(render_gallery_mesh_vertices_ptr(h, n as u32).is_null());
        assert!(render_gallery_mesh_surface_ptr(h, n as u32).is_null());
        assert!(render_gallery_mesh_indices_ptr(h, n as u32).is_null());
        assert_eq!(render_gallery_free(h), OK);
        assert!(render_gallery_mesh_vertices_ptr(h, 0).is_null());
        assert!(render_gallery_mesh_surface_ptr(h, 0).is_null());
        assert!(render_gallery_mesh_indices_ptr(h, 0).is_null());
    }

    /// `render_gallery_new_weathered` builds both the aging showcase (mode 3)
    /// and the parallax stone showcase (mode 4), emitting `BindHeightMap` and
    /// `Uniform::Parallax` commands in the encoded frame.
    #[test]
    fn weathered_and_parallax_modes_encode_height_maps() {
        let h_age = render_gallery_new_weathered(3, 0, 1, 16, 60.0, 1, 3);
        assert_ne!(h_age, 0);
        let words_age = render_gallery_encode(h_age, 320, 200);
        assert!(words_age > 2);
        assert_eq!(render_gallery_readouts(h_age), GAL_READOUT_COUNT as i32);
        let r_age = unsafe {
            core::slice::from_raw_parts(render_gallery_readouts_ptr(h_age), GAL_READOUT_COUNT)
        };
        assert_eq!(r_age[0], 3.0);
        assert_eq!(render_gallery_free(h_age), OK);

        let h_pom = render_gallery_new_weathered(4, 7, 2, 16, 25.0, 0, 0);
        assert_ne!(h_pom, 0);
        let words_pom = render_gallery_encode(h_pom, 320, 200);
        assert!(words_pom > 2);
        let frame = unsafe {
            core::slice::from_raw_parts(render_gallery_commands_ptr(h_pom), words_pom as usize)
        };
        let cs = CommandBuffer::decode(frame).unwrap_or_default();
        assert!(cs
            .iter()
            .any(|c| matches!(c, simbiguity_render::Command::BindHeightMap(_))));
        assert!(cs.iter().any(|c| matches!(
            c,
            simbiguity_render::Command::SetUniformF32(simbiguity_render::Uniform::Parallax, v)
                if *v > 0.0
        )));
        assert_eq!(render_gallery_free(h_pom), OK);
    }

    fn with_camera(h: u32) -> OrbitCamera {
        let mut cam = OrbitCamera::default();
        with(h, |v, _| {
            cam = v.camera;
            OK
        });
        cam
    }
}
