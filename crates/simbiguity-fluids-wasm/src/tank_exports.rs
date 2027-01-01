//! `extern "C"` WASM bridge exports for 2D tanks
//! ([`crate::tank::TankView`], both the stir tank and the cylinder-wake preset).

use std::boxed::Box;
use std::string::ToString;

use crate::status::{fail, ERR_HANDLE, ERR_PARAM, OK};
use crate::tank::TankView;
use crate::{fluid_error_message, insert, parse_preconditioner_or_fail, with_tank, Session};

/// A 2D tank of water with dye in it. Returns a handle, or 0.
#[no_mangle]
pub extern "C" fn fluids_tank_new() -> u32 {
    match TankView::new() {
        Ok(t) => insert(Session::Tank(Box::new(t))),
        Err(e) => {
            fail(ERR_PARAM, fluid_error_message(e));
            0
        }
    }
}

/// A 2D tank scaled by `scale` (`1` or `2`) with preconditioner `precon`
/// (`0` = Multigrid, `1` = MIC(0)). Returns a handle, or 0.
#[no_mangle]
pub extern "C" fn fluids_tank_new_scaled(scale: u32, precon: u32) -> u32 {
    let Some(preconditioner) = parse_preconditioner_or_fail(precon) else {
        return 0;
    };
    match TankView::new_with(scale as usize, preconditioner) {
        Ok(t) => insert(Session::Tank(Box::new(t))),
        Err(e) => {
            fail(ERR_PARAM, fluid_error_message(e));
            0
        }
    }
}

/// Builds a 2D cylinder-wake tank at Reynolds number `re` (`40..=150`),
/// scaled by `scale` (`1` or `2`), with preconditioner `precon`
/// (`0` = Multigrid, `1` = MIC(0)). Returns a handle, or 0.
#[no_mangle]
pub extern "C" fn fluids_tank_new_cylinder(re: f64, scale: u32, precon: u32) -> u32 {
    let Some(preconditioner) = parse_preconditioner_or_fail(precon) else {
        return 0;
    };
    match TankView::cylinder_wake(re, scale as usize, preconditioner) {
        Ok(t) => insert(Session::Tank(Box::new(t))),
        Err(e) => {
            fail(ERR_PARAM, fluid_error_message(e));
            0
        }
    }
}

/// Updates the Reynolds number (`40..=150`) of a cylinder-wake tank in place.
#[no_mangle]
pub extern "C" fn fluids_tank_set_reynolds(h: u32, re: f64) -> i32 {
    with_tank(h, |t| match t.set_reynolds(re) {
        Ok(()) => OK,
        Err(e) => fail(ERR_PARAM, fluid_error_message(e)),
    })
}

/// Live measured Strouhal number of a cylinder-wake tank (`0.0` while steady
/// or settling, negative on a bad handle).
#[no_mangle]
pub extern "C" fn fluids_tank_strouhal(h: u32) -> f64 {
    let mut val = f64::from(ERR_HANDLE);
    with_tank(h, |t| {
        val = t.measured_strouhal();
        OK
    });
    val
}

/// Williamson (1996) reference Strouhal number at a cylinder-wake tank's
/// current Reynolds number (`0.0` below `Re = 47` or on a plain stir tank,
/// negative on a bad handle).
#[no_mangle]
pub extern "C" fn fluids_tank_williamson_strouhal(h: u32) -> f64 {
    let mut val = f64::from(ERR_HANDLE);
    with_tank(h, |t| {
        val = t.williamson_strouhal();
        OK
    });
    val
}

/// Stirs the tank at `(fx, fy)` (fractions of the picture, y down) with a
/// drag of `(vx, vy)` picture-widths per second, dropping `dye` there.
#[no_mangle]
pub extern "C" fn fluids_tank_stir(h: u32, fx: f64, fy: f64, vx: f64, vy: f64, dye: f64) -> i32 {
    if ![fx, fy, vx, vy, dye].iter().all(|v| v.is_finite()) {
        return fail(ERR_PARAM, "stir needs finite numbers".to_string());
    }
    with_tank(h, |t| {
        t.stir(fx.clamp(0.0, 1.0), fy.clamp(0.0, 1.0), vx, vy, dye.max(0.0));
        OK
    })
}

/// Sets the tank turning like a whirlpool at `speed` m/s.
#[no_mangle]
pub extern "C" fn fluids_tank_swirl(h: u32, speed: f64) -> i32 {
    if !(speed.is_finite() && speed.abs() <= 2.0) {
        return fail(ERR_PARAM, "swirl speed must be within ±2 m/s".to_string());
    }
    with_tank(h, |t| {
        t.swirl(speed);
        OK
    })
}

/// Draws the tank's dye into its RGBA image.
#[no_mangle]
pub extern "C" fn fluids_tank_render(h: u32) -> i32 {
    with_tank(h, |t| {
        t.render();
        OK
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        fluids_advance, fluids_dt, fluids_free, fluids_image_height, fluids_image_ptr,
        fluids_image_width, fluids_readouts, READOUT_COUNT,
    };

    /// Cylinder-wake WASM exports construct, advance, render, adjust Reynolds
    /// number, expose Strouhal readouts, and reject invalid parameters/handles.
    #[test]
    fn cylinder_tank_exports_round_trip_and_validate_arguments() {
        assert_eq!(fluids_tank_new_cylinder(20.0, 1, 0), 0);
        assert_eq!(fluids_tank_new_cylinder(100.0, 3, 0), 0);
        assert_eq!(fluids_tank_new_cylinder(100.0, 1, 9), 0);

        let h = fluids_tank_new_cylinder(100.0, 1, 0);
        assert!(h > 0);
        assert!(fluids_dt(h) > 0.0);
        assert_eq!(fluids_tank_strouhal(h), 0.0);
        assert!((fluids_tank_williamson_strouhal(h) - 0.164335).abs() < 1e-5);
        assert_eq!(fluids_advance(h, 2), OK);
        assert_eq!(fluids_readouts(h), READOUT_COUNT as i32);
        assert_eq!(fluids_tank_render(h), OK);
        assert_eq!(fluids_image_width(h), 600);
        assert_eq!(fluids_image_height(h), 400);
        assert!(!fluids_image_ptr(h).is_null());

        assert_eq!(fluids_tank_set_reynolds(h, 40.0), OK);
        assert_eq!(fluids_tank_williamson_strouhal(h), 0.0);
        assert_eq!(fluids_tank_set_reynolds(h, 150.0), OK);
        assert!((fluids_tank_williamson_strouhal(h) - 0.1834233).abs() < 1e-5);
        assert_eq!(fluids_tank_set_reynolds(h, 5.0), ERR_PARAM);

        assert_eq!(fluids_free(h), OK);
        assert!(fluids_tank_strouhal(h) < 0.0);
        assert!(fluids_tank_williamson_strouhal(h) < 0.0);
        assert_eq!(fluids_tank_set_reynolds(h, 100.0), ERR_HANDLE);
    }
}
