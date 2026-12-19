//! Mesh and procedural texture buffer query exports for
//! `simbiguity-physics-wasm`.

use crate::session::with_session;
use crate::status::{fail, OK};

/// Number of meshes in the session's scene, so JavaScript can upload each
/// one to the GPU.
#[no_mangle]
pub extern "C" fn physics_mesh_count(h: u32) -> i32 {
    with_session(h, |s| s.view.scene.meshes.len() as i32)
}

/// Address of mesh `i`'s vertex data (`f32`s), or null if `i` or the handle
/// is invalid.
#[no_mangle]
pub extern "C" fn physics_mesh_vertices_ptr(h: u32, i: u32) -> *const f32 {
    let mut ptr = core::ptr::null();
    with_session(h, |s| {
        if let Some(m) = s.view.scene.meshes.get(i as usize) {
            ptr = m.vertices.as_ptr();
            OK
        } else {
            fail(-1, "index out of bounds".into())
        }
    });
    ptr
}

/// Number of `f32` values in mesh `i`'s vertex data, or 0 if invalid.
#[no_mangle]
pub extern "C" fn physics_mesh_vertices_len(h: u32, i: u32) -> i32 {
    let mut len = 0;
    with_session(h, |s| {
        if let Some(m) = s.view.scene.meshes.get(i as usize) {
            len = m.vertices.len() as i32;
            OK
        } else {
            fail(-1, "index out of bounds".into())
        }
    });
    len
}

/// Address of mesh `i`'s triangle indices (`u32`s), or null if `i` or the
/// handle is invalid.
#[no_mangle]
pub extern "C" fn physics_mesh_indices_ptr(h: u32, i: u32) -> *const u32 {
    let mut ptr = core::ptr::null();
    with_session(h, |s| {
        if let Some(m) = s.view.scene.meshes.get(i as usize) {
            ptr = m.indices.as_ptr();
            OK
        } else {
            fail(-1, "index out of bounds".into())
        }
    });
    ptr
}

/// Number of triangle indices in mesh `i`, or 0 if invalid.
#[no_mangle]
pub extern "C" fn physics_mesh_indices_len(h: u32, i: u32) -> i32 {
    let mut len = 0;
    with_session(h, |s| {
        if let Some(m) = s.view.scene.meshes.get(i as usize) {
            len = m.indices.len() as i32;
            OK
        } else {
            fail(-1, "index out of bounds".into())
        }
    });
    len
}

/// Address of mesh `i`'s interleaved UV + tangent surface floats.
#[no_mangle]
pub extern "C" fn physics_mesh_surface_ptr(h: u32, i: u32) -> *const f32 {
    let mut ptr = core::ptr::null();
    with_session(h, |s| {
        if let Some(m) = s.view.scene.meshes.get(i as usize) {
            ptr = m.surface.as_ptr();
            OK
        } else {
            fail(-1, "index out of bounds".into())
        }
    });
    ptr
}

/// Number of `f32` values in mesh `i`'s surface buffer, or 0 if none/invalid.
#[no_mangle]
pub extern "C" fn physics_mesh_surface_len(h: u32, i: u32) -> i32 {
    let mut len = 0;
    with_session(h, |s| {
        if let Some(m) = s.view.scene.meshes.get(i as usize) {
            len = m.surface.len() as i32;
            OK
        } else {
            fail(-1, "index out of bounds".into())
        }
    });
    len
}

/// Number of procedural textures registered on the session's scene.
#[no_mangle]
pub extern "C" fn physics_texture_count(h: u32) -> i32 {
    with_session(h, |s| s.view.scene.textures.len() as i32)
}

/// Width of texture `i` in texels.
#[no_mangle]
pub extern "C" fn physics_texture_width(h: u32, i: u32) -> i32 {
    with_session(h, |s| match s.view.scene.textures.get(i as usize) {
        Some(t) => t.width as i32,
        None => fail(-1, "index out of bounds".into()),
    })
}

/// Height of texture `i` in texels.
#[no_mangle]
pub extern "C" fn physics_texture_height(h: u32, i: u32) -> i32 {
    with_session(h, |s| match s.view.scene.textures.get(i as usize) {
        Some(t) => t.height as i32,
        None => fail(-1, "index out of bounds".into()),
    })
}

/// `1` if texture `i` is sRGB colour, `0` for linear data.
#[no_mangle]
pub extern "C" fn physics_texture_srgb(h: u32, i: u32) -> i32 {
    with_session(h, |s| match s.view.scene.textures.get(i as usize) {
        Some(t) => i32::from(t.srgb),
        None => fail(-1, "index out of bounds".into()),
    })
}

/// Address of texture `i`'s RGBA8 pixel bytes.
#[no_mangle]
pub extern "C" fn physics_texture_pixels_ptr(h: u32, i: u32) -> *const u8 {
    let mut ptr = core::ptr::null();
    with_session(h, |s| match s.view.scene.textures.get(i as usize) {
        Some(t) => {
            ptr = t.pixels.as_ptr();
            OK
        }
        None => fail(-1, "index out of bounds".into()),
    });
    ptr
}

/// Byte length of texture `i`'s pixel buffer.
#[no_mangle]
pub extern "C" fn physics_texture_pixels_len(h: u32, i: u32) -> i32 {
    with_session(h, |s| match s.view.scene.textures.get(i as usize) {
        Some(t) => t.pixels.len() as i32,
        None => fail(-1, "index out of bounds".into()),
    })
}
