//! `extern "C"` WASM bridge exports for 3D free-surface liquid scenes
//! ([`crate::surface_view::LiquidSurfaceView`], emitting
//! [`simbiguity_render::Command::ReplaceMesh`]).

use std::boxed::Box;
use std::string::ToString;

use crate::status::{fail, ERR_HANDLE, ERR_PARAM, OK};
use crate::surface_view::LiquidSurfaceView;
use crate::{
    fluid_error_message, insert, parse_pool_kind, parse_preconditioner_or_fail, with_slot, Session,
};

fn with_surface(h: u32, f: impl FnOnce(&mut LiquidSurfaceView) -> i32) -> i32 {
    with_slot(h, |s| match &mut s.session {
        Session::Surface(v) => f(v),
        _ => fail(ERR_HANDLE, "that handle is not a 3D surface".to_string()),
    })
}

/// Builds a 3D free-surface liquid scene `kind`: 0 a tap filling a basin,
/// 1 a tank emptying through a hole, 2 a pebble dropped into a still pond.
/// Returns a handle, or 0.
#[no_mangle]
pub extern "C" fn fluids_surface_new(kind: u32) -> u32 {
    let Some(kind) = parse_pool_kind(kind) else {
        return 0;
    };
    match LiquidSurfaceView::new(kind) {
        Ok(v) => insert(Session::Surface(Box::new(v))),
        Err(e) => {
            fail(ERR_PARAM, fluid_error_message(e));
            0
        }
    }
}

/// Builds a 3D free-surface liquid scene `kind` with surface mesh sampling
/// `scale` (`1` = standard, `2` = fine) and pressure preconditioner `precon`
/// (`0` = Multigrid, `1` = MIC(0)). Returns a handle, or 0.
#[no_mangle]
pub extern "C" fn fluids_surface_new_scaled(kind: u32, scale: u32, precon: u32) -> u32 {
    let Some(kind) = parse_pool_kind(kind) else {
        return 0;
    };
    let Some(preconditioner) = parse_preconditioner_or_fail(precon) else {
        return 0;
    };
    match LiquidSurfaceView::new_with(kind, scale as usize, preconditioner) {
        Ok(v) => insert(Session::Surface(Box::new(v))),
        Err(e) => {
            fail(ERR_PARAM, fluid_error_message(e));
            0
        }
    }
}

/// Cells of the 3D liquid surface grid along `axis` (0 x, 1 y, 2 z).
#[no_mangle]
pub extern "C" fn fluids_surface_dim(h: u32, axis: u32) -> i32 {
    with_surface(h, |v| match v.grid_dims().get(axis as usize) {
        Some(n) => *n as i32,
        None => fail(ERR_PARAM, "axis is 0, 1 or 2".to_string()),
    })
}

/// Encodes one 3D frame of the liquid surface at `width × height` (emitting
/// `Command::ReplaceMesh` for the water mesh); returns its word count.
#[no_mangle]
pub extern "C" fn fluids_surface_encode(h: u32, width: u32, height: u32) -> i32 {
    with_surface(h, |v| v.encode(width, height).len() as i32)
}

/// Where the last 3D liquid surface frame's command words are.
#[no_mangle]
pub extern "C" fn fluids_surface_commands_ptr(h: u32) -> *const u32 {
    let mut ptr = core::ptr::null();
    with_surface(h, |v| {
        ptr = v.encode_words().as_ptr();
        OK
    });
    ptr
}

/// Turns the 3D liquid surface camera by degrees of yaw and pitch.
#[no_mangle]
pub extern "C" fn fluids_surface_orbit(h: u32, d_yaw_deg: f64, d_pitch_deg: f64) -> i32 {
    with_surface(h, |v| {
        v.camera
            .orbit(d_yaw_deg.to_radians(), d_pitch_deg.to_radians());
        OK
    })
}

/// Moves the 3D liquid surface camera in (`factor` < 1) or out.
#[no_mangle]
pub extern "C" fn fluids_surface_zoom(h: u32, factor: f64) -> i32 {
    with_surface(h, |v| {
        v.camera.zoom(factor);
        OK
    })
}

/// Drops a pebble into the 3D liquid surface at fractions `(fx, fz)`.
#[no_mangle]
pub extern "C" fn fluids_surface_drop(h: u32, fx: f64, fz: f64) -> i32 {
    if !fx.is_finite() || !fz.is_finite() {
        return fail(ERR_PARAM, "drop position must be finite".to_string());
    }
    with_surface(h, |v| {
        v.drop_pebble(fx, fz);
        OK
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        fluids_advance, fluids_dt, fluids_fingerprint, fluids_free, fluids_last_iterations,
        fluids_mesh_count, fluids_readouts, fluids_tank_new, READOUT_COUNT,
    };

    /// `fluids_surface_*` exports create, step, encode `ReplaceMesh`, orbit,
    /// zoom, drop pebbles, report readouts/fingerprints, and refuse invalid
    /// handles or out-of-range arguments.
    #[test]
    fn surface_exports_round_trip_and_validate_arguments() {
        assert_eq!(fluids_surface_new(9), 0);
        assert_eq!(fluids_surface_new_scaled(0, 3, 0), 0);
        assert_eq!(fluids_surface_new_scaled(0, 1, 9), 0);

        let h = fluids_surface_new_scaled(2, 1, 0);
        assert!(h > 0);
        assert!(fluids_dt(h) > 0.0);
        assert_eq!(fluids_surface_dim(h, 0), 12);
        assert_eq!(fluids_surface_dim(h, 1), 10);
        assert_eq!(fluids_surface_dim(h, 2), 12);
        assert_eq!(fluids_surface_dim(h, 3), ERR_PARAM);
        assert!(fluids_mesh_count(h) >= 6);

        let fp0 = fluids_fingerprint(h);
        assert_ne!(fp0, 0);
        assert_eq!(fluids_surface_orbit(h, 10.0, -5.0), OK);
        assert_eq!(fluids_surface_zoom(h, 0.9), OK);
        assert_eq!(fluids_surface_drop(h, 0.35, 0.65), OK);
        assert_eq!(fluids_surface_drop(h, f64::NAN, 0.5), ERR_PARAM);
        assert_eq!(fluids_advance(h, 2), OK);
        assert_ne!(fluids_fingerprint(h), fp0);
        assert_eq!(fluids_readouts(h), READOUT_COUNT as i32);
        assert!(fluids_last_iterations(h) >= 0);

        let words = fluids_surface_encode(h, 160, 120);
        assert!(words > 0);
        assert!(!fluids_surface_commands_ptr(h).is_null());

        let tank = fluids_tank_new();
        assert_eq!(fluids_surface_encode(tank, 160, 120), ERR_HANDLE);
        assert_eq!(fluids_free(tank), OK);
        assert_eq!(fluids_free(h), OK);
        assert!(fluids_surface_commands_ptr(h).is_null());
    }
}
