//! Unit tests for the MNA helpers in `mna.rs`.

use alloc::vec;
use alloc::vec::Vec;
use simbiguity_core::Simulation;

use super::*;

/// Two nodes joined by a battery and a resistor.
fn battery_and_resistor() -> Circuit {
    let mut c = Circuit::new();
    let (p, m) = (c.node(), c.node());
    c.add_battery(p, m, 6.0);
    c.add_resistor(p, m, 3.0);
    c
}

/// Without an explicit ground, an island measures from the − terminal of
/// its first battery.
#[test]
fn references_default_to_first_battery_minus() {
    let c = battery_and_resistor();
    let stamps = c.parts.iter().map(|p| p.component.stamp(0.0)).collect();
    let t = Topology::build(&c, stamps);
    assert_eq!(t.reference, vec![Some(1), None]);
}

/// An explicit ground wins for its own island only; another island still
/// falls back to its battery.
#[test]
fn explicit_ground_applies_to_its_island_only() {
    let mut c = battery_and_resistor();
    let (p2, m2) = (c.node(), c.node());
    c.add_battery(p2, m2, 1.5);
    c.set_ground(NodeId(0));
    let stamps = c.parts.iter().map(|p| p.component.stamp(0.0)).collect();
    let t = Topology::build(&c, stamps);
    assert_eq!(t.reference_of(0), Some(0));
    assert_eq!(t.reference_of(2), Some(3));
}

/// An island with no battery and no ground has no reference.
#[test]
fn island_without_battery_has_no_reference() {
    let mut c = Circuit::new();
    let (a, b) = (c.node(), c.node());
    c.add_resistor(a, b, 1.0);
    let stamps = c.parts.iter().map(|p| p.component.stamp(0.0)).collect();
    assert_eq!(Topology::build(&c, stamps).reference_of(0), None);
}

/// Only nodes with a component attached count as touched.
#[test]
fn touched_nodes_marks_only_connected_nodes() {
    let mut c = battery_and_resistor();
    c.node();
    assert_eq!(touched_nodes(&c), vec![true, true, false]);
}

/// A current source adds into `a` and out of `b`, skipping the reference.
#[test]
fn current_source_stamps_plus_into_a_minus_out_of_b() {
    let mut rhs = vec![0.0; 2];
    stamp_current_source(&mut rhs, Some(0), Some(1), 2.0);
    assert_eq!(rhs, vec![2.0, -2.0]);
    stamp_current_source(&mut rhs, None, Some(1), 1.0);
    assert_eq!(rhs, vec![2.0, -3.0]);
}

/// A conductance between two unknowns stamps the classic ±g pattern;
/// against the reference it only touches the diagonal.
#[test]
fn conductance_stamps_symmetric_block() {
    let mut m = DenseMatrix::zeros(2, 2);
    stamp_conductance(&mut m, Some(0), Some(1), 0.5);
    assert_eq!(
        (m[(0, 0)], m[(0, 1)], m[(1, 0)], m[(1, 1)]),
        (0.5, -0.5, -0.5, 0.5)
    );
    stamp_conductance(&mut m, Some(0), None, 1.0);
    assert_eq!((m[(0, 0)], m[(1, 1)]), (1.5, 0.5));
}

/// A voltage source puts ±1 in its row and column and the EMF on the
/// right-hand side.
#[test]
fn voltage_source_stamps_incidence_and_emf() {
    let mut m = DenseMatrix::zeros(3, 3);
    let mut rhs = vec![0.0; 3];
    stamp_voltage_source(&mut m, &mut rhs, Some(0), Some(1), 2, 9.0);
    assert_eq!(
        (m[(0, 2)], m[(2, 0)], m[(1, 2)], m[(2, 1)]),
        (1.0, 1.0, -1.0, -1.0)
    );
    assert_eq!(rhs[2], 9.0);
}

/// Each stamp turns the voltage across it into the right current, and an
/// ideal battery's unknown is negated to read "out of +".
#[test]
fn component_current_per_stamp() {
    assert_eq!(component_current(Stamp::Conductance(0.5), 4.0, None), 2.0);
    let norton = Stamp::Norton {
        g: 1.0,
        current: 6.0,
    };
    assert_eq!(component_current(norton, 4.0, None), -2.0);
    assert_eq!(
        component_current(Stamp::VoltageSource(6.0), 6.0, Some(-2.0)),
        -2.0
    );
    assert_eq!(component_current(Stamp::Open, 6.0, None), 0.0);
    assert_eq!(component_current(Stamp::Merge, 0.0, None), 0.0);
}

/// Power is V × I, and a floating component's is zero.
#[test]
fn powers_multiply_and_treat_floating_as_zero() {
    assert_eq!(powers(&[Some(6.0), None], &[2.0, 5.0]), vec![12.0, 0.0]);
    assert!(powers(&[], &[]).is_empty());
}

/// Every component with a nonsensical value is named, in order.
#[test]
fn invalid_components_names_each_bad_part() {
    let mut c = Circuit::new();
    let (a, b) = (c.node(), c.node());
    c.add_resistor(a, b, 0.0);
    c.add_resistor(a, b, 1.0);
    c.add_bulb(a, b, f64::NAN, 1.0);
    let ids: Vec<CircuitIssue> = invalid_components(&c);
    assert_eq!(
        ids,
        vec![
            CircuitIssue::InvalidValue {
                component: ComponentId(0)
            },
            CircuitIssue::InvalidValue {
                component: ComponentId(2)
            },
        ]
    );
    assert!(invalid_components(&battery_and_resistor()).is_empty());
}

/// Blown bulbs are reported in component order; intact ones are not.
#[test]
fn blown_bulb_issues_lists_blown_bulbs_in_order() {
    let mut c = Circuit::new();
    let (a, b) = (c.node(), c.node());
    let first = c.add_bulb(a, b, 6.0, 3.0);
    c.add_bulb(a, b, 6.0, 3.0);
    let third = c.add_bulb(a, b, 6.0, 3.0);
    c.component_mut(third).blow();
    c.component_mut(first).blow();
    let issues: Vec<CircuitIssue> = blown_bulb_issues(&c).collect();
    assert_eq!(
        issues,
        vec![
            CircuitIssue::BulbBlown { bulb: first },
            CircuitIssue::BulbBlown { bulb: third },
        ]
    );
}

/// The unexpected-singular safety net names a node for a voltage pivot and
/// a battery for a current pivot.
#[test]
fn issue_for_pivot_names_node_or_battery() {
    let u = Unknowns {
        voltage: vec![None, Some(0)],
        source: vec![None, Some(1)],
        count: 2,
    };
    assert_eq!(
        issue_for_pivot(&u, 0),
        CircuitIssue::FloatingNode { node: NodeId(1) }
    );
    assert_eq!(
        issue_for_pivot(&u, 1),
        CircuitIssue::VoltageSourceLoop {
            battery: ComponentId(1)
        }
    );
}

/// A circuit with nothing in it has nothing to solve: no voltages, no
/// currents, and nothing wrong with it. Reporting a "solver failure" here
/// would tell a learner who has just cleared the board that something broke.
#[test]
fn empty_circuit_solves_with_no_issues() {
    let analysis = Circuit::new().solve();
    assert!(analysis.issues().is_empty(), "{:?}", analysis.issues());
}

/// The internal cache-miss path must be driven through CircuitSim's history
/// to prove it initializes properly.
#[test]
fn circuit_sim_solves_empty_circuit_cleanly() {
    let mut sim = crate::CircuitSim::new(Circuit::new());
    sim.step(simbiguity_core::Seconds(0.01));
    let analysis = sim.circuit().solve();
    assert!(analysis.issues().is_empty(), "{:?}", analysis.issues());
}

/// assemble_matrix bubbles up an error if an ideal battery lacks a current unknown.
#[test]
fn assemble_matrix_bubbles_up_solver_failure() {
    let mut c = Circuit::new();
    let (p, m) = (c.node(), c.node());
    c.add_battery(p, m, 6.0);
    let stamps = c
        .parts
        .iter()
        .map(|p| p.component.stamp(0.0))
        .collect::<Vec<_>>();
    let t = Topology::build(&c, stamps);
    let u = Unknowns {
        voltage: vec![None, Some(0)],
        source: vec![None],
        count: 1,
    };
    let mut matrix = DenseMatrix::zeros(1, 1);
    assert!(assemble_matrix(&c, &t, &u, &mut matrix).is_err());
}

/// assemble_rhs bubbles up an error if an ideal battery lacks a current unknown.
#[test]
fn assemble_rhs_bubbles_up_solver_failure() {
    let mut c = Circuit::new();
    let (p, m) = (c.node(), c.node());
    c.add_battery(p, m, 6.0);
    let stamps = c
        .parts
        .iter()
        .map(|p| p.component.stamp(0.0))
        .collect::<Vec<_>>();
    let t = Topology::build(&c, stamps);
    let u = Unknowns {
        voltage: vec![None, Some(0)],
        source: vec![None],
        count: 1,
    };
    let mut rhs = vec![0.0; 1];
    assert!(assemble_rhs(&c, &t, &u, &mut rhs).is_err());
}

/// A shorted battery returns a ShortCircuit issue.
#[test]
fn short_circuit_battery_produces_issue() {
    let mut c = Circuit::new();
    let n = c.node();
    let b = c.add_battery(n, n, 5.0);
    let issues = c.solve().issues().to_vec();
    assert!(issues.contains(&CircuitIssue::ShortCircuit {
        battery: b,
        current: None
    }));
}

/// A floating node (no reference) returns a FloatingNode issue.
#[test]
fn floating_node_produces_issue() {
    let mut c = Circuit::new();
    let (a, b) = (c.node(), c.node());
    c.add_resistor(a, b, 5.0);
    let issues = c.solve().issues().to_vec();
    assert!(
        issues.contains(&CircuitIssue::FloatingNode { node: a })
            || issues.contains(&CircuitIssue::FloatingNode { node: b })
    );
}

/// A loop of voltage sources returns a VoltageSourceLoop issue.
#[test]
fn voltage_source_loop_produces_issue() {
    let mut c = Circuit::new();
    let (a, b) = (c.node(), c.node());
    let _batt1 = c.add_battery(a, b, 5.0);
    let _batt2 = c.add_battery(b, a, 5.0);
    let issues = c.solve().issues().to_vec();
    // One of them will be flagged
    assert!(issues
        .iter()
        .any(|i| matches!(i, CircuitIssue::VoltageSourceLoop { .. })));
}

/// Open battery returns OpenCircuit issue.
#[test]
fn open_battery_produces_open_circuit_issue() {
    let mut c = Circuit::new();
    let (a, b) = (c.node(), c.node());
    let batt = c.add_battery(a, b, 5.0);
    let issues = c.solve().issues().to_vec();
    assert!(issues.contains(&CircuitIssue::OpenCircuit { battery: batt }));
}

/// Only tungsten bulbs carry a temperature into a solution: the stored
/// kelvin for each one (hot or blown), and `None` for every other part.
#[test]
fn stored_kelvins_reads_only_tungsten_bulbs() {
    let mut c = Circuit::new();
    let (p, m) = (c.node(), c.node());
    c.add_battery(p, m, 12.0);
    c.add(
        Component::TungstenBulb {
            rated_voltage: 12.0,
            rated_power: 6.0,
            kelvin: 2100.0,
            blown: false,
        },
        p,
        m,
    );
    c.add_bulb(p, m, 12.0, 6.0);
    c.add_tungsten_bulb(p, m, 12.0, 6.0);
    assert_eq!(
        stored_kelvins(&c),
        vec![None, Some(2100.0), None, Some(filament::AMBIENT_KELVIN)]
    );
    assert_eq!(stored_kelvins(&Circuit::new()), Vec::<Option<f64>>::new());
}

/// A filament is iterated on its steady-state curve only in a DC solve and
/// only while intact; in a time step it is a plain resistance.
#[test]
fn filament_for_solve_only_in_dc_and_only_intact() {
    let live = Component::tungsten_bulb(120.0, 60.0);
    assert_eq!(filament_for_solve(&live, true), Some((120.0, 60.0)));
    assert_eq!(filament_for_solve(&live, false), None);
    let mut blown = Component::tungsten_bulb(120.0, 60.0);
    blown.blow();
    assert_eq!(filament_for_solve(&blown, true), None);
    assert_eq!(
        filament_for_solve(&Component::bulb(120.0, 60.0), true),
        None
    );
}

/// Newton starts a filament at its rated voltage (where it usually
/// settles) and a diode at 0.6 V, where silicon begins to conduct.
#[test]
fn initial_junction_guess_for_filament_and_diode() {
    let live = Component::tungsten_bulb(120.0, 60.0);
    assert_eq!(initial_junction_guess(&live, true), (120.0, 0.0));
    assert_eq!(initial_junction_guess(&live, false), (0.6, 0.6));
    let diode = Component::Diode {
        saturation_amps: 1e-12,
        emission: 1.0,
    };
    assert_eq!(initial_junction_guess(&diode, true), (0.6, 0.6));
}

/// A current exactly on the filament's steady curve counts as converged
/// (at rated voltage: 120 V / 240 Ω = 0.5 A); one a microamp off does not.
#[test]
fn check_filament_convergence_on_and_off_the_curve() {
    let (on_curve, _) = filament::steady_current_and_slope(120.0, 60.0, 120.0);
    assert!((on_curve - 0.5).abs() < 1e-9);
    assert!(check_filament_convergence(120.0, 60.0, 120.0, on_curve));
    assert!(!check_filament_convergence(
        120.0,
        60.0,
        120.0,
        on_curve + 1e-6
    ));
    assert!(check_filament_convergence(120.0, 60.0, 0.0, 0.0));
}

/// A filament is safe up to its burn-out temperature (about 3330 K) and
/// overloaded past it, by a ratio scaled to rank against ideal bulbs.
#[test]
fn filament_overload_ratio_past_burn_out() {
    let limit = filament::blow_kelvin(60.0);
    assert_eq!(filament_overload_ratio(60.0, filament::HOT_KELVIN), None);
    assert_eq!(filament_overload_ratio(60.0, limit), None);
    let ratio = filament_overload_ratio(60.0, 1.1 * limit).expect("overloaded");
    assert!((ratio - 1.1 * BLOW_RATIO).abs() < 1e-12, "{ratio}");
}

/// A tungsten bulb driven at twice its rated voltage in a DC solve runs
/// past its burn-out temperature and blows, like an ideal bulb would.
#[test]
fn tungsten_bulb_blows_when_badly_overdriven() {
    let mut c = Circuit::new();
    let (p, m) = (c.node(), c.node());
    c.add_battery(p, m, 24.0);
    let bulb = c.add_tungsten_bulb(p, m, 12.0, 6.0);
    let issues = c.solve().issues().to_vec();
    assert!(issues.contains(&CircuitIssue::BulbBlown { bulb }));
}

/// The three cases for a battery that runs down: flat → `BatteryDrained`;
/// an alkaline cell with current pushed into it → `ChargeRefused`; a NiMH
/// cell being recharged, or any cell delivering current → no issue.
#[test]
fn cell_issue_explains_flat_and_refusing_cells() {
    use crate::chemistry::{Charge, Chemistry};
    let id = ComponentId(3);
    let flat = Charge::new(Chemistry::NimhAa, 2.0, 0.0);
    assert_eq!(
        cell_issue(id, &flat, 0.0),
        Some(CircuitIssue::BatteryDrained { battery: id })
    );
    let alk = Charge::full(Chemistry::AlkalineAa, 2.5);
    assert_eq!(
        cell_issue(id, &alk, -0.1),
        Some(CircuitIssue::ChargeRefused { battery: id })
    );
    assert_eq!(cell_issue(id, &alk, 0.1), None);
    assert_eq!(cell_issue(id, &alk, 0.0), None);
    let nimh = Charge::full(Chemistry::NimhAa, 2.0);
    assert_eq!(cell_issue(id, &nimh, -0.1), None);
}

/// A flat cell driving a bulb sources exactly zero current, the bulb gets
/// nothing, and the solve explains why with `BatteryDrained`.
#[test]
fn drained_battery_sources_no_current() {
    let mut c = Circuit::new();
    let (p, m) = (c.node(), c.node());
    let cell = c.add(
        Component::cell(crate::Chemistry::AlkalineAa, 2.5, 0.0),
        p,
        m,
    );
    c.add_bulb(p, m, 1.5, 0.75);
    let analysis = c.solve();
    let sol = analysis.solution().expect("solves");
    assert!(sol.currents[cell.0].abs() <= 1e-12);
    assert!(analysis
        .issues()
        .contains(&CircuitIssue::BatteryDrained { battery: cell }));
}

/// Solving a circuit containing an invalid component of any kind (battery,
/// resistor, bulb, tungsten bulb, diode, LED, capacitor, inductor, signal
/// source, BJT, VCVS, or op-amp) halts in MNA and reports
/// `CircuitIssue::InvalidValue` for every bad part.
#[test]
fn mna_solve_reports_invalid_value_for_every_component_kind() {
    use crate::component::Polarity;

    let mut c = Circuit::new();
    let (a, b, e) = (c.node(), c.node(), c.node());
    let bad_ids = vec![
        c.add(
            Component::Battery {
                emf: 5.0,
                internal_r: -0.5,
                charge: None,
            },
            a,
            b,
        ),
        c.add_resistor(a, b, -1.0),
        c.add_bulb(a, b, 0.0, 3.0),
        c.add(
            Component::TungstenBulb {
                rated_voltage: 12.0,
                rated_power: 6.0,
                kelvin: 0.0,
                blown: false,
            },
            a,
            b,
        ),
        c.add_diode(a, b, 0.0, 1.5),
        c.add_led(a, b, "red", 0.0, 1e-18, 2.0),
        c.add_capacitor(a, b, 0.0),
        c.add_inductor(a, b, -1e-3),
        c.add_signal_source(a, b, 9, 5.0, 60.0, 0.0, 0.0),
        c.add_bjt(a, b, e, Polarity::Npn, 1e-15, 0.0, 1.0),
        c.add_vcvs(a, b, a, b, f64::NAN),
        c.add_opamp(a, b, e, 1e5, 0.0),
    ];

    let analysis = c.solve();
    assert!(analysis.solution().is_none());
    let expected: Vec<CircuitIssue> = bad_ids
        .into_iter()
        .map(|component| CircuitIssue::InvalidValue { component })
        .collect();
    assert_eq!(analysis.issues(), expected.as_slice());
}

/// `instantaneous_stamp` freezes a capacitor at its stored voltage, leaves a
/// zero-current inductor open, turns a nonzero-current inductor into an ideal
/// current source, and delegates resistive parts to `Component::stamp`.
#[test]
fn instantaneous_stamp_maps_reactive_and_resistive_parts() {
    let cap = Component::Capacitor {
        farads: 10e-6,
        volts: 3.5,
        amps: 0.25,
    };
    assert_eq!(instantaneous_stamp(&cap, 0.0), Stamp::VoltageSource(3.5));

    let zero_ind = Component::Inductor {
        henries: 10e-3,
        amps: 0.0,
        volts: 9.0,
    };
    assert_eq!(instantaneous_stamp(&zero_ind, 0.0), Stamp::Open);

    let live_ind = Component::Inductor {
        henries: 10e-3,
        amps: 0.4,
        volts: 0.0,
    };
    assert_eq!(
        instantaneous_stamp(&live_ind, 0.0),
        Stamp::Norton {
            g: 0.0,
            current: -0.4,
        }
    );

    let res = Component::Resistor { r: 20.0 };
    assert_eq!(instantaneous_stamp(&res, 0.0), res.stamp(0.0));
}

/// `apply_derivative_seed` writes solved `t+` currents into capacitors and
/// voltages into inductors without modifying their state variables (`volts`
/// on capacitors, `amps` on inductors) or touching non-reactive parts.
#[test]
fn apply_derivative_seed_updates_only_reactive_derivatives() {
    let mut c = Circuit::new();
    let (p, mid, m) = (c.node(), c.node(), c.node());
    c.add_battery(p, m, 10.0);
    let r = c.add_resistor(p, mid, 20.0);
    let ind = c.add_inductor(mid, m, 10e-3);
    let cap = c.add_capacitor(p, m, 10e-6);

    let sol = Solution {
        node_voltages: vec![Some(10.0), Some(6.0), Some(0.0)],
        across: vec![Some(10.0), Some(4.0), Some(6.0), Some(10.0)],
        currents: vec![0.5, 0.2, 0.2, 0.3],
        powers: vec![5.0, 0.8, 1.2, 3.0],
        energies: vec![0.0; 4],
        brightness: vec![None; 4],
        kelvins: vec![None; 4],
        newton_iterations: 1,
    };

    apply_derivative_seed(&mut c, &sol);

    assert_eq!(
        *c.component(ind),
        Component::Inductor {
            henries: 10e-3,
            amps: 0.0,
            volts: 6.0,
        }
    );
    assert_eq!(
        *c.component(cap),
        Component::Capacitor {
            farads: 10e-6,
            volts: 0.0,
            amps: 0.3,
        }
    );
    assert_eq!(*c.component(r), Component::Resistor { r: 20.0 });
}

/// Seeding a zero-initial-state series RLC loop computes v_L(0+) = V = 10 V
/// and i_C(0+) = 0 A; with an initial inductor current of 0.1 A and v_C = 2 V,
/// KVL yields v_L(0+) = 10 − 20·0.1 − 2 = 6 V and i_C(0+) = 0.1 A.
#[test]
fn seed_trapezoidal_derivatives_computes_exact_t_plus_rlc_state() {
    let mut c = Circuit::new();
    let (v_pos, after_r, after_l, gnd) = (c.node(), c.node(), c.node(), c.node());
    c.set_ground(gnd);
    c.add_battery(v_pos, gnd, 10.0);
    c.add_resistor(v_pos, after_r, 20.0);
    let ind = c.add_inductor(after_r, after_l, 10e-3);
    let cap = c.add_capacitor(after_l, gnd, 10e-6);

    seed_trapezoidal_derivatives(&mut c, 0.0);
    if let Component::Inductor { volts, amps, .. } = *c.component(ind) {
        assert!((volts - 10.0).abs() < 1e-12, "v_L(0+) = {volts}");
        assert_eq!(amps, 0.0);
    } else {
        panic!("expected inductor");
    }
    if let Component::Capacitor { volts, amps, .. } = *c.component(cap) {
        assert_eq!(volts, 0.0);
        assert!(amps.abs() < 1e-12, "i_C(0+) = {amps}");
    } else {
        panic!("expected capacitor");
    }

    // Nonzero initial state: i_L(0) = 0.1 A, v_C(0) = 2 V -> v_L(0+) = 6 V, i_C(0+) = 0.1 A.
    if let Component::Inductor { amps, .. } = c.component_mut(ind) {
        *amps = 0.1;
    }
    if let Component::Capacitor { volts, .. } = c.component_mut(cap) {
        *volts = 2.0;
    }
    seed_trapezoidal_derivatives(&mut c, 0.0);
    if let Component::Inductor { volts, .. } = *c.component(ind) {
        assert!((volts - 6.0).abs() < 1e-12, "v_L(0+) = {volts}");
    }
    if let Component::Capacitor { amps, .. } = *c.component(cap) {
        assert!((amps - 0.1).abs() < 1e-12, "i_C(0+) = {amps}");
    }
}

/// Singular instantaneous networks (a capacitor wired directly across an ideal
/// battery) and circuits with invalid parts leave stored reactive derivatives
/// untouched instead of panicking or corrupting state.
#[test]
fn seed_trapezoidal_derivatives_falls_back_on_singular_or_invalid_circuit() {
    // Capacitor directly across an ideal battery: instantaneous VoltageSource loop.
    let mut singular = Circuit::new();
    let (p, m) = (singular.node(), singular.node());
    singular.add_battery(p, m, 10.0);
    let cap = singular.add_capacitor(p, m, 10e-6);
    if let Component::Capacitor { amps, .. } = singular.component_mut(cap) {
        *amps = 0.42;
    }
    seed_trapezoidal_derivatives(&mut singular, 0.0);
    if let Component::Capacitor { amps, .. } = *singular.component(cap) {
        assert_eq!(amps, 0.42);
    }

    // Invalid resistor short-circuits seeding before solving.
    let mut invalid = Circuit::new();
    let (a, b, g) = (invalid.node(), invalid.node(), invalid.node());
    invalid.add_battery(a, g, 10.0);
    invalid.add_resistor(a, b, -5.0);
    let ind = invalid.add_inductor(b, g, 10e-3);
    if let Component::Inductor { volts, .. } = invalid.component_mut(ind) {
        *volts = 1.23;
    }
    seed_trapezoidal_derivatives(&mut invalid, 0.0);
    if let Component::Inductor { volts, .. } = *invalid.component(ind) {
        assert_eq!(volts, 1.23);
    }
}
