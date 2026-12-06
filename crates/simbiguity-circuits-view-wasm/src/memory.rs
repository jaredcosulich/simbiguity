//! Borrowing linear memory from JavaScript.
//!
//! JS cannot hand Rust a string or an array directly; it can only write
//! bytes into this module's linear memory. So it asks for a buffer with
//! [`sb_malloc`], fills it (a packed board layout, a level id, a share
//! code), passes the address to an export, and gives it back with
//! [`sb_free`]. Every bridge has its own pair because every `.wasm` has its
//! own memory.

/// Allocates `size` bytes in linear memory for JS to fill (a packed board
/// layout, a level id, a share code); release them with [`sb_free`] and
/// the same `size`.
#[no_mangle]
pub extern "C" fn sb_malloc(size: u32) -> *mut u8 {
    let mut vec: std::vec::Vec<u8> = std::vec::Vec::with_capacity(size as usize);
    let ptr = vec.as_mut_ptr();
    core::mem::forget(vec);
    ptr
}

/// Releases a buffer from [`sb_malloc`].
///
/// # Safety
/// `ptr` must come from `sb_malloc(size)` with this exact `size`, and must
/// not have been freed already.
#[no_mangle]
pub unsafe extern "C" fn sb_free(ptr: *mut u8, size: u32) {
    if ptr.is_null() {
        return;
    }
    // SAFETY: the caller guarantees `ptr` came from `sb_malloc(size)`, whose
    // Vec had capacity `size` and no initialised bytes to drop.
    drop(unsafe { std::vec::Vec::from_raw_parts(ptr, 0, size as usize) });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A buffer JS borrows can be written end to end and handed back: what
    /// the page writes is what Rust reads, and freeing it is safe.
    #[test]
    fn a_borrowed_buffer_holds_what_js_writes() {
        let ptr = sb_malloc(4);
        assert!(!ptr.is_null());
        // SAFETY: `ptr` has room for 4 bytes from `sb_malloc(4)`.
        let bytes = unsafe {
            core::ptr::copy_nonoverlapping(b"wire".as_ptr(), ptr, 4);
            core::slice::from_raw_parts(ptr, 4).to_vec()
        };
        assert_eq!(bytes, b"wire");
        // SAFETY: same pointer and size as the allocation above.
        unsafe { sb_free(ptr, 4) };
    }

    /// Freeing a null pointer is a no-op, so a JS cleanup path that never
    /// allocated cannot crash the module: memory still hands out buffers
    /// afterwards.
    #[test]
    fn freeing_null_does_nothing() {
        // SAFETY: null is explicitly allowed and ignored.
        unsafe { sb_free(core::ptr::null_mut(), 16) };
        let ptr = sb_malloc(8);
        assert!(!ptr.is_null());
        // SAFETY: same pointer and size as the allocation above.
        unsafe { sb_free(ptr, 8) };
    }
}
