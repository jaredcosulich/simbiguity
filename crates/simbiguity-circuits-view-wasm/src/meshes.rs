//! Reading a 3D view's meshes from JavaScript.
//!
//! Meshes are static: the page reads each one once (vertices and triangle
//! indices, straight out of linear memory) and uploads it to the GPU; after
//! that every frame only refers to meshes by id.

use crate::slot::{with_mesh, with_view};
use crate::status::OK;
use simbiguity_render::mesh::VERTEX_STRIDE;

/// Number of meshes in the view's scene.
#[no_mangle]
pub extern "C" fn circuits_view_mesh_count(h: u32) -> i32 {
    with_view(h, |s| s.view.scene().meshes.len() as i32)
}

/// Address of mesh `i`'s interleaved vertices (`f32`: position, normal).
#[no_mangle]
pub extern "C" fn circuits_view_mesh_vertices_ptr(h: u32, i: u32) -> *const f32 {
    let mut ptr = core::ptr::null();
    with_mesh(h, i, |m| {
        ptr = m.vertices.as_ptr();
        OK
    });
    ptr
}

/// Number of `f32`s at [`circuits_view_mesh_vertices_ptr`] (6 per vertex).
#[no_mangle]
pub extern "C" fn circuits_view_mesh_vertices_len(h: u32, i: u32) -> i32 {
    with_mesh(h, i, |m| m.vertices.len() as i32)
}

/// Address of mesh `i`'s `u32` triangle indices.
#[no_mangle]
pub extern "C" fn circuits_view_mesh_indices_ptr(h: u32, i: u32) -> *const u32 {
    let mut ptr = core::ptr::null();
    with_mesh(h, i, |m| {
        ptr = m.indices.as_ptr();
        OK
    });
    ptr
}

/// Number of indices at [`circuits_view_mesh_indices_ptr`].
#[no_mangle]
pub extern "C" fn circuits_view_mesh_indices_len(h: u32, i: u32) -> i32 {
    with_mesh(h, i, |m| m.indices.len() as i32)
}

/// `f32`s per vertex in the mesh buffers.
#[no_mangle]
pub extern "C" fn circuits_view_vertex_stride() -> u32 {
    VERTEX_STRIDE as u32
}
