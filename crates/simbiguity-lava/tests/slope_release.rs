//! Inclined-slope finite-release acceptance tests for `simbiguity-lava`:
//! Huppert (1982b) long-time similarity solution for a fixed volume `A` per
//! unit width of Newtonian lava running down a plane at angle `α`.

use std::sync::OnceLock;

use simbiguity_core::{Seconds, Simulation};
use simbiguity_lava::{LavaFlow, LavaKind, LavaParams, GRAVITY};

const RHO_BASALT: f64 = 2600.0;
const MU_BASALT: f64 = 1000.0;
const AREA_M2: f64 = 20.0;
const SLOPE_DEG: f64 = 10.0;
const T0_S: f64 = 100.0;
const T1_S: f64 = 1000.0;
const T2_S: f64 = 4000.0;
const WET_THRESHOLD_M: f64 = 1.0e-3;

#[derive(Debug, Clone, Copy)]
struct SlopeCase {
    area: f64,
    rho: f64,
    mu: f64,
    sin_a: f64,
}

impl SlopeCase {
    fn basalt_10_deg() -> Self {
        Self {
            area: AREA_M2,
            rho: RHO_BASALT,
            mu: MU_BASALT,
            sin_a: SLOPE_DEG.to_radians().sin(),
        }
    }

    /// Huppert (1982b) front position `x_N(t) = (9 A² ρ g sin(α) t / (4 μ))^(1/3)`
    /// for a finite two-dimensional viscous release on an inclined plane.
    fn front(&self, t: f64) -> f64 {
        (9.0 * self.area * self.area * self.rho * GRAVITY * self.sin_a * t / (4.0 * self.mu)).cbrt()
    }

    /// Huppert (1982b) similarity thickness `h(x, t) = √(μ x / (ρ g sin(α) t))`
    /// for `0 <= x <= x_N(t)`, and zero beyond the front.
    fn thickness(&self, x: f64, t: f64) -> f64 {
        let x_n = self.front(t);
        if x < 0.0 || x > x_n {
            0.0
        } else {
            (self.mu * x / (self.rho * GRAVITY * self.sin_a * t)).sqrt()
        }
    }
}

/// Builds an `nx × nz` heightfield sloping uniformly down along `+x` at `slope_deg`.
fn build_inclined_bed(nx: usize, nz: usize, dx: f64, slope_deg: f64) -> Vec<f64> {
    let tan_a = slope_deg.to_radians().tan();
    let mut bed = vec![0.0; nx * nz];
    for iz in 0..nz {
        for ix in 0..nx {
            bed[iz * nx + ix] = (nx - 1 - ix) as f64 * dx * tan_a;
        }
    }
    bed
}

/// Projects Huppert's 1D slope similarity profile at `t0` onto an `nx × nz`
/// strip using 4-point sub-cell quadrature along `x`, scaled to exact area
/// `case.area` per unit width.
fn build_slope_sheet(nx: usize, nz: usize, dx: f64, t0: f64, case: SlopeCase) -> Vec<f64> {
    let mut profile = vec![0.0; nx];
    let mut area_raw = 0.0;
    for (ix, cell_h) in profile.iter_mut().enumerate() {
        let mut sum = 0.0;
        for sx in 0..4 {
            let wx = (ix as f64 + (sx as f64 + 0.5) * 0.25) * dx;
            sum += case.thickness(wx, t0);
        }
        let h = sum * 0.25;
        *cell_h = h;
        area_raw += h * dx;
    }
    let scale = case.area / area_raw;
    for h in &mut profile {
        *h *= scale;
    }
    let mut sheet = vec![0.0; nx * nz];
    for iz in 0..nz {
        sheet[iz * nx..(iz + 1) * nx].copy_from_slice(&profile);
    }
    sheet
}

/// Advances `flow` until `flow.state().time()` reaches `target_time`, handling
/// per-call substep chunking transparently.
fn step_to_time(flow: &mut LavaFlow, target_time: f64) {
    while flow.state().time() + 1.0e-9 < target_time {
        let rem = target_time - flow.state().time();
        flow.step(Seconds(rem));
    }
}

/// Downslope face coordinate `(ix + 1) * dx` of the farthest cell in `row`
/// with thickness `>= min_thickness`.
fn front_position(flow: &LavaFlow, row: usize, min_thickness: f64) -> f64 {
    let st = flow.state();
    let nx = st.width();
    let dx = st.cell_size();
    let thick = &st.thickness()[row * nx..(row + 1) * nx];
    thick
        .iter()
        .rposition(|&h| h >= min_thickness)
        .map_or(0.0, |ix| (ix + 1) as f64 * dx)
}

#[derive(Debug, Clone, Copy)]
struct SlopeRun {
    front_1000: f64,
    front_4000: f64,
    h_mid_1000: f64,
    volume_ratio_1000: f64,
    volume_ratio_4000: f64,
}

fn run_slope_release() -> SlopeRun {
    let (nx, nz, dx) = (300, 4, 1.0);
    let case = SlopeCase::basalt_10_deg();
    let bed = build_inclined_bed(nx, nz, dx, SLOPE_DEG);

    let params = LavaParams::isothermal(case.rho, case.mu, 0.0);
    let mut flow =
        LavaFlow::new(nx, nz, &bed, dx, LavaKind::Custom(params)).expect("inclined strip builds");
    let sheet = build_slope_sheet(nx, nz, dx, T0_S, case);
    flow.set_initial_sheet(&sheet, 1440.0)
        .expect("similarity sheet sets");

    let mid_z = nz / 2;
    let init_vol = flow.state().initial_volume_m3();

    step_to_time(&mut flow, T1_S - T0_S);
    let front_1000 = front_position(&flow, mid_z, WET_THRESHOLD_M);
    let x_mid_1000 = 0.5 * case.front(T1_S);
    let ix_mid = (x_mid_1000 / dx).floor() as usize;
    let h_mid_1000 = flow.state().thickness()[mid_z * nx + ix_mid];
    let volume_ratio_1000 = flow.state().stored_volume_m3() / init_vol;

    step_to_time(&mut flow, T2_S - T0_S);
    let front_4000 = front_position(&flow, mid_z, WET_THRESHOLD_M);
    let volume_ratio_4000 = flow.state().stored_volume_m3() / init_vol;

    SlopeRun {
        front_1000,
        front_4000,
        h_mid_1000,
        volume_ratio_1000,
        volume_ratio_4000,
    }
}

fn shared_slope_release() -> &'static SlopeRun {
    static RUN: OnceLock<SlopeRun> = OnceLock::new();
    RUN.get_or_init(run_slope_release)
}

/// A 20 m² isothermal basalt release on a 10° slope reaches Huppert's (1982b)
/// exact front position `x_N(1000 s) = (9 A² ρ g sin α t / (4 μ))^(1/3) = 158.557 m`
/// within ±2%.
#[test]
fn released_lava_front_on_a_ten_degree_slope_reaches_huppert_x_n_at_1000_s() {
    let run = shared_slope_release();
    let case = SlopeCase::basalt_10_deg();
    let analytic = case.front(T1_S);
    let expected = 158.557;
    assert!(
        (analytic - expected).abs() < 1.0e-3,
        "analytic x_N(1000 s) = {analytic:.6} m drifted from {expected}"
    );
    let rel_err = (run.front_1000 - expected).abs() / expected;
    assert!(
        rel_err <= 0.02,
        "front at 1000 s = {:.3} m, expected {expected:.3} m ± 2% (rel err {:.4})",
        run.front_1000,
        rel_err
    );
}

/// The same 20 m² basalt release reaches Huppert's (1982b) front position
/// `x_N(4000 s) = 251.693 m` within ±2%.
#[test]
fn released_lava_front_reaches_huppert_x_n_at_4000_s() {
    let run = shared_slope_release();
    let case = SlopeCase::basalt_10_deg();
    let analytic = case.front(T2_S);
    let expected = 251.693;
    assert!(
        (analytic - expected).abs() < 1.0e-3,
        "analytic x_N(4000 s) = {analytic:.6} m drifted from {expected}"
    );
    let rel_err = (run.front_4000 - expected).abs() / expected;
    assert!(
        rel_err <= 0.02,
        "front at 4000 s = {:.3} m, expected {expected:.3} m ± 2% (rel err {:.4})",
        run.front_4000,
        rel_err
    );
}

/// Quadrupling time from 1000 s to 4000 s advances the front by `4^(1/3) = 1.587401`
/// within ±1%.
#[test]
fn released_lava_front_grows_as_the_cube_root_of_time() {
    let run = shared_slope_release();
    let ratio = run.front_4000 / run.front_1000;
    let analytic = (T2_S / T1_S).cbrt();
    let expected = 1.587401;
    assert!(
        (analytic - expected).abs() < 1.0e-6,
        "analytic 4^(1/3) = {analytic:.7} drifted from {expected}"
    );
    let rel_err = (ratio - expected).abs() / expected;
    assert!(
        rel_err <= 0.01,
        "front ratio x_N(4000)/x_N(1000) = {ratio:.6}, expected {expected:.6} ± 1% (rel err {:.4})",
        rel_err
    );
}

/// Mid-current thickness at `x = x_N(1000 s) / 2` matches Huppert's (1982b)
/// `√(μ x / (ρ g sin α t)) = 0.133789 m` within ±2%.
#[test]
fn released_lava_mid_current_thickness_matches_root_x_over_t() {
    let run = shared_slope_release();
    let case = SlopeCase::basalt_10_deg();
    let x_mid = 0.5 * case.front(T1_S);
    let analytic = case.thickness(x_mid, T1_S);
    let expected = 0.133789;
    assert!(
        (analytic - expected).abs() < 1.0e-6,
        "analytic h(x_N/2, 1000 s) = {analytic:.7} m drifted from {expected}"
    );
    let rel_err = (run.h_mid_1000 - expected).abs() / expected;
    assert!(
        rel_err <= 0.02,
        "mid-current thickness at 1000 s = {:.6} m, expected {expected:.6} m ± 2% (rel err {:.4})",
        run.h_mid_1000,
        rel_err
    );
}

/// The closed inclined strip strictly conserves total lava volume (`stored / initial = 1 ± 1e-9`).
#[test]
fn released_lava_keeps_its_volume() {
    let run = shared_slope_release();
    assert!(
        (run.volume_ratio_1000 - 1.0).abs() <= 1.0e-9,
        "volume ratio at 1000 s = {:.12}, expected 1.0 ± 1e-9",
        run.volume_ratio_1000
    );
    assert!(
        (run.volume_ratio_4000 - 1.0).abs() <= 1.0e-9,
        "volume ratio at 4000 s = {:.12}, expected 1.0 ± 1e-9",
        run.volume_ratio_4000
    );
}

/// Verifies the slope-release setup helpers (`build_inclined_bed`, `build_slope_sheet`,
/// and `SlopeCase` analytic bounds) across typical, boundary, and out-of-range inputs.
#[test]
fn slope_release_helpers_verify_bed_sheet_and_analytic_bounds() {
    let case = SlopeCase::basalt_10_deg();
    let x_n_100 = case.front(T0_S);
    assert_eq!(case.thickness(-1.0, T0_S), 0.0);
    assert_eq!(case.thickness(0.0, T0_S), 0.0);
    assert_eq!(case.thickness(x_n_100 + 1.0, T0_S), 0.0);
    assert!(case.thickness(0.5 * x_n_100, T0_S) > 0.0);

    let bed = build_inclined_bed(5, 2, 2.0, SLOPE_DEG);
    let expected_step = 2.0 * SLOPE_DEG.to_radians().tan();
    assert_eq!(bed.len(), 10);
    assert!((bed[4] - 0.0).abs() < 1.0e-12);
    assert!((bed[0] - 4.0 * expected_step).abs() < 1.0e-12);
    assert!((bed[5] - bed[0]).abs() < 1.0e-12);

    let sheet = build_slope_sheet(300, 4, 1.0, T0_S, case);
    let row0_area: f64 = sheet[..300].iter().sum();
    let row3_area: f64 = sheet[900..1200].iter().sum();
    assert!((row0_area - case.area).abs() < 1.0e-12);
    assert!((row3_area - case.area).abs() < 1.0e-12);
    assert_eq!(sheet[299], 0.0);
}
