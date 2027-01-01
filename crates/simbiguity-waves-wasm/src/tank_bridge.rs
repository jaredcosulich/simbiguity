//! C-ABI WASM exports for 2D ripple tanks: double-slit interference, circular
//! Bessel-mode drums, and closed rectangular resonant tanks.

use std::string::ToString;

use simbiguity_waves::{DoubleSlit, Tank, TankParams};

use crate::measure;
use crate::raster;
use crate::render;
use crate::session::{insert, with_tank, ResonantTank, Session, TankKind, TankSession};
use crate::status::{fail, refuse, ERR_PARAM, OK};

/// Maximum number of probe samples retained for resonant tank spectrum analysis.
const MAX_PROBE_SAMPLES: usize = 4_000;

/// Number of simulation steps between probe samples (`4 × 0.0025 s = 0.01 s`,
/// giving a 50 Hz Nyquist frequency well above the lowest drum/box modes).
const PROBE_STRIDE: u32 = 4;

/// Recompute the cached resonant overtone ratio once at least this many new
/// probe samples have arrived.
const RATIO_REFRESH_SAMPLES: usize = 40;

/// A two-slit ripple tank: wavelength `wavelength` m, slits `separation` m
/// apart, a screen 0.9 m behind them, stepped at Courant number `courant`.
/// A `courant` above √3/2 is refused with the CFL explanation. Returns a
/// handle, or 0.
#[no_mangle]
pub extern "C" fn waves_tank_double_slit(separation: f64, wavelength: f64, courant: f64) -> u32 {
    let setup = DoubleSlit {
        wavelength,
        separation,
        slit_width: wavelength * 0.5,
        screen_distance: 0.9,
        half_height: 0.45,
        cells_per_wavelength: 10.0,
        courant,
    };
    match setup.build() {
        Ok(tank) => insert(Session::Tank(TankSession {
            tank,
            kind: TankKind::DoubleSlit {
                setup,
                settled: false,
            },
            image: raster::Canvas::default(),
        })),
        Err(e) => refuse(e),
    }
}

/// Builds a closed `width × height` tank (`h = 0.005 m`, `c = 1 m/s`), drops
/// an impulse at `(strike_x, strike_y)` with radius `drop_radius`, and
/// registers a [`TankKind::Resonant`] session probed at `(probe_x, probe_y)`.
#[inline(never)]
#[allow(clippy::too_many_arguments)]
fn insert_resonant_tank(
    mut tank: Tank,
    strike_x: f64,
    strike_y: f64,
    drop_radius: f64,
    probe_x: f64,
    probe_y: f64,
    expected_ratio: f64,
    f_low_expected: f64,
    f_high_expected: f64,
) -> u32 {
    if let Err(e) = tank.drop_impulse(strike_x, strike_y, drop_radius, 1.0) {
        return refuse(e);
    }
    let (pi, pj) = match tank.cell_at(probe_x, probe_y) {
        Ok(cell) => cell,
        Err(e) => return refuse(e),
    };
    let probe_idx = pj * tank.nx() + pi;
    let initial = tank.field()[probe_idx];
    let mut samples = std::vec::Vec::with_capacity(1024);
    samples.push(initial);
    insert(Session::Tank(TankSession {
        tank,
        kind: TankKind::Resonant(ResonantTank {
            probe_idx,
            samples,
            sample_stride: PROBE_STRIDE,
            cached_at_samples: 0,
            cached_ratio: None,
            expected_ratio,
            f_low_expected,
            f_high_expected,
        }),
        image: raster::Canvas::default(),
    }))
}

/// A circular drum built out of ripple-tank walls inside a 1.0 × 1.0 m closed
/// tank (`h = 0.005 m`, `c = 1 m/s`), struck with a smooth impulse at
/// `strike_offset · radius` from the centre (`0.48` excites both `(0,1)` and
/// `(1,1)` modes; `0.0` excites only axisymmetric `(0,n)` modes). Returns a
/// handle, or 0 on a refused parameter (such as a CFL violation).
#[no_mangle]
pub extern "C" fn waves_tank_drum(radius: f64, strike_offset: f64, courant: f64) -> u32 {
    if !(strike_offset.is_finite() && (0.0..0.9).contains(&strike_offset)) {
        fail(
            ERR_PARAM,
            "strike offset must be between 0 and 0.9 of the drum radius".to_string(),
        );
        return 0;
    }
    let spacing = 0.005;
    let wave_speed = 1.0;
    let mut tank = match Tank::new(TankParams {
        width: 1.0,
        height: 1.0,
        spacing,
        wave_speed,
        dt: courant * spacing / wave_speed,
        absorbing_width: 0.0,
    }) {
        Ok(t) => t,
        Err(e) => return refuse(e),
    };
    let (cx, cy) = (0.5, 0.5);
    if let Err(e) = tank.add_circular_rim(cx, cy, radius) {
        return refuse(e);
    }
    let drop_radius = (0.25 * radius)
        .min(radius * (1.0 - strike_offset) * 0.85)
        .max(3.0 * spacing);
    let f01 = measure::BESSEL_J01 * wave_speed / (2.0 * core::f64::consts::PI * radius);
    let f11 = measure::BESSEL_J11 * wave_speed / (2.0 * core::f64::consts::PI * radius);
    insert_resonant_tank(
        tank,
        cx + strike_offset * radius,
        cy,
        drop_radius,
        cx + 0.48 * radius,
        cy,
        measure::DRUM_OVERTONE_RATIO,
        f01,
        f11,
    )
}

/// A closed rectangular ripple tank (`width × height` m, `h = 0.005 m`,
/// `c = 1 m/s`) struck off-centre so its lowest standing modes `(1,1)` and
/// `(2,1)` ring together (for `1.0 × 0.8 m`, `f21 / f11 = 1.473`). Returns a
/// handle, or 0 on a refused parameter.
#[no_mangle]
pub extern "C" fn waves_tank_closed_rect(width: f64, height: f64, courant: f64) -> u32 {
    let spacing = 0.005;
    let wave_speed = 1.0;
    let tank = match Tank::new(TankParams {
        width,
        height,
        spacing,
        wave_speed,
        dt: courant * spacing / wave_speed,
        absorbing_width: 0.0,
    }) {
        Ok(t) => t,
        Err(e) => return refuse(e),
    };
    let lx = (tank.nx() - 1) as f64 * spacing;
    let ly = (tank.ny() - 1) as f64 * spacing;
    let f11 = 0.5 * wave_speed * ((1.0 / lx).powi(2) + (1.0 / ly).powi(2)).sqrt();
    let f21 = 0.5 * wave_speed * ((2.0 / lx).powi(2) + (1.0 / ly).powi(2)).sqrt();
    insert_resonant_tank(
        tank,
        0.27 * lx,
        0.37 * ly,
        0.12 * lx.min(ly),
        0.27 * lx,
        0.5 * ly,
        f21 / f11,
        f11,
        f21,
    )
}

/// Steps the tank `steps` times.
#[no_mangle]
pub extern "C" fn waves_tank_advance(h: u32, steps: u32) -> i32 {
    with_tank(h, |t| {
        match &mut t.kind {
            TankKind::DoubleSlit { setup, settled } => {
                let settle = setup.settle_time();
                for _ in 0..steps {
                    t.tank.advance();
                    if !*settled && t.tank.time() >= settle {
                        // From here on the screen shows the steady pattern only.
                        t.tank.reset_intensity();
                        *settled = true;
                    }
                }
            }
            TankKind::Resonant(res) => {
                let stride = u64::from(res.sample_stride.max(1));
                for _ in 0..steps {
                    t.tank.advance();
                    if t.tank.steps() % stride == 0 && res.samples.len() < MAX_PROBE_SAMPLES {
                        res.samples.push(t.tank.field()[res.probe_idx]);
                    }
                }
            }
        }
        OK
    })
}

/// Forgets the averaged intensity (start measuring afresh).
#[no_mangle]
pub extern "C" fn waves_tank_reset_intensity(h: u32) -> i32 {
    with_tank(h, |t| {
        t.tank.reset_intensity();
        OK
    })
}

/// Simulated seconds in the tank.
#[no_mangle]
pub extern "C" fn waves_tank_time(h: u32) -> f64 {
    let mut time = f64::NAN;
    with_tank(h, |t| {
        time = t.tank.time();
        OK
    });
    time
}

/// Seconds for the waves to cross from the source to the screen and settle
/// (or for a resonant drum/box tank to accumulate enough periods for a peak
/// frequency ratio readout).
#[no_mangle]
pub extern "C" fn waves_tank_settle_time(h: u32) -> f64 {
    let mut time = f64::NAN;
    with_tank(h, |t| {
        time = match &t.kind {
            TankKind::DoubleSlit { setup, .. } => setup.settle_time(),
            TankKind::Resonant(res) => measure::RESONANT_MIN_PERIODS / res.f_low_expected,
        };
        OK
    });
    time
}

/// Young's predicted fringe spacing `λL/d` in metres (`NaN` for non-slit tanks).
#[no_mangle]
pub extern "C" fn waves_tank_predicted_spacing(h: u32) -> f64 {
    let mut s = f64::NAN;
    with_tank(h, |t| {
        if let TankKind::DoubleSlit { setup, .. } = &t.kind {
            s = setup.predicted_spacing();
        }
        OK
    });
    s
}

/// The fringe spacing measured on the screen, in metres. NaN until the
/// pattern has settled and been averaged for two periods, or if fewer than
/// three bright fringes are on the screen.
#[no_mangle]
pub extern "C" fn waves_tank_measured_spacing(h: u32) -> f64 {
    let mut s = f64::NAN;
    with_tank(h, |t| {
        if let TankKind::DoubleSlit { setup, settled } = &t.kind {
            if let Some(m) = measure::measured_spacing(&t.tank, setup, *settled) {
                s = m;
            }
        }
        OK
    });
    s
}

/// Expected textbook overtone ratio (`f11 / f01 = 1.59334` for a circular drum,
/// `f21 / f11` for a rectangular closed tank; `NaN` for a double-slit tank).
#[no_mangle]
pub extern "C" fn waves_tank_predicted_overtone_ratio(h: u32) -> f64 {
    let mut ratio = f64::NAN;
    with_tank(h, |t| {
        if let TankKind::Resonant(res) = &t.kind {
            ratio = res.expected_ratio;
        }
        OK
    });
    ratio
}

/// Measured overtone ratio from the resonant tank's probe spectrum (`NaN`
/// until enough periods have elapsed or if the overtone is unexcited, e.g. a
/// circular drum struck dead centre).
#[no_mangle]
pub extern "C" fn waves_tank_measured_overtone_ratio(h: u32) -> f64 {
    let mut ratio = f64::NAN;
    with_tank(h, |t| {
        if let TankKind::Resonant(res) = &mut t.kind {
            let n = res.samples.len();
            if n >= res.cached_at_samples + RATIO_REFRESH_SAMPLES {
                let dt_sample = t.tank.params().dt * f64::from(res.sample_stride.max(1));
                res.cached_ratio = measure::measured_overtone_ratio(
                    &res.samples,
                    dt_sample,
                    res.f_low_expected,
                    res.f_high_expected,
                );
                res.cached_at_samples = n;
            }
            if let Some(r) = res.cached_ratio {
                ratio = r;
            }
        }
        OK
    });
    ratio
}

/// Draws the open water of the tank (one pixel per cell, crests light,
/// troughs dark, walls grey; the absorbing sponge round the edge is left
/// out) with the screen's averaged brightness as a strip on the right for
/// double-slit tanks. Returns the byte length at `waves_image_ptr`; size from
/// `waves_image_width/height`.
#[no_mangle]
pub extern "C" fn waves_render_tank(h: u32) -> i32 {
    with_tank(h, |t| {
        match &t.kind {
            TankKind::DoubleSlit { setup, .. } => render::draw_tank(&mut t.image, &t.tank, setup),
            TankKind::Resonant(_) => render::draw_closed_tank(&mut t.image, &t.tank),
        }
        t.image.pixels.len() as i32
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::status::{last_error, ERR_HANDLE};
    use crate::{waves_free, waves_image_height, waves_image_ptr, waves_image_width};

    /// Circular drum bridge: predicts `j11/j01 = 1.59334`, renders a 201×201
    /// circular rim image, measures `f11/f01` near 1.593 when struck
    /// off-centre, reports `NaN` when struck dead centre, and rejects invalid
    /// parameters.
    #[test]
    fn circular_drum_bridge_predicts_renders_and_measures_ratio() {
        assert_eq!(waves_tank_drum(0.45, -0.1, 0.5), 0);
        assert!(last_error().contains("strike offset"));
        assert_eq!(waves_tank_drum(0.45, 0.48, 1.0), 0);
        assert!(last_error().contains("time step too large"));
        assert_eq!(waves_tank_drum(0.6, 0.48, 0.5), 0);

        let drum = waves_tank_drum(0.45, 0.48, 0.5);
        assert_ne!(drum, 0, "{}", last_error());
        assert!(
            (waves_tank_predicted_overtone_ratio(drum) - measure::DRUM_OVERTONE_RATIO).abs() < 1e-9
        );
        assert!(waves_tank_predicted_spacing(drum).is_nan());
        assert!(waves_tank_measured_spacing(drum).is_nan());
        assert!(waves_tank_settle_time(drum) > 8.0);
        assert!(waves_tank_measured_overtone_ratio(drum).is_nan());

        let bytes = waves_render_tank(drum);
        assert_eq!(
            (waves_image_width(drum), waves_image_height(drum)),
            (201, 201)
        );
        assert_eq!(bytes as usize, 201 * 201 * 4);
        // SAFETY: image buffer lives in session until next render/free.
        let pixels = unsafe { core::slice::from_raw_parts(waves_image_ptr(drum), bytes as usize) };
        assert!(pixels.chunks_exact(4).any(|p| p[..3] == render::WALL[..]));

        // Step past settle time (~12.5 s = 5,000 steps at dt = 0.0025 s).
        assert_eq!(waves_tank_advance(drum, 5_000), OK);
        let measured = waves_tank_measured_overtone_ratio(drum);
        assert!(
            (measured - measure::DRUM_OVERTONE_RATIO).abs() / measure::DRUM_OVERTONE_RATIO < 0.02,
            "measured drum ratio {measured:.4} vs {:.4}",
            measure::DRUM_OVERTONE_RATIO
        );
        assert_eq!(waves_tank_reset_intensity(drum), OK);
        assert_eq!(waves_free(drum), OK);

        // Dead-centre strike excites only axisymmetric modes, so f11/f01 stays NaN.
        let centre = waves_tank_drum(0.45, 0.0, 0.5);
        assert_ne!(centre, 0, "{}", last_error());
        assert_eq!(waves_tank_advance(centre, 5_000), OK);
        assert!(waves_tank_measured_overtone_ratio(centre).is_nan());
        assert_eq!(waves_free(centre), OK);
    }

    /// Closed rectangular tank bridge: predicts `f21/f11 = 1.4733` for a
    /// `1.0 × 0.8 m` tank, measures that ratio after settling, and rejects
    /// CFL violations and bad handles.
    #[test]
    fn closed_rect_bridge_predicts_and_measures_overtone_ratio() {
        assert_eq!(waves_tank_closed_rect(1.0, 0.8, 1.0), 0);
        assert!(last_error().contains("time step too large"));

        let rect = waves_tank_closed_rect(1.0, 0.8, 0.5);
        assert_ne!(rect, 0, "{}", last_error());
        let expected = waves_tank_predicted_overtone_ratio(rect);
        assert!((expected - 1.47334).abs() < 1e-4, "expected {expected}");
        assert_eq!(waves_tank_advance(rect, 5_000), OK);
        let measured = waves_tank_measured_overtone_ratio(rect);
        assert!(
            (measured - expected).abs() / expected < 0.02,
            "measured rect ratio {measured:.4} vs {expected:.4}"
        );
        assert_eq!(waves_free(rect), OK);

        assert!(waves_tank_predicted_overtone_ratio(999).is_nan());
        assert!(waves_tank_measured_overtone_ratio(999).is_nan());
        assert_eq!(waves_tank_reset_intensity(999), ERR_HANDLE);
    }
}
