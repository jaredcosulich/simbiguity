//! Measures how much wave energy the ripple tank's graded absorbing sponge
//! reflects, by subtracting an enlarged reference tank whose far edge cannot
//! send an echo back within the measurement window.

use alloc::vec::Vec;

use crate::tank::{DoubleSlit, Tank, TankParams};

const WAVELENGTH: f64 = 0.02;
const CELLS_PER_WAVELENGTH: f64 = 10.0;
const COURANT: f64 = 0.6;
const WAVE_SPEED: f64 = DoubleSlit::WAVE_SPEED;

/// Reads the shipped sponge depth from [`DoubleSlit::build`] so the tests
/// follow `SPONGE_WAVELENGTHS` rather than duplicating the constant.
fn shipped_sponge_width() -> f64 {
    let tank = DoubleSlit {
        wavelength: WAVELENGTH,
        separation: 5.0 * WAVELENGTH,
        slit_width: 0.5 * WAVELENGTH,
        screen_distance: 10.0 * WAVELENGTH,
        half_height: 3.0 * WAVELENGTH,
        cells_per_wavelength: CELLS_PER_WAVELENGTH,
        courant: COURANT,
    }
    .build()
    .unwrap_or_else(|e| panic!("{e}"));
    tank.params().absorbing_width
}

fn spacing() -> f64 {
    WAVELENGTH / CELLS_PER_WAVELENGTH
}

fn time_step() -> f64 {
    COURANT * spacing() / WAVE_SPEED
}

fn build_tank(width: f64, height: f64, absorbing_width: f64) -> Tank {
    Tank::new(TankParams {
        width,
        height,
        spacing: spacing(),
        wave_speed: WAVE_SPEED,
        dt: time_step(),
        absorbing_width,
    })
    .unwrap_or_else(|e| panic!("{e}"))
}

/// Launches a straight, zero-mean pulse of wavelength `WAVELENGTH` along the
/// column at `x_src` by stamping opposing columns of [`Tank::drop_impulse`]
/// half a wavelength apart.
fn launch_straight_pulse(tank: &mut Tank, x_src: f64) {
    let h = spacing();
    let radius = 0.5 * WAVELENGTH;
    let offset = 0.25 * WAVELENGTH;
    for j in 1..tank.ny() - 1 {
        let y = j as f64 * h;
        tank.drop_impulse(x_src - offset, y, radius, 1.0)
            .unwrap_or_else(|e| panic!("{e}"));
        tank.drop_impulse(x_src + offset, y, radius, -1.0)
            .unwrap_or_else(|e| panic!("{e}"));
    }
}

/// Builds `(test_index, ref_index)` flat-array pairs along a vertical column
/// `i_probe` spanning `j_mid - half_span..=j_mid + half_span`.
fn column_probe_pairs(
    nx_t: usize,
    nx_r: usize,
    i_probe: usize,
    j_mid: usize,
    half_span: usize,
) -> Vec<(usize, usize)> {
    (j_mid - half_span..=j_mid + half_span)
        .map(|j| (j * nx_t + i_probe, j * nx_r + i_probe))
        .collect()
}

/// Builds `(test_index, ref_index)` flat-array pairs along the perimeter of a
/// square ring of half-width `ring_offset` cells centred on `center_t` and
/// `center_r`.
fn square_ring_probe_pairs(
    nx_t: usize,
    nx_r: usize,
    center_t: (usize, usize),
    center_r: (usize, usize),
    ring_offset: isize,
) -> Vec<(usize, usize)> {
    let (ci_t, cj_t) = center_t;
    let (ci_r, cj_r) = center_r;
    let mut offsets: Vec<(isize, isize)> = Vec::new();
    for d in -ring_offset..=ring_offset {
        offsets.push((d, -ring_offset));
        offsets.push((d, ring_offset));
    }
    for d in (-ring_offset + 1)..ring_offset {
        offsets.push((-ring_offset, d));
        offsets.push((ring_offset, d));
    }
    offsets
        .into_iter()
        .map(|(di, dj)| {
            let kt = ((cj_t as isize + dj) as usize) * nx_t + ((ci_t as isize + di) as usize);
            let kr = ((cj_r as isize + dj) as usize) * nx_r + ((ci_r as isize + di) as usize);
            (kt, kr)
        })
        .collect()
}

/// Advances `test_tank` and `ref_tank` in lockstep for `total_steps`, returning
/// the reflected energy fraction `Σ(u_test − u_ref)² / Σ u_ref²` accumulated
/// across `probe_pairs` once `step >= after_incident_step`.
fn measure_reflected_fraction(
    test_tank: &mut Tank,
    ref_tank: &mut Tank,
    probe_pairs: &[(usize, usize)],
    total_steps: usize,
    after_incident_step: usize,
    label: &str,
) -> f64 {
    let mut incident_energy = 0.0;
    let mut reflected_energy = 0.0;

    for step in 1..=total_steps {
        test_tank.advance();
        ref_tank.advance();
        let ft = test_tank.field();
        let fr = ref_tank.field();
        for &(kt, kr) in probe_pairs {
            let ut = ft[kt];
            let ur = fr[kr];
            incident_energy += ur * ur;
            if step >= after_incident_step {
                let diff = ut - ur;
                reflected_energy += diff * diff;
            }
        }
    }

    assert!(
        incident_energy > 0.0,
        "incident {label} did not reach probes"
    );
    reflected_energy / incident_energy
}

/// Reflected energy fraction `Σ(u_test − u_ref)² / Σ u_ref²` for a narrow
/// straight pulse hitting one sponge edge at normal incidence, probed 1.5
/// wavelengths in front of the sponge.
fn normal_incidence_reflection(sponge_width: f64) -> f64 {
    let dt = time_step();
    let sponge_wl = sponge_width / WAVELENGTH;

    let x_src = sponge_width + 3.0 * WAVELENGTH;
    let x_probe = x_src + 3.0 * WAVELENGTH;
    let x_sponge = x_probe + 1.5 * WAVELENGTH;
    let test_width = x_sponge + sponge_width;
    // Extend the reference tank to the right so its own far sponge echo lies
    // outside the discrete light cone of the probe for the entire window.
    let ref_width = x_sponge + (sponge_wl + 10.0) * WAVELENGTH + sponge_width;
    let height = 4.0 * WAVELENGTH + 2.0 * sponge_width;

    let mut test_tank = build_tank(test_width, height, sponge_width);
    let mut ref_tank = build_tank(ref_width, height, sponge_width);

    launch_straight_pulse(&mut test_tank, x_src);
    launch_straight_pulse(&mut ref_tank, x_src);

    let (i_probe, j_mid) = test_tank
        .cell_at(x_probe, 0.5 * height)
        .unwrap_or_else(|e| panic!("{e}"));
    let (i_probe_ref, j_mid_ref) = ref_tank
        .cell_at(x_probe, 0.5 * height)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!((i_probe, j_mid), (i_probe_ref, j_mid_ref));

    let probe_pairs = column_probe_pairs(
        test_tank.nx(),
        ref_tank.nx(),
        i_probe,
        j_mid,
        CELLS_PER_WAVELENGTH as usize,
    );

    // Source to probe is 3 λ and the pulse half-width is 0.75 λ, so the
    // incident packet clears the probe before t = 4.5 λ/c; the echo from the
    // sponge's far border returns by t ≈ (6.75 + 2·sponge_wl) λ/c.
    let total_time = (10.0 + 2.0 * sponge_wl) * WAVELENGTH / WAVE_SPEED;
    let total_steps = (total_time / dt) as usize + 1;
    let after_incident_step = (4.5 * WAVELENGTH / (WAVE_SPEED * dt)) as usize;

    measure_reflected_fraction(
        &mut test_tank,
        &mut ref_tank,
        &probe_pairs,
        total_steps,
        after_incident_step,
        "pulse",
    )
}

/// Reflected energy fraction `Σ(u_test − u_ref)² / Σ u_ref²` for a central
/// [`Tank::drop_impulse`] ring hitting all four sponge edges, probed on a
/// square ring 1 wavelength inside the sponge on every side (covering oblique
/// incidence up to the corners).
fn ring_reflection(sponge_width: f64) -> f64 {
    let h = spacing();
    let dt = time_step();
    let sponge_wl = sponge_width / WAVELENGTH;

    let half_interior = 4.0 * WAVELENGTH;
    let test_size = 2.0 * (half_interior + sponge_width);
    // Run long enough for the corner echo to return across the probe ring.
    let total_time = (10.0 + 2.0 * sponge_wl) * WAVELENGTH / WAVE_SPEED;
    let total_steps = (total_time / dt) as usize + 1;
    // Reference tank has no sponge; its walls sit far enough out that their
    // reflection arrives well after `total_time`.
    let half_ref = ((total_time * WAVE_SPEED + 7.0 * WAVELENGTH) * 0.5)
        .max(half_interior + sponge_width + 5.0 * WAVELENGTH);
    let ref_size = 2.0 * half_ref;

    let mut test_tank = build_tank(test_size, test_size, sponge_width);
    let mut ref_tank = build_tank(ref_size, ref_size, 0.0);

    let center_t = test_tank
        .cell_at(0.5 * test_size, 0.5 * test_size)
        .unwrap_or_else(|e| panic!("{e}"));
    let center_r = ref_tank
        .cell_at(0.5 * ref_size, 0.5 * ref_size)
        .unwrap_or_else(|e| panic!("{e}"));

    let drop_radius = 0.5 * WAVELENGTH;
    test_tank
        .drop_impulse(
            center_t.0 as f64 * h,
            center_t.1 as f64 * h,
            drop_radius,
            1.0,
        )
        .unwrap_or_else(|e| panic!("{e}"));
    ref_tank
        .drop_impulse(
            center_r.0 as f64 * h,
            center_r.1 as f64 * h,
            drop_radius,
            1.0,
        )
        .unwrap_or_else(|e| panic!("{e}"));

    // Probe ring sits 1 λ inside the sponge (3 λ from the tank centre).
    let ring_offset = (3.0 * CELLS_PER_WAVELENGTH) as isize;
    let probe_pairs = square_ring_probe_pairs(
        test_tank.nx(),
        ref_tank.nx(),
        center_t,
        center_r,
        ring_offset,
    );

    // Nearest probe is 3 λ from the centre; the leading sponge edge is 4 λ out,
    // so the earliest possible echo returns to a probe at t = 4.5 λ/c.
    let after_incident_step = (4.0 * WAVELENGTH / (WAVE_SPEED * dt)) as usize;

    measure_reflected_fraction(
        &mut test_tank,
        &mut ref_tank,
        &probe_pairs,
        total_steps,
        after_incident_step,
        "ring",
    )
}

/// Verifies `column_probe_pairs`, `square_ring_probe_pairs`, and
/// `measure_reflected_fraction`: identical tanks produce zero reflection while
/// an explicit reflecting wall produces substantial reflected energy.
#[test]
fn reflection_measurement_helpers_detect_zero_and_hard_wall_echoes() {
    let col = column_probe_pairs(10, 20, 3, 5, 2);
    assert_eq!(col.len(), 5);
    assert_eq!(col[0], (33, 63));
    assert_eq!(col[4], (73, 143));

    let ring = square_ring_probe_pairs(15, 25, (7, 7), (12, 12), 3);
    assert_eq!(ring.len(), 24);
    assert!(ring.contains(&(4 * 15 + 4, 9 * 25 + 9)));
    assert!(ring.contains(&(10 * 15 + 10, 15 * 25 + 15)));

    let size = 10.0 * WAVELENGTH;
    let mut t_same = build_tank(size, size, 0.0);
    let mut r_same = build_tank(size, size, 0.0);
    let c = 0.5 * size;
    t_same
        .drop_impulse(c, c, 0.5 * WAVELENGTH, 1.0)
        .unwrap_or_else(|e| panic!("{e}"));
    r_same
        .drop_impulse(c, c, 0.5 * WAVELENGTH, 1.0)
        .unwrap_or_else(|e| panic!("{e}"));
    let center = t_same.cell_at(c, c).unwrap_or_else(|e| panic!("{e}"));
    let pairs = square_ring_probe_pairs(t_same.nx(), r_same.nx(), center, center, 10);
    let zero_ref = measure_reflected_fraction(&mut t_same, &mut r_same, &pairs, 60, 10, "check");
    assert_eq!(zero_ref, 0.0);

    let mut t_wall = build_tank(size, size, 0.0);
    let mut r_open = build_tank(size, size, 0.0);
    t_wall
        .add_wall(c + 1.5 * WAVELENGTH, 0.0, c + 1.7 * WAVELENGTH, size)
        .unwrap_or_else(|e| panic!("{e}"));
    t_wall
        .drop_impulse(c, c, 0.5 * WAVELENGTH, 1.0)
        .unwrap_or_else(|e| panic!("{e}"));
    r_open
        .drop_impulse(c, c, 0.5 * WAVELENGTH, 1.0)
        .unwrap_or_else(|e| panic!("{e}"));
    let wall_ref = measure_reflected_fraction(&mut t_wall, &mut r_open, &pairs, 80, 10, "wall");
    assert!(
        wall_ref > 0.05,
        "expected hard wall to reflect > 5% energy, got {wall_ref:.6e}"
    );
}

/// Acceptance test: the shipped 5-wavelength sponge at 10 cells per wavelength
/// reflects at most 1% of a normal-incidence straight pulse's energy.
#[test]
fn sponge_reflects_under_one_percent_at_normal_incidence() {
    let shipped = shipped_sponge_width();
    let reflected = normal_incidence_reflection(shipped);
    assert!(
        reflected > 0.0 && reflected <= 0.01,
        "expected reflected energy fraction in (0, 0.01], got {reflected:.6e}"
    );
}

/// Acceptance test: a central `drop_impulse` ring probing all incidence angles
/// up to the corners reflects at most 1% of its energy from the shipped
/// 5-wavelength sponge.
#[test]
fn sponge_reflects_under_one_percent_for_a_ring() {
    let shipped = shipped_sponge_width();
    let reflected = ring_reflection(shipped);
    assert!(
        reflected > 0.0 && reflected <= 0.01,
        "expected ring reflected energy fraction in (0, 0.01], got {reflected:.6e}"
    );
}

/// Sensitivity check: thinning the sponge from the shipped 5 wavelengths down
/// to 2 wavelengths increases reflected energy by at least a factor of 2.
#[test]
fn thin_sponge_reflects_more_than_thick() {
    let thick = shipped_sponge_width();
    let thin = 2.0 * WAVELENGTH;

    let normal_thick = normal_incidence_reflection(thick);
    let normal_thin = normal_incidence_reflection(thin);
    let normal_ratio = normal_thin / normal_thick;
    assert!(
        normal_ratio >= 2.0,
        "expected 2λ/5λ normal-incidence reflection ratio >= 2, got {normal_ratio:.2} (thin={normal_thin:.6e}, thick={normal_thick:.6e})"
    );

    let ring_thick = ring_reflection(thick);
    let ring_thin = ring_reflection(thin);
    let ring_ratio = ring_thin / ring_thick;
    assert!(
        ring_ratio >= 2.0,
        "expected 2λ/5λ ring reflection ratio >= 2, got {ring_ratio:.2} (thin={ring_thin:.6e}, thick={ring_thick:.6e})"
    );
}
