//! Exact analytic solution types and profile evaluation for Stoker's (1957)
//! 1D wet-bed dam-break problem.

/// Analytic middle state and characteristic wave speeds for Stoker's wet-bed
/// dam-break problem (`h_l > h_r > 0`, `u_l = u_r = 0`).
#[derive(Debug, Clone, Copy)]
pub struct StokerState {
    /// Depth `h_m` (m) in the flat plateau between rarefaction tail and bore.
    pub h_m: f64,
    /// Horizontal velocity `u_m` (m/s) in the flat plateau.
    pub u_m: f64,
    /// Right-going bore (shock) speed `S` (m/s).
    pub shock_speed: f64,
    /// Left-going rarefaction head speed `-sqrt(g * h_l)` (m/s).
    pub head_speed: f64,
    /// Rarefaction tail speed `u_m - sqrt(g * h_m)` (m/s).
    pub tail_speed: f64,
}

/// Evaluates Stoker's four-region exact depth and velocity profile `(h, u)` at
/// distance `x` from the dam (`x = x_abs - x_dam`) and time `t >= 0`.
pub fn stoker_profile(
    x: f64,
    t: f64,
    h_l: f64,
    h_r: f64,
    g: f64,
    stoker: &StokerState,
) -> (f64, f64) {
    if t <= 0.0 {
        return if x < 0.0 { (h_l, 0.0) } else { (h_r, 0.0) };
    }
    let xi = x / t;
    if xi <= stoker.head_speed {
        (h_l, 0.0)
    } else if xi < stoker.tail_speed {
        let c_l = (g * h_l).sqrt();
        let h = (2.0 * c_l - xi).powi(2) / (9.0 * g);
        let u = (2.0 / 3.0) * (c_l + xi);
        (h, u)
    } else if xi < stoker.shock_speed {
        (stoker.h_m, stoker.u_m)
    } else {
        (h_r, 0.0)
    }
}

/// Analytic Stoker profile helper returns exact values in all four wave regions
/// (reservoir, rarefaction fan, plateau, tailwater) as well as the t = 0 step.
#[test]
fn stoker_profile_covers_all_four_regions_and_initial_step() {
    let stoker = crate::stoker_exact(1.0, 0.1, simbiguity_rivers::GRAVITY);
    let g = simbiguity_rivers::GRAVITY;
    assert_eq!(stoker_profile(-0.1, 0.0, 1.0, 0.1, g, &stoker), (1.0, 0.0));
    assert_eq!(stoker_profile(0.1, 0.0, 1.0, 0.1, g, &stoker), (0.1, 0.0));
    assert_eq!(stoker_profile(-5.0, 1.0, 1.0, 0.1, g, &stoker), (1.0, 0.0));
    let (h_fan, u_fan) = stoker_profile(0.0, 1.0, 1.0, 0.1, g, &stoker);
    assert!((h_fan - 4.0 / 9.0).abs() <= 1e-12);
    assert!((u_fan - (2.0 / 3.0) * g.sqrt()).abs() <= 1e-12);
    let (h_plat, u_plat) = stoker_profile(1.5, 1.0, 1.0, 0.1, g, &stoker);
    assert!((h_plat - stoker.h_m).abs() <= 1e-12);
    assert!((u_plat - stoker.u_m).abs() <= 1e-12);
    assert_eq!(stoker_profile(5.0, 1.0, 1.0, 0.1, g, &stoker), (0.1, 0.0));
}
