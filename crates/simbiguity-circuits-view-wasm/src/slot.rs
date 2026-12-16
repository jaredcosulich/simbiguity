//! The handle table: every live 3D view, by the `u32` handle JS holds.

use std::cell::RefCell;
use std::vec::Vec;

use simbiguity_circuits_view::CircuitView;

use super::readouts::READOUT_COUNT;
use crate::status::{fail, ERR_HANDLE, ERR_INDEX, OK};

/// One view and the readouts buffer JS reads it through. A puzzle or
/// sandbox board keeps its editing session beside the view it draws.
pub(crate) struct Slot {
    pub(crate) view: CircuitView,
    pub(crate) readouts: [f64; READOUT_COUNT],
    pub(crate) puzzle: Option<simbiguity_circuits_puzzle::PuzzleSession>,
    pub(crate) sandbox: Option<simbiguity_circuits_puzzle::SandboxSession>,
}

thread_local! {
    static TABLE: RefCell<Vec<Option<Slot>>> = const { RefCell::new(Vec::new()) };
}

fn fmt_u32(prefix: &str, mut n: u32) -> std::string::String {
    let mut out = std::string::String::from(prefix);
    if n == 0 {
        out.push('0');
        return out;
    }
    let mut buf = [0u8; 10];
    let mut i = buf.len();
    while n > 0 {
        i -= 1;
        buf[i] = b'0' + (n % 10) as u8;
        n /= 10;
    }
    for &b in &buf[i..] {
        out.push(b as char);
    }
    out
}

fn no_view(h: u32) -> i32 {
    fail(ERR_HANDLE, fmt_u32("no 3D view with handle ", h))
}

/// Stores a new view; returns its handle (never `0`).
pub(crate) fn insert(view: CircuitView) -> u32 {
    TABLE.with(|t| {
        let mut t = t.borrow_mut();
        t.push(Some(Slot {
            view,
            readouts: [0.0; READOUT_COUNT],
            puzzle: None,
            sandbox: None,
        }));
        t.len() as u32
    })
}

/// Drops the view behind `h`; [`ERR_HANDLE`] if there is none.
pub(crate) fn remove(h: u32) -> i32 {
    TABLE.with(|t| {
        let mut t = t.borrow_mut();
        match (h as usize).checked_sub(1).and_then(|i| t.get_mut(i)) {
            Some(slot @ Some(_)) => {
                *slot = None;
                OK
            }
            _ => no_view(h),
        }
    })
}

/// Runs `f` on the view behind `h`; [`ERR_HANDLE`] if there is none.
pub(crate) fn with_view(h: u32, f: impl FnOnce(&mut Slot) -> i32) -> i32 {
    TABLE.with(|t| {
        let mut t = t.borrow_mut();
        match (h as usize)
            .checked_sub(1)
            .and_then(|i| t.get_mut(i))
            .and_then(Option::as_mut)
        {
            Some(slot) => f(slot),
            None => no_view(h),
        }
    })
}

/// Runs `f` on mesh `i` of view `h`; [`ERR_INDEX`] for a mesh that does not exist.
pub(crate) fn with_mesh(h: u32, i: u32, f: impl FnOnce(&simbiguity_render::Mesh) -> i32) -> i32 {
    with_view(h, |s| match s.view.scene().meshes.get(i as usize) {
        Some(m) => f(m),
        None => fail(ERR_INDEX, fmt_u32("no mesh ", i)),
    })
}

/// Canonical 64-bit FNV-1a fingerprint of live 3D circuit view handle `h`, or
/// `0` if `h` is not a live handle.
pub(crate) fn fingerprint(h: u32) -> u64 {
    TABLE.with(|t| {
        let t = t.borrow();
        let Some(slot) = (h as usize)
            .checked_sub(1)
            .and_then(|i| t.get(i))
            .and_then(Option::as_ref)
        else {
            return 0;
        };
        let mut fp = simbiguity_core::Fingerprint::new();
        let readouts =
            crate::pack_readouts(&slot.view.readouts(), &slot.view.camera, slot.view.time());
        fp.f64s(&readouts)
            .usize(slot.view.circuit().parts().len())
            .usize(slot.view.commands().len());
        for &w in slot.view.commands() {
            fp.u32(w);
        }
        fp.finish()
    })
}
