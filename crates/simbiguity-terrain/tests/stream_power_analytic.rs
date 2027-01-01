//! Exact analytical acceptance tests for the Braun–Willett (`n = 1`)
//! stream-power river incision solver in `simbiguity-terrain`.
//!
//! Pins both steady-state channel steepness (`k_s = S·√A = U/K`) and
//! transient kinematic-wave knickpoint celerity (`C(x) = K·√A(x)`, mean
//! arrival `τ(x) = Σ Δx / (K·√A_j)`, and head-cell response identity
//! `τ(head) = h_head / U`) against Whipple & Tucker (1999) and Rosenbloom &
//! Anderson (1994).

use simbiguity_math::float;
use simbiguity_terrain::{step_stream_power, FlowWorkspace, Layers, RockKind, StreamPowerParams};

const CHANNEL_CELLS: usize = 200;
const CELL_SIZE: f64 = 100.0;
const UPLIFT_M_PER_YR: f64 = 1.0e-3;
const WALL_HEIGHT_M: f64 = 1.0e6;
const BASE_LEVEL_DROP_M: f64 = 50.0;

/// Grid width for the walled single-channel fixture (left wall, channel, right
/// wall).
const CHANNEL_WIDTH: usize = 3;

/// Builds a walled `3 × (n_cells + 2)` D8 grid containing one straight interior
/// channel column `(1, 1..=n_cells)` draining monotonically to the sole base-
/// level outlet `(1, 0) = 0.0`.
fn single_channel(n_cells: usize, cell_size: f64) -> Vec<f64> {
    let _ = cell_size;
    let w = CHANNEL_WIDTH;
    let h = n_cells + 2;
    let mut heights = vec![WALL_HEIGHT_M; w * h];
    heights[1] = 0.0;
    for j in 1..=n_cells {
        heights[j * w + 1] = 1.0e-3 * (j as f64);
    }
    heights
}

/// Canonical sandstone stream-power parameters (`m = 0.5, n = 1.0, U = 1 mm/yr`).
fn sandstone_params() -> (Layers, StreamPowerParams) {
    let layers = Layers::uniform(RockKind::Sandstone);
    let params = StreamPowerParams {
        m: 0.5,
        n: 1.0,
        uplift_rate: UPLIFT_M_PER_YR,
        erodibility_scale: 1.0,
    };
    (layers, params)
}

/// Evolves `heights` on a `3 × (n_cells + 2)` single-channel grid for `years`
/// using fixed time steps `dt`, routing D8 flow before each implicit
/// stream-power update.
fn run_stream_power(
    heights: &mut [f64],
    n_cells: usize,
    cell_size: f64,
    layers: &Layers,
    params: &StreamPowerParams,
    years: f64,
    dt: f64,
) -> FlowWorkspace {
    let w = CHANNEL_WIDTH;
    let h = n_cells + 2;
    let mut ws = FlowWorkspace::new(w, h);
    let mut layer_index = vec![0u8; w * h];
    let steps = (years / dt).round() as usize;
    for _ in 0..steps {
        ws.route_d8(heights);
        step_stream_power(
            heights,
            &mut layer_index,
            &ws,
            layers,
            cell_size,
            params,
            None,
            dt,
        );
    }
    ws.route_d8(heights);
    ws
}

/// Closed-form discrete steady-state elevation at channel cell `cell_j`
/// (`1..=n_cells`) above the outlet: `h(j) = Σ_{k=1..=j} U·Δx / (K·√A_k)`
/// with `A_k = (n_cells + 1 - k)·Δx²`.
fn exact_steady_elevation(
    cell_j: usize,
    n_cells: usize,
    cell_size: f64,
    uplift: f64,
    k: f64,
) -> f64 {
    let mut sum = 0.0;
    for j in 1..=cell_j {
        let a_cells = (n_cells + 1 - j) as f64;
        let sqrt_a = float::sqrt(a_cells) * cell_size;
        sum += uplift * cell_size / (k * sqrt_a);
    }
    sum
}

/// Closed-form discrete mean knickpoint arrival time at channel cell `cell_j`
/// (`1..=n_cells`): `τ(j) = Σ_{k=1..=j} Δx / (K·√A_k)`.
fn exact_knickpoint_arrival(cell_j: usize, n_cells: usize, cell_size: f64, k: f64) -> f64 {
    let mut sum = 0.0;
    for j in 1..=cell_j {
        let a_cells = (n_cells + 1 - j) as f64;
        let sqrt_a = float::sqrt(a_cells) * cell_size;
        sum += cell_size / (k * sqrt_a);
    }
    sum
}

/// Continuum integral arrival time `∫₀ˣ dx' / (K·√((L + Δx − x')·Δx))` for
/// diagnostic comparison beside the discrete cell sum.
fn continuum_knickpoint_arrival(cell_j: usize, n_cells: usize, cell_size: f64, k: f64) -> f64 {
    let a0 = (n_cells as f64 + 1.0) * cell_size;
    let ax = ((n_cells + 1 - cell_j) as f64) * cell_size;
    2.0 * (float::sqrt(a0) - float::sqrt(ax)) / (k * float::sqrt(cell_size))
}

/// Starts from the converged steady profile `steady`, lowers outlet `(1, 0)`
/// by `drop_m`, and accumulates the exact mean arrival time
/// `τ_j = Σ_{n=1..N} dt · (1 - (steady_j - h_j^{(n)}) / drop_m)` for every
/// channel cell `j = 1..=n_cells` (returned 1-indexed via `arrivals[j]`).
#[allow(clippy::too_many_arguments)]
fn measure_knickpoint_arrivals(
    steady: &[f64],
    n_cells: usize,
    cell_size: f64,
    layers: &Layers,
    params: &StreamPowerParams,
    drop_m: f64,
    total_years: f64,
    dt: f64,
) -> Vec<f64> {
    let w = CHANNEL_WIDTH;
    let h = n_cells + 2;
    let mut heights = steady.to_vec();
    heights[1] -= drop_m;

    let mut ws = FlowWorkspace::new(w, h);
    let mut layer_index = vec![0u8; w * h];
    let mut arrivals = vec![0.0; n_cells + 1];
    let steps = (total_years / dt).round() as usize;

    for _ in 0..steps {
        ws.route_d8(heights.as_slice());
        step_stream_power(
            &mut heights,
            &mut layer_index,
            &ws,
            layers,
            cell_size,
            params,
            None,
            dt,
        );
        for (j, arrival) in arrivals.iter_mut().enumerate().skip(1) {
            let idx = j * w + 1;
            let drop_n = steady[idx] - heights[idx];
            *arrival += dt * (1.0 - drop_n / drop_m);
        }
    }
    arrivals
}

/// Evolves the canonical 200-cell sandstone channel to steady state over
/// 20 Myr at `dt = 10 000 yr`.
fn converged_sandstone_channel() -> (Vec<f64>, FlowWorkspace) {
    let (layers, params) = sandstone_params();
    let mut heights = single_channel(CHANNEL_CELLS, CELL_SIZE);
    let ws = run_stream_power(
        &mut heights,
        CHANNEL_CELLS,
        CELL_SIZE,
        &layers,
        &params,
        20_000_000.0,
        10_000.0,
    );
    (heights, ws)
}

/// At steady state, every cell of a uniform bedrock channel satisfies
/// `k_s = S·√A = U/K = 55.555556 m` within both the ±0.1% required band and
/// the ±1e-9 relative target band.
#[test]
fn steady_channel_steepness_is_uplift_over_erodibility() {
    let (heights, ws) = converged_sandstone_channel();
    let k = RockKind::Sandstone.erodibility();
    let expected_ks = UPLIFT_M_PER_YR / k;
    let plan_ks = 55.555556;
    assert!((expected_ks - plan_ks).abs() < 1e-6);

    let mut worst_rel_err = 0.0f64;
    for j in 1..=CHANNEL_CELLS {
        let i = j * CHANNEL_WIDTH + 1;
        let r = ws.receiver[i] as usize;
        assert_eq!(
            r,
            (j - 1) * CHANNEL_WIDTH + 1,
            "channel cell {j} should drain straight downstream to {}",
            j - 1
        );
        let expected_area_cells = (CHANNEL_CELLS + 1 - j) as f64;
        assert_eq!(ws.area_cells[i], expected_area_cells);

        let slope = (heights[i] - heights[r]) / CELL_SIZE;
        let ks = slope * float::sqrt(ws.area_cells[i]) * CELL_SIZE;
        let req_rel_err = (ks - plan_ks).abs() / plan_ks;
        assert!(
            req_rel_err <= 1.0e-3,
            "cell {j}: required ±0.1% band failed (k_s={ks:.12}, expected={plan_ks:.6})"
        );
        let rel_err = (ks - expected_ks).abs() / expected_ks;
        if rel_err > worst_rel_err {
            worst_rel_err = rel_err;
        }
    }

    // Check outlet and head slopes match U / (K * sqrt(A)).
    let outlet_slope = (heights[CHANNEL_WIDTH + 1] - heights[1]) / CELL_SIZE;
    let head_slope = (heights[CHANNEL_CELLS * CHANNEL_WIDTH + 1]
        - heights[(CHANNEL_CELLS - 1) * CHANNEL_WIDTH + 1])
        / CELL_SIZE;
    assert!((outlet_slope - expected_ks / (float::sqrt(200.0) * CELL_SIZE)).abs() < 1e-10);
    assert!((head_slope - expected_ks / CELL_SIZE).abs() < 1e-10);

    assert!(
        worst_rel_err <= 1.0e-9,
        "worst-cell k_s relative error {worst_rel_err:.3e} exceeded 1e-9 target"
    );
}

/// Steady-state channel head elevation matches the exact stream-power discrete
/// sum `Σ U·Δx / (K·√A_j) = 1,492.180964 m` within ±1e-9 relative error.
#[test]
fn steady_channel_relief_matches_stream_power_sum() {
    let (heights, _) = converged_sandstone_channel();
    let k = RockKind::Sandstone.erodibility();
    let expected_head =
        exact_steady_elevation(CHANNEL_CELLS, CHANNEL_CELLS, CELL_SIZE, UPLIFT_M_PER_YR, k);
    assert!((expected_head - 1492.180964).abs() < 1e-5);

    let head_relief = heights[CHANNEL_CELLS * CHANNEL_WIDTH + 1] - heights[1];
    let rel_err = (head_relief - expected_head).abs() / expected_head;
    assert!(
        rel_err <= 1.0e-9,
        "head relief {head_relief:.12} m differed from exact {expected_head:.12} m (rel_err={rel_err:.3e})"
    );
}

/// After a 50 m base-level drop, the knickpoint's mean arrival time at
/// mid-channel (cell 100) matches the kinematic-wave travel time `459,425.20 yr`
/// within ±1e-6 relative error.
#[test]
fn knickpoint_reaches_mid_channel_at_kinematic_wave_time() {
    let (steady, _) = converged_sandstone_channel();
    let (layers, params) = sandstone_params();
    let k = RockKind::Sandstone.erodibility();

    let arrivals = measure_knickpoint_arrivals(
        &steady,
        CHANNEL_CELLS,
        CELL_SIZE,
        &layers,
        &params,
        BASE_LEVEL_DROP_M,
        3_000_000.0,
        100.0,
    );

    let expected = exact_knickpoint_arrival(100, CHANNEL_CELLS, CELL_SIZE, k);
    let continuum = continuum_knickpoint_arrival(100, CHANNEL_CELLS, CELL_SIZE, k);
    assert!((expected - 459_425.20).abs() < 0.01);
    assert!((continuum - 458_619.0).abs() < 1.0);

    let rel_err = (arrivals[100] - expected).abs() / expected;
    assert!(
        rel_err <= 1.0e-6,
        "cell 100 arrival {:.6} yr differed from discrete {:.6} yr (continuum {:.1} yr, rel_err={rel_err:.3e})",
        arrivals[100],
        expected,
        continuum
    );
}

/// The knickpoint reaches the channel head (cell 200) in `τ(head) = h_head / U`
/// (`1,492,180.96 yr`) within ±1e-6 relative error, confirming the exact
/// response-time identity.
#[test]
fn knickpoint_reaches_channel_head_at_relief_over_uplift() {
    let (steady, _) = converged_sandstone_channel();
    let (layers, params) = sandstone_params();
    let k = RockKind::Sandstone.erodibility();

    let arrivals = measure_knickpoint_arrivals(
        &steady,
        CHANNEL_CELLS,
        CELL_SIZE,
        &layers,
        &params,
        BASE_LEVEL_DROP_M,
        3_000_000.0,
        100.0,
    );

    let expected_tau = exact_knickpoint_arrival(CHANNEL_CELLS, CHANNEL_CELLS, CELL_SIZE, k);
    let head_relief = steady[CHANNEL_CELLS * CHANNEL_WIDTH + 1] - steady[1];
    let relief_over_uplift = head_relief / UPLIFT_M_PER_YR;
    assert!((expected_tau - 1_492_180.96).abs() < 0.01);
    assert!((relief_over_uplift - expected_tau).abs() / expected_tau < 1e-9);

    let rel_err = (arrivals[CHANNEL_CELLS] - relief_over_uplift).abs() / relief_over_uplift;
    assert!(
        rel_err <= 1.0e-6,
        "head arrival {:.6} yr differed from relief/U {:.6} yr (rel_err={rel_err:.3e})",
        arrivals[CHANNEL_CELLS],
        relief_over_uplift
    );
}

/// Mean knickpoint arrival time at cell 150 is invariant to a 10× change in
/// implicit time step (`dt = 1,000 yr` vs `dt = 100 yr`), with ratio `1.0 ± 1e-9`.
#[test]
fn knickpoint_arrival_does_not_depend_on_time_step() {
    let (steady, _) = converged_sandstone_channel();
    let (layers, params) = sandstone_params();
    let k = RockKind::Sandstone.erodibility();

    let arrivals_fine = measure_knickpoint_arrivals(
        &steady,
        CHANNEL_CELLS,
        CELL_SIZE,
        &layers,
        &params,
        BASE_LEVEL_DROP_M,
        3_000_000.0,
        100.0,
    );
    let arrivals_coarse = measure_knickpoint_arrivals(
        &steady,
        CHANNEL_CELLS,
        CELL_SIZE,
        &layers,
        &params,
        BASE_LEVEL_DROP_M,
        3_000_000.0,
        1_000.0,
    );

    let expected_150 = exact_knickpoint_arrival(150, CHANNEL_CELLS, CELL_SIZE, k);
    assert!((expected_150 - 783_715.74).abs() < 0.01);
    assert!((arrivals_fine[150] - expected_150).abs() / expected_150 <= 1.0e-6);

    let ratio = arrivals_coarse[150] / arrivals_fine[150];
    assert!(
        (ratio - 1.0).abs() <= 1.0e-9,
        "dt=1000 / dt=100 arrival ratio at cell 150 was {ratio:.12} (expected 1.0 ± 1e-9)"
    );
}

/// Knickpoint celerity `C(x) = K·√A(x)` is highest in the lower reach where
/// drainage area is largest: arrival at cell 50 matches `210,217.35 yr` within
/// ±1e-6 relative error, and successive 50-cell reaches take strictly longer
/// to traverse as `√A` decreases upstream.
#[test]
fn knickpoint_celerity_grows_with_drainage_area() {
    let (steady, _) = converged_sandstone_channel();
    let (layers, params) = sandstone_params();
    let k = RockKind::Sandstone.erodibility();

    let arrivals = measure_knickpoint_arrivals(
        &steady,
        CHANNEL_CELLS,
        CELL_SIZE,
        &layers,
        &params,
        BASE_LEVEL_DROP_M,
        3_000_000.0,
        100.0,
    );

    let expected_50 = exact_knickpoint_arrival(50, CHANNEL_CELLS, CELL_SIZE, k);
    assert!((expected_50 - 210_217.35).abs() < 0.01);

    let rel_err = (arrivals[50] - expected_50).abs() / expected_50;
    assert!(
        rel_err <= 1.0e-6,
        "cell 50 arrival {:.6} yr differed from exact {:.6} yr (rel_err={rel_err:.3e})",
        arrivals[50],
        expected_50
    );

    let dt_q1 = arrivals[50];
    let dt_q2 = arrivals[100] - arrivals[50];
    let dt_q3 = arrivals[150] - arrivals[100];
    let dt_q4 = arrivals[200] - arrivals[150];
    assert!(
        dt_q1 < dt_q2 && dt_q2 < dt_q3 && dt_q3 < dt_q4,
        "reach transit times must grow upstream as √A shrinks: [{dt_q1:.1}, {dt_q2:.1}, {dt_q3:.1}, {dt_q4:.1}]"
    );
}
