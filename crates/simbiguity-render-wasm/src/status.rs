//! Status codes and the readable message behind the last failure.
//!
//! Every export that can fail returns an `i32`: `>= 0` is a result, `< 0` is
//! one of the codes below. After a negative code, `render_last_error_ptr()` and
//! `render_last_error_len()` locate a UTF-8 message in linear memory.

use std::cell::RefCell;
use std::string::String;

/// Success.
pub const OK: i32 = 0;
/// The handle is unknown or was freed.
pub const ERR_HANDLE: i32 = -1;
/// The index is out of range (a mesh that does not exist).
pub const ERR_INDEX: i32 = -5;

thread_local! {
    static LAST_ERROR: RefCell<String> = const { RefCell::new(String::new()) };
}

/// Records `message` as the last error and returns `code`.
#[inline(never)]
pub fn fail(code: i32, message: String) -> i32 {
    LAST_ERROR.with(|e| *e.borrow_mut() = message);
    code
}

/// Appends `n` in base 10 without pulling `core::fmt` into WASM bridges.
pub(crate) fn push_usize(out: &mut String, mut n: usize) {
    let mut buf = [0u8; 20];
    let mut i = buf.len();
    loop {
        i -= 1;
        buf[i] = b'0' + (n % 10) as u8;
        n /= 10;
        if n == 0 {
            break;
        }
    }
    for &b in &buf[i..] {
        out.push(b as char);
    }
}

/// Records `"no {kind} view with handle {h}"` and returns [`ERR_HANDLE`].
#[inline(never)]
pub(crate) fn fail_handle(kind: &str, h: u32) -> i32 {
    let mut msg = String::from("no ");
    msg.push_str(kind);
    msg.push_str(" view with handle ");
    push_usize(&mut msg, h as usize);
    fail(ERR_HANDLE, msg)
}

/// Records `"no {kind} {i}"` and returns [`ERR_INDEX`].
#[inline(never)]
pub(crate) fn fail_index(kind: &str, i: u32) -> i32 {
    let mut msg = String::from("no ");
    msg.push_str(kind);
    msg.push(' ');
    push_usize(&mut msg, i as usize);
    fail(ERR_INDEX, msg)
}

/// Records a static message and returns `code`.
#[inline(never)]
pub(crate) fn fail_str(code: i32, msg: &str) -> i32 {
    fail(code, String::from(msg))
}

/// Shared mesh stat lookup across render bridges (`0` vertices, `1` surface, `2` indices).
#[inline(never)]
pub(crate) fn scene_mesh_stat(scene: &simbiguity_render::Scene, i: u32, kind: u32) -> i32 {
    match scene.meshes.get(i as usize) {
        Some(m) => match kind {
            0 => m.vertices.len() as i32,
            1 => m.surface.len() as i32,
            _ => m.indices.len() as i32,
        },
        None => fail_index("mesh", i),
    }
}

/// Shared mesh buffer pointer lookup across render bridges (`0` vertices, `1` surface, `2` indices).
#[inline(never)]
pub(crate) fn scene_mesh_ptr(scene: &simbiguity_render::Scene, i: u32, kind: u32) -> *const () {
    match scene.meshes.get(i as usize) {
        Some(m) => match kind {
            0 => m.vertices.as_ptr().cast(),
            1 => m.surface.as_ptr().cast(),
            _ => m.indices.as_ptr().cast(),
        },
        None => {
            fail_index("mesh", i);
            core::ptr::null()
        }
    }
}

/// Shared texture stat lookup across render bridges (`0` width, `1` height, `2` srgb, `3` pixels).
#[inline(never)]
pub(crate) fn scene_tex_stat(scene: &simbiguity_render::Scene, i: u32, kind: u32) -> i32 {
    match scene.textures.get(i as usize) {
        Some(t) => match kind {
            0 => t.width as i32,
            1 => t.height as i32,
            2 => i32::from(t.srgb),
            _ => t.pixels.len() as i32,
        },
        None => fail_index("texture", i),
    }
}

/// Shared texture pixel pointer lookup across render bridges.
#[inline(never)]
pub(crate) fn scene_tex_ptr(scene: &simbiguity_render::Scene, i: u32) -> *const u8 {
    match scene.textures.get(i as usize) {
        Some(t) => t.pixels.as_ptr(),
        None => {
            fail_index("texture", i);
            core::ptr::null()
        }
    }
}

/// The last error message, for native callers and tests.
pub fn last_error() -> String {
    LAST_ERROR.with(|e| e.borrow().clone())
}

/// Address of the last error message (UTF-8).
#[no_mangle]
pub extern "C" fn render_last_error_ptr() -> *const u8 {
    LAST_ERROR.with(|e| e.borrow().as_ptr())
}

/// Length in bytes of the last error message.
#[no_mangle]
pub extern "C" fn render_last_error_len() -> u32 {
    LAST_ERROR.with(|e| e.borrow().len() as u32)
}

/// The version of this bridge's browser API. It goes up by one whenever an export is renamed, removed, or changes meaning, so a JavaScript wrapper can refuse to run against a bridge it does not understand.
pub const ABI_VERSION: u32 = 1;

/// Reports [`ABI_VERSION`] so JavaScript can check compatibility before calling anything else.
#[no_mangle]
pub extern "C" fn render_abi_version() -> u32 {
    ABI_VERSION
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifies that render failure updates the last error and pointers.
    #[test]
    fn test_render_status_fail() {
        let code = fail(ERR_HANDLE, String::from("render error"));
        assert_eq!(code, ERR_HANDLE);
        assert_eq!(render_last_error_len(), 12);
        assert_eq!(last_error(), "render error");
    }

    /// JavaScript cannot receive a Rust `String`, so after a failing call it
    /// reads the message out of WebAssembly memory: `render_last_error_len`
    /// bytes starting at `render_last_error_ptr`. Here a real failure (freeing
    /// a camera view that never existed) is provoked, and those bytes decode
    /// as UTF-8 to exactly the message the bridge recorded, including a
    /// non-ASCII character to show the length counts bytes, not letters.
    #[test]
    fn last_error_ptr_reads_back_the_message() {
        assert_eq!(crate::camera::render_camera_free(9999), ERR_HANDLE);
        // SAFETY: the message lives until the next failure on this thread.
        let bytes = unsafe {
            core::slice::from_raw_parts(render_last_error_ptr(), render_last_error_len() as usize)
        };
        assert_eq!(
            core::str::from_utf8(bytes),
            Ok("no camera view with handle 9999")
        );

        fail(ERR_INDEX, String::from("no mesh π"));
        assert_eq!(render_last_error_len(), 10, "π is two bytes in UTF-8");
        // SAFETY: as above.
        let bytes = unsafe {
            core::slice::from_raw_parts(render_last_error_ptr(), render_last_error_len() as usize)
        };
        assert_eq!(core::str::from_utf8(bytes), Ok("no mesh π"));
    }

    /// Checks that the render bridge reports API version 1. JavaScript asks
    /// for this number first: if a page was written for a different version
    /// of the export names, it can stop with a clear message instead of
    /// calling a function that no longer exists.
    #[test]
    fn render_bridge_reports_abi_version_1() {
        assert_eq!(render_abi_version(), 1);
        assert_eq!(render_abi_version(), ABI_VERSION);
    }

    /// Shared status error helpers format handle, index and static messages cleanly.
    #[test]
    fn fail_handle_index_and_str_helpers() {
        assert_eq!(fail_handle("flagship", 9), ERR_HANDLE);
        assert_eq!(last_error(), "no flagship view with handle 9");
        assert_eq!(fail_index("mesh", 4), ERR_INDEX);
        assert_eq!(last_error(), "no mesh 4");
        assert_eq!(fail_str(ERR_HANDLE, "invalid flagship handle"), ERR_HANDLE);
        assert_eq!(last_error(), "invalid flagship handle");
    }
}
