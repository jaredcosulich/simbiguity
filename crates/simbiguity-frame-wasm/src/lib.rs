//! Shared WebAssembly frame-encoder bridge (`frame_*` C-ABI).
//!
//! Accepts delta-compressed scene-wire bytes produced by any 3D engine bridge's
//! [`simbiguity_render::SceneWriter`], updates a persistent
//! [`simbiguity_render::SceneMirror`], and runs the unchanged
//! [`simbiguity_render::encode_frame`] once in a single browser-cached module.
#![deny(missing_docs)]

mod determinism;
mod status;

use std::boxed::Box;
use std::format;
use std::vec::Vec;

use simbiguity_core::Fingerprint;
use simbiguity_render::{encode_frame, CommandBuffer, FrameBuf, SceneMirror};

pub use status::ABI_VERSION;

/// Persistent host-side frame encoder pairing one [`SceneMirror`] with its
/// reusable [`FrameBuf`], wire staging buffer, and output [`CommandBuffer`].
pub struct FrameHost {
    mirror: SceneMirror,
    buf: FrameBuf,
    out: CommandBuffer,
    input: Vec<u8>,
}

impl Default for FrameHost {
    fn default() -> FrameHost {
        FrameHost::new()
    }
}

impl FrameHost {
    /// Creates an empty frame host ready to receive wire frames.
    pub fn new() -> FrameHost {
        FrameHost {
            mirror: SceneMirror::new(),
            buf: FrameBuf::new(),
            out: CommandBuffer::new(),
            input: Vec::new(),
        }
    }

    /// Ensures the staging input buffer can hold `len` bytes and returns its
    /// writable pointer.
    pub fn input_ptr(&mut self, len: usize) -> *mut u8 {
        if self.input.len() < len {
            self.input.resize(len, 0);
        }
        self.input.as_mut_ptr()
    }

    /// Applies the first `len` bytes of the staging input buffer to the scene
    /// mirror.
    pub fn apply_input(&mut self, len: usize) -> Result<(), simbiguity_render::WireError> {
        let slice = self
            .input
            .get(..len)
            .ok_or(simbiguity_render::WireError::Truncated)?;
        self.mirror.apply(slice)
    }

    /// Encodes the mirrored scene at viewport `width × height`, returning the
    /// number of command-buffer words written.
    pub fn encode(&mut self, width: u32, height: u32) -> usize {
        encode_frame(
            self.mirror.scene(),
            self.mirror.camera(),
            width.max(1),
            height.max(1),
            &mut self.buf,
            &mut self.out,
        );
        self.out.words().len()
    }

    /// Pointer to the most recently encoded draw-command words.
    pub fn commands_ptr(&self) -> *const u32 {
        self.out.words().as_ptr()
    }

    /// 64-bit FNV-1a digest of the most recently encoded draw-command words.
    pub fn fingerprint(&self) -> u64 {
        let mut fp = Fingerprint::new();
        fp.u32(self.out.words().len() as u32);
        for &w in self.out.words() {
            fp.u32(w);
        }
        fp.finish()
    }
}

fn ptr_ref<'a>(handle: usize) -> Option<&'a FrameHost> {
    if handle == 0 {
        status::set_error("null frame host handle");
        return None;
    }
    // SAFETY: Handles are created exclusively by `frame_new` via
    // `Box::into_raw` and freed once by `frame_free`.
    Some(unsafe { &*(handle as *const FrameHost) })
}

fn ptr_mut<'a>(handle: usize) -> Option<&'a mut FrameHost> {
    if handle == 0 {
        status::set_error("null frame host handle");
        return None;
    }
    // SAFETY: Handles are created exclusively by `frame_new` via
    // `Box::into_raw` and freed once by `frame_free`.
    Some(unsafe { &mut *(handle as *mut FrameHost) })
}

/// Returns the browser ABI version spoken by this bridge (`1`).
#[no_mangle]
pub extern "C" fn frame_abi_version() -> u32 {
    ABI_VERSION
}

/// Pointer to the last UTF-8 error message.
#[no_mangle]
pub extern "C" fn frame_last_error_ptr() -> *const u8 {
    status::last_error_ptr()
}

/// Byte length of the last UTF-8 error message.
#[no_mangle]
pub extern "C" fn frame_last_error_len() -> usize {
    status::last_error_len()
}

/// Allocates a new [`FrameHost`] and returns its opaque handle.
#[no_mangle]
pub extern "C" fn frame_new() -> usize {
    status::clear_error();
    Box::into_raw(Box::new(FrameHost::new())) as usize
}

/// Releases a [`FrameHost`] allocated by [`frame_new`].
#[no_mangle]
pub extern "C" fn frame_free(handle: usize) {
    if handle != 0 {
        // SAFETY: Reclaims the allocation created by `frame_new`.
        let _ = unsafe { Box::from_raw(handle as *mut FrameHost) };
    }
}

/// Reserves at least `len` bytes in the host's wire input buffer and returns
/// its writable pointer (or null on invalid handle).
#[no_mangle]
pub extern "C" fn frame_input_ptr(handle: usize, len: usize) -> *mut u8 {
    status::clear_error();
    let Some(host) = ptr_mut(handle) else {
        return core::ptr::null_mut();
    };
    host.input_ptr(len)
}

/// Applies `len` bytes of scene-wire data from the host's input buffer.
/// Returns `0` on success or `-1` on error.
#[no_mangle]
pub extern "C" fn frame_apply(handle: usize, len: usize) -> i32 {
    status::clear_error();
    let Some(host) = ptr_mut(handle) else {
        return -1;
    };
    match host.apply_input(len) {
        Ok(()) => 0,
        Err(e) => {
            status::set_error(format!("{e}"));
            -1
        }
    }
}

/// Encodes one frame of the mirrored scene for viewport `width × height` and
/// returns the command-buffer word count (or `-1` on invalid handle).
#[no_mangle]
pub extern "C" fn frame_encode(handle: usize, width: u32, height: u32) -> i32 {
    status::clear_error();
    let Some(host) = ptr_mut(handle) else {
        return -1;
    };
    host.encode(width, height) as i32
}

/// Pointer to the encoded draw-command buffer words.
#[no_mangle]
pub extern "C" fn frame_commands_ptr(handle: usize) -> *const u32 {
    ptr_ref(handle).map_or(core::ptr::null(), FrameHost::commands_ptr)
}

/// 64-bit FNV-1a digest of the host's most recently encoded command buffer
/// (or `0` on invalid handle).
#[no_mangle]
pub extern "C" fn frame_fingerprint(handle: usize) -> u64 {
    ptr_ref(handle).map_or(0, FrameHost::fingerprint)
}

/// Runs the canonical stateless determinism probe across `steps` wire frames
/// and returns its 64-bit FNV-1a digest.
#[no_mangle]
pub extern "C" fn frame_det_probe(scenario: u32, seed: u32, steps: u32) -> u64 {
    determinism::probe(scenario, seed, steps)
}

/// Runs the canonical stateless determinism probe twice at `steps + k` and
/// returns the verified 64-bit digest (or `0` on mismatch).
#[no_mangle]
pub extern "C" fn frame_det_replay(scenario: u32, seed: u32, steps: u32, k: u32) -> u64 {
    determinism::replay(scenario, seed, steps, k)
}

#[cfg(test)]
mod tests {
    use super::*;
    use simbiguity_math::{Mat4, Vec3};
    use simbiguity_render::{Material, Mesh, OrbitCamera, Scene, SceneWriter, WireCamera};

    /// Exercises the full `frame_*` C-ABI lifecycle: ABI version, null-handle
    /// error reporting, corrupt wire rejection, valid wire apply/encode, and
    /// stateless determinism probe/replay exports.
    #[test]
    fn c_abi_lifecycle_apply_encode_and_errors() {
        assert_eq!(frame_abi_version(), ABI_VERSION);
        assert!(frame_input_ptr(0, 16).is_null());
        assert!(frame_last_error_len() > 0);
        assert!(!frame_last_error_ptr().is_null());
        assert_eq!(frame_apply(0, 0), -1);
        assert_eq!(frame_encode(0, 64, 64), -1);
        assert!(frame_commands_ptr(0).is_null());

        let h = frame_new();
        assert_ne!(h, 0);

        // Corrupt wire packet fails with descriptive error.
        let bad = [0u8; 12];
        let ptr = frame_input_ptr(h, bad.len());
        assert!(!ptr.is_null());
        unsafe {
            core::ptr::copy_nonoverlapping(bad.as_ptr(), ptr, bad.len());
        }
        assert_eq!(frame_apply(h, bad.len()), -1);
        assert!(frame_last_error_len() > 0);

        // Valid wire frame applies cleanly and produces non-empty draw commands.
        let mut scene = Scene::new();
        let mesh = scene.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0)));
        scene.add_node(mesh, Mat4::IDENTITY, Material::lit([0.8, 0.7, 0.6]));
        let mut writer = SceneWriter::new();
        let mut wire = Vec::new();
        writer
            .write(
                &scene,
                &WireCamera::Orbit(OrbitCamera::default()),
                &mut wire,
            )
            .expect("write wire");
        let dst = frame_input_ptr(h, wire.len());
        assert!(!dst.is_null());
        unsafe {
            core::ptr::copy_nonoverlapping(wire.as_ptr(), dst, wire.len());
        }
        assert_eq!(frame_apply(h, wire.len()), 0);
        let words = frame_encode(h, 320, 200);
        assert!(words > 10, "expected encoded command words, got {words}");
        assert!(!frame_commands_ptr(h).is_null());
        assert_ne!(frame_fingerprint(h), 0);
        assert_eq!(frame_fingerprint(0), 0);

        assert_ne!(frame_det_probe(0, 1, 4), 0);
        assert_eq!(frame_det_replay(0, 1, 4, 2), frame_det_probe(0, 1, 6));

        // Direct `FrameHost::apply_input` exercises the Rust-side staging path.
        let mut host = FrameHost::new();
        let stage = host.input_ptr(wire.len());
        unsafe {
            core::ptr::copy_nonoverlapping(wire.as_ptr(), stage, wire.len());
        }
        host.apply_input(wire.len()).expect("apply_input succeeds");
        assert!(host.encode(320, 200) > 10);
        assert!(!host.commands_ptr().is_null());

        frame_free(h);
        frame_free(0);
    }
}
