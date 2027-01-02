//! The circuit as a `simbiguity-core` [`Simulation`].

use simbiguity_core::{Seconds, Simulation, Snapshot};

use crate::component::{Component, Integrator};
use crate::netlist::{Circuit, ComponentId, NodeId};
use crate::solution::Analysis;

/// A probe measuring a node voltage or component current.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Probe {
    /// Voltage at a node relative to ground.
    NodeVoltage(NodeId),
    /// Current through a component.
    Current(ComponentId),
    /// Charge on a capacitor (q = C * V_c).
    Charge(ComponentId),
    /// State of charge of a battery that runs down (`1.0` full, `0.0` flat),
    /// sampled after the step's charge has been counted. Plotting it against
    /// time draws the battery's discharge curve. `0.0` for anything else.
    StateOfCharge(ComponentId),
}

/// A handle to a registered probe.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ProbeId(pub usize);

/// The internal state of a probe's ring buffer.
#[derive(Debug, Clone, PartialEq)]
pub struct ProbeState {
    /// The target of this probe.
    pub probe: Probe,
    /// The maximum number of samples.
    pub capacity: usize,
    /// The samples collected.
    pub samples: alloc::vec::Vec<(f64, f64)>,
    /// The index of the oldest sample (where the next sample goes).
    pub head: usize,
}

impl ProbeState {
    fn push(&mut self, t: f64, val: f64) {
        if self.capacity == 0 {
            return;
        }
        if self.samples.len() < self.capacity {
            self.samples.push((t, val));
        } else {
            self.samples[self.head] = (t, val);
            self.head = (self.head + 1) % self.capacity;
        }
    }

    fn to_vec(&self) -> alloc::vec::Vec<(f64, f64)> {
        let mut out = alloc::vec::Vec::with_capacity(self.samples.len());
        out.extend_from_slice(&self.samples[self.head..]);
        out.extend_from_slice(&self.samples[..self.head]);
        out
    }
}

/// Something a learner (or another engine) does to the circuit.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum CircuitInput {
    /// Flip a switch.
    ToggleSwitch(ComponentId),
    /// Set a switch closed (`true`) or open.
    SetSwitch(ComponentId, bool),
    /// Set a component's main value (see [`crate::Component::set_value`]).
    SetValue(ComponentId, f64),
    /// Screw in a fresh bulb in place of a blown one.
    ReplaceBulb(ComponentId),
}

/// A circuit that remembers what happened to it: blown bulbs stay blown.
///
/// DC circuits settle instantly, so each [`Simulation::step`] is a re-solve;
/// inputs take effect at the next step. (Capacitors and inductors will make
/// `dt` matter; the API already has room for them.)
#[derive(Debug, Clone, PartialEq)]
pub struct CircuitSim {
    circuit: Circuit,
    analysis: Analysis,
    integrator: Integrator,
    dirty: bool,
    needs_refactor: bool,
    needs_derivative_seed: bool,
    cache: crate::mna::SolverCache,
    time: Seconds,
    probes: alloc::vec::Vec<ProbeState>,
}

impl CircuitSim {
    /// Wraps a circuit and solves it once, so [`Simulation::state`] is
    /// meaningful before the first step. Defaults to backward Euler.
    pub fn new(circuit: Circuit) -> CircuitSim {
        let analysis = circuit.solve();
        let mut sim = CircuitSim {
            circuit,
            analysis,
            integrator: Integrator::BackwardEuler,
            dirty: false,
            needs_refactor: true,
            needs_derivative_seed: true,
            cache: crate::mna::SolverCache::default(),
            time: Seconds(0.0),
            probes: alloc::vec::Vec::new(),
        };
        sim.persist_blown();
        sim
    }

    /// Runs a DC solve, treating capacitors as open and inductors as wires.
    pub fn solve(&mut self) {
        self.analysis = self.circuit.solve();
        self.dirty = false;
        self.persist_blown();
    }

    /// Sets the integration method for capacitors and inductors.
    pub fn with_integrator(mut self, integrator: Integrator) -> Self {
        if self.integrator != integrator {
            self.integrator = integrator;
            self.needs_derivative_seed = true;
        }
        self
    }

    /// The circuit as it currently stands (including blown bulbs).
    pub fn circuit(&self) -> &Circuit {
        &self.circuit
    }

    /// The current simulation time.
    pub fn time(&self) -> Seconds {
        self.time
    }

    /// Adds a probe and returns its ID.
    pub fn add_probe(&mut self, probe: Probe, capacity: usize) -> ProbeId {
        let id = ProbeId(self.probes.len());
        self.probes.push(ProbeState {
            probe,
            capacity,
            samples: alloc::vec::Vec::with_capacity(capacity),
            head: 0,
        });
        id
    }

    /// Returns the samples collected by a probe, oldest first.
    pub fn probe_samples(&self, id: ProbeId) -> alloc::vec::Vec<(f64, f64)> {
        if let Some(p) = self.probes.get(id.0) {
            p.to_vec()
        } else {
            alloc::vec::Vec::new()
        }
    }

    fn persist_blown(&mut self) {
        let blown: alloc::vec::Vec<ComponentId> = self.analysis.blown_bulbs().collect();
        for id in blown {
            self.circuit.component_mut(id).blow();
        }
    }

    fn persist_transient_state(&mut self) {
        let Some(sol) = self.analysis.solution() else {
            return;
        };
        for (i, p) in self.circuit.parts.iter_mut().enumerate() {
            match &mut p.component {
                Component::Capacitor { volts, amps, .. } => {
                    if let Some(v) = sol.across[i] {
                        *volts = v;
                    }
                    *amps = sol.currents[i];
                }
                Component::Inductor { volts, amps, .. } => {
                    if let Some(v) = sol.across[i] {
                        *volts = v;
                    }
                    *amps = sol.currents[i];
                }
                Component::TungstenBulb { kelvin, .. } => {
                    if let Some(t) = sol.kelvins[i] {
                        *kelvin = t;
                    }
                }
                _ => {}
            }
        }
    }

    /// Coulomb counting: each battery that runs down loses the charge it
    /// delivered this step (`I · dt`, using the current just solved) and
    /// takes its next EMF and internal resistance from its chemistry.
    fn count_charge(&mut self, dt: f64) {
        let Some(sol) = self.analysis.solution() else {
            return;
        };
        for (i, p) in self.circuit.parts.iter_mut().enumerate() {
            p.component.count_charge(sol.currents[i], dt);
        }
    }

    /// Seeds instantaneous `t+` capacitor currents and inductor voltages once
    /// before the first trapezoidal step (and after any [`CircuitInput`]
    /// discontinuity), when reactive parts are present and `dt` is valid.
    fn maybe_seed_trapezoidal_derivatives(&mut self, dt: f64) {
        if self.integrator != Integrator::Trapezoidal
            || !self.needs_derivative_seed
            || !dt.is_finite()
            || dt <= 0.0
        {
            return;
        }
        let has_reactive = self.circuit.parts.iter().any(|p| {
            matches!(
                p.component,
                Component::Capacitor { .. } | Component::Inductor { .. }
            )
        });
        if has_reactive {
            crate::mna::seed_trapezoidal_derivatives(&mut self.circuit, self.time.0);
        }
        self.needs_derivative_seed = false;
    }

    /// Force a refactor (for testing)
    #[cfg(test)]
    pub fn force_refactor(&mut self) {
        self.needs_refactor = true;
    }
}

impl Simulation for CircuitSim {
    type State = Analysis;
    type Input = CircuitInput;

    fn step(&mut self, dt: Seconds) {
        let has_transients = self.circuit.parts.iter().any(|p| {
            matches!(
                p.component,
                Component::Capacitor { .. }
                    | Component::Inductor { .. }
                    | Component::SignalSource { .. }
            )
        });
        // A filament's resistance follows its temperature, which changes
        // every step: keep solving, and rebuild the matrix each time.
        let has_filament = self
            .circuit
            .parts
            .iter()
            .any(|p| p.component.live_filament_rating().is_some());
        // A battery that runs down changes its EMF and internal resistance
        // as it drains: keep solving, and rebuild the matrix each time.
        let has_cell = self.circuit.has_cells();
        if !self.dirty && !has_transients && !has_filament && !has_cell {
            return;
        }
        if has_filament || has_cell {
            self.needs_refactor = true;
        }
        self.maybe_seed_trapezoidal_derivatives(dt.0);
        let t_eval = self.time.0 + dt.0;
        self.dirty = false;
        self.analysis = crate::mna::analyze_step(
            &self.circuit,
            dt.0,
            self.integrator,
            t_eval,
            &mut self.cache,
            self.needs_refactor,
        );
        self.count_charge(dt.0);
        if let Some(sol) = self.analysis.solution() {
            self.needs_refactor = false;
            self.time = Seconds(t_eval);
            for p in &mut self.probes {
                p.push(t_eval, sample_probe(p.probe, &self.circuit, sol));
            }
        }
        self.persist_blown();
        self.persist_transient_state();
    }

    fn apply(&mut self, input: CircuitInput) {
        self.dirty = true;
        self.needs_derivative_seed = true;
        match input {
            CircuitInput::ToggleSwitch(id) => {
                self.needs_refactor = true;
                self.circuit.toggle_switch(id);
            }
            CircuitInput::SetSwitch(id, closed) => {
                self.needs_refactor = true;
                self.circuit.set_switch(id, closed);
            }
            CircuitInput::SetValue(id, v) => {
                if !matches!(self.circuit.component(id), Component::Battery { .. }) {
                    self.needs_refactor = true;
                }
                self.circuit.component_mut(id).set_value(v);
            }
            CircuitInput::ReplaceBulb(id) => {
                self.needs_refactor = true;
                self.circuit.replace_bulb(id);
            }
        }
    }

    fn state(&self) -> &Analysis {
        &self.analysis
    }
}

/// What a probe reads from a solved circuit: a node voltage, a current, a
/// capacitor's charge (`q = C · V`), or a battery's state of charge.
fn sample_probe(probe: Probe, circuit: &Circuit, sol: &crate::solution::Solution) -> f64 {
    match probe {
        Probe::NodeVoltage(n) => sol.node_voltages[n.0].unwrap_or(0.0),
        Probe::Current(c) => sol.currents[c.0],
        Probe::Charge(c) => {
            let c_val = match circuit.component(c) {
                Component::Capacitor { farads, .. } => *farads,
                _ => 0.0,
            };
            c_val * sol.voltage_across(c).unwrap_or(0.0)
        }
        Probe::StateOfCharge(c) => circuit.component(c).charge().map_or(0.0, |ch| ch.soc),
    }
}

impl Snapshot for CircuitSim {
    type Snapshot = CircuitSim;

    fn snapshot(&self) -> CircuitSim {
        self.clone()
    }

    fn restore(&mut self, snapshot: &CircuitSim) {
        *self = snapshot.clone();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use simbiguity_core::Seconds;

    /// Verifies bit-identical outputs for the `dirty`-flag cache and EMF-only matrix factorization cache, ensuring optimization does not alter results.
    #[test]
    fn cache_produces_bit_identical_results() {
        let mut c = Circuit::new();
        let (p, m) = (c.node(), c.node());
        let bat = c.add_battery(p, m, 9.0);
        c.add_resistor(p, m, 100.0);

        let mut sim1 = CircuitSim::new(c.clone());
        let mut sim2 = CircuitSim::new(c.clone());

        // Step without changes (dirty flag cache kicks in)
        sim1.step(Seconds(0.1));

        // Force sim2 to re-evaluate by setting dirty and needs_refactor
        sim2.dirty = true;
        sim2.needs_refactor = true;
        sim2.step(Seconds(0.1));

        assert_eq!(sim1.state(), sim2.state());

        // EMF-only cache: change battery voltage
        sim1.apply(CircuitInput::SetValue(bat, 12.0));
        sim1.step(Seconds(0.1));

        // sim2 does the same, but we force needs_refactor to bypass the EMF-only cache
        sim2.apply(CircuitInput::SetValue(bat, 12.0));
        sim2.needs_refactor = true; // force full matrix rebuild
        sim2.step(Seconds(0.1));

        assert_eq!(sim1.state(), sim2.state());
    }

    /// A capacitor's step model is a conductance C/dt, so the matrix depends on
    /// dt. If dt changes, a cached simulation must give exactly what a fresh
    /// simulation (no cache) gives for the same history.
    #[test]
    fn changing_dt_refactors_the_matrix() {
        let build = || {
            let mut c = Circuit::new();
            let (p, mid, m) = (c.node(), c.node(), c.node());
            c.add_battery(p, m, 10.0);
            c.add_resistor(p, mid, 1000.0);
            let cap = c.add_capacitor(mid, m, 0.001);
            (c, cap)
        };
        let (c, cap) = build();
        let mut cached = CircuitSim::new(c);
        cached.step(Seconds(0.1));
        cached.step(Seconds(0.01));
        let v_cached = cached
            .state()
            .solution()
            .unwrap()
            .voltage_across(cap)
            .unwrap();

        let (c2, _) = build();
        let mut fresh = CircuitSim::new(c2);
        fresh.step(Seconds(0.1));
        fresh.force_refactor(); // test-only hook, or rebuild from snapshot; decide at execution
        fresh.step(Seconds(0.01));
        let v_fresh = fresh
            .state()
            .solution()
            .unwrap()
            .voltage_across(cap)
            .unwrap();
        assert_eq!(v_cached.to_bits(), v_fresh.to_bits());
    }

    /// Seeded random-history equivalence test: 500 histories mixing toggles, value changes, EMF changes, capacitors and dt changes.
    #[test]
    fn random_history_equivalence() {
        use simbiguity_core::rng::Rng;
        let mut rng = Rng::new(0x12345678);
        let mut c = Circuit::new();
        let (n0, n1, n2, n3) = (c.node(), c.node(), c.node(), c.node());

        let b1 = c.add_battery(n0, n1, 5.0);
        let r1 = c.add_resistor(n1, n2, 100.0);
        let _c1 = c.add_capacitor(n2, n0, 0.01);
        let _b2 = c.add_battery(n2, n3, 3.0);
        let sw1 = c.add_switch(n3, n0, false);

        let mut cached = CircuitSim::new(c.clone());
        let mut fresh = CircuitSim::new(c.clone());

        for _ in 0..500 {
            if rng.chance(0.2) {
                let v = rng.range(1.0, 10.0);
                cached.apply(CircuitInput::SetValue(b1, v));
                fresh.apply(CircuitInput::SetValue(b1, v));
            }
            if rng.chance(0.2) {
                let v = rng.range(10.0, 500.0);
                cached.apply(CircuitInput::SetValue(r1, v));
                fresh.apply(CircuitInput::SetValue(r1, v));
            }
            if rng.chance(0.1) {
                cached.apply(CircuitInput::ToggleSwitch(sw1));
                fresh.apply(CircuitInput::ToggleSwitch(sw1));
            }
            let dt = if rng.chance(0.5) {
                Seconds(0.1)
            } else {
                Seconds(0.01)
            };
            cached.step(dt);
            fresh.force_refactor();
            fresh.step(dt);

            assert_eq!(
                cached.state(),
                fresh.state(),
                "random history mismatch seed 0x12345678"
            );
        }
    }

    /// Wheatstone EMF factorisation reuse: changing only a battery voltage should reuse the factorisation.
    #[test]
    fn wheatstone_emf_factorisation_reuse() {
        let mut c = Circuit::new();
        let (top, bot, left, right) = (c.node(), c.node(), c.node(), c.node());
        let bat = c.add_battery(bot, top, 10.0);
        c.add_resistor(top, left, 100.0);
        c.add_resistor(top, right, 100.0);
        c.add_resistor(left, bot, 100.0);
        c.add_resistor(right, bot, 100.0);
        c.add_resistor(left, right, 100.0);

        let mut cached = CircuitSim::new(c.clone());
        let mut fresh = CircuitSim::new(c.clone());

        cached.step(Seconds(0.1));
        fresh.step(Seconds(0.1));

        cached.apply(CircuitInput::SetValue(bat, 12.0));
        fresh.apply(CircuitInput::SetValue(bat, 12.0));

        cached.step(Seconds(0.1));
        fresh.force_refactor();
        fresh.step(Seconds(0.1));

        assert_eq!(cached.state(), fresh.state());
    }

    /// Resistance change invalidation: changing a resistor value must force a refactor.
    #[test]
    fn resistance_change_invalidation() {
        let mut c = Circuit::new();
        let (p, m) = (c.node(), c.node());
        c.add_battery(p, m, 10.0);
        let r = c.add_resistor(p, m, 100.0);

        let mut cached = CircuitSim::new(c.clone());
        let mut fresh = CircuitSim::new(c.clone());

        cached.step(Seconds(0.1));
        fresh.step(Seconds(0.1));

        cached.apply(CircuitInput::SetValue(r, 50.0));
        fresh.apply(CircuitInput::SetValue(r, 50.0));

        cached.step(Seconds(0.1));
        fresh.force_refactor();
        fresh.step(Seconds(0.1));

        assert_eq!(cached.state(), fresh.state());
    }

    /// Verifies that the charge probe correctly measures the charge on a capacitor (Q = C * V)
    #[test]
    fn charge_probe_measures_capacitance_times_voltage() {
        let mut c = Circuit::new();
        let (p, m, mid) = (c.node(), c.node(), c.node());
        // 5V battery, 1000 ohm resistor, 1 µF capacitor
        c.add_battery(p, m, 5.0);
        c.add_resistor(p, mid, 1000.0);
        let cap = c.add_capacitor(mid, m, 1e-6);

        let mut sim = CircuitSim::new(c);
        let probe = sim.add_probe(Probe::Charge(cap), 10);

        sim.step(Seconds(0.1));

        let samples = sim.probe_samples(probe);
        let last_val = samples.last().unwrap().1;

        assert!(
            (last_val - 4.95049504950495e-6).abs() < 1e-12,
            "expected ~4.95e-6, got {}",
            last_val
        );
    }

    /// An oscilloscope probe keeps a fixed-size window: once it is full, each
    /// new sample overwrites the oldest one, like a ring. Here a probe holding
    /// 4 samples watches a charging capacitor for 6 steps of 0.25 s. Steps land
    /// at t = 0.25, 0.5, 0.75, 1.0, 1.25 and 1.5 s, so the first two samples
    /// fall off and the probe returns exactly t = 0.75, 1.0, 1.25, 1.5 s,
    /// oldest first. A second probe with room for 10 samples watches the same
    /// node; the small probe's 4 samples must equal the big probe's last 4, so
    /// wrapping around loses old samples but never scrambles or alters them.
    #[test]
    fn probe_ring_buffer_keeps_the_newest_samples_oldest_first() {
        let mut c = Circuit::new();
        let (p, m, mid) = (c.node(), c.node(), c.node());
        c.add_battery(p, m, 5.0);
        c.add_resistor(p, mid, 1.0);
        c.add_capacitor(mid, m, 1.0);

        let mut sim = CircuitSim::new(c);
        let small = sim.add_probe(Probe::NodeVoltage(mid), 4);
        let big = sim.add_probe(Probe::NodeVoltage(mid), 10);
        for _ in 0..6 {
            sim.step(Seconds(0.25));
        }

        let small_samples = sim.probe_samples(small);
        let times: alloc::vec::Vec<f64> = small_samples.iter().map(|s| s.0).collect();
        assert_eq!(times, [0.75, 1.0, 1.25, 1.5]);

        let big_samples = sim.probe_samples(big);
        assert_eq!(big_samples.len(), 6);
        assert_eq!(small_samples, big_samples[2..]);
    }

    /// A torch: a full alkaline AA cell lighting a 1.5 V, 0.75 W bulb.
    fn torch() -> (Circuit, ComponentId, ComponentId) {
        let mut c = Circuit::new();
        let (p, m) = (c.node(), c.node());
        let cell = c.add_cell(p, m, crate::Chemistry::AlkalineAa, 2.5);
        let bulb = c.add_bulb(p, m, 1.5, 0.75);
        (c, cell, bulb)
    }

    /// An ordinary battery (no capacity) behaves exactly as before cells
    /// existed: an hour of steps leaves its current unchanged to the bit.
    #[test]
    fn battery_without_capacity_is_unchanged() {
        let mut c = Circuit::new();
        let (p, m) = (c.node(), c.node());
        let bat = c.add_battery(p, m, 1.5);
        c.add_bulb(p, m, 1.5, 0.75);
        let mut sim = CircuitSim::new(c);
        let before = sim.state().solution().unwrap().currents[bat.0];
        for _ in 0..60 {
            sim.step(Seconds(60.0));
        }
        let after = sim.state().solution().unwrap().currents[bat.0];
        assert!((after - before).abs() <= 1e-12);
    }

    /// As a torch's cell drains, its voltage sags and its resistance rises,
    /// so the bulb's power (`V · I`) is lower at every step than the one
    /// before, until the cell is flat and the bulb is out.
    #[test]
    fn torch_dims_as_its_battery_drains() {
        let (c, cell, bulb) = torch();
        let mut sim = CircuitSim::new(c);
        let power = |sim: &CircuitSim| {
            let sol = sim.state().solution().unwrap();
            sol.currents[bulb.0] * sol.voltage_across(bulb).unwrap_or(0.0).abs()
        };
        // Each step solves first, then counts the charge it used, so the
        // first step still sees a full cell; dimming shows from the next.
        sim.step(Seconds(60.0));
        let mut last = power(&sim);
        let mut steps = 0;
        while !sim.circuit.component(cell).charge().unwrap().is_drained() {
            sim.step(Seconds(60.0));
            let now = power(&sim);
            assert!(now.abs() < last.abs(), "step {steps}: {now} !< {last}");
            last = now;
            steps += 1;
            assert!(steps < 10_000, "never went flat");
        }
        sim.step(Seconds(60.0));
        assert!(power(&sim).abs() <= 1e-12);
    }

    /// The state-of-charge probe draws the discharge curve: it starts below
    /// 1 after the first step and only ever goes down.
    #[test]
    fn state_of_charge_probe_falls_step_by_step() {
        let (c, cell, _) = torch();
        let mut sim = CircuitSim::new(c);
        let probe = sim.add_probe(Probe::StateOfCharge(cell), 100);
        for _ in 0..50 {
            sim.step(Seconds(60.0));
        }
        let samples = sim.probe_samples(probe);
        assert_eq!(samples.len(), 50);
        assert!(samples[0].1 < 1.0);
        assert!(samples.windows(2).all(|w| w[1].1 < w[0].1));
    }

    /// Determinism: snapshot a draining torch, run it on, restore the
    /// snapshot and run the same steps again. Every state matches to the
    /// bit, so undo and replay of a discharge are exact.
    #[test]
    fn discharge_snapshot_restore_replay_is_bit_identical() {
        let (c, _, _) = torch();
        let mut sim = CircuitSim::new(c);
        for _ in 0..30 {
            sim.step(Seconds(60.0));
        }
        let snap = sim.snapshot();
        let mut first = alloc::vec::Vec::new();
        for _ in 0..30 {
            sim.step(Seconds(60.0));
            first.push(sim.clone());
        }
        sim.restore(&snap);
        for expected in &first {
            sim.step(Seconds(60.0));
            assert_eq!(&sim, expected);
        }
    }

    /// Re-applying the already-active integrator leaves `needs_derivative_seed`
    /// untouched so snapshot/restore callers that re-chain `.with_integrator`
    /// remain bit-identical; switching integrators arms derivative seeding.
    #[test]
    fn with_integrator_only_arms_seeding_when_integrator_changes() {
        let mut c = Circuit::new();
        let (p, mid, m) = (c.node(), c.node(), c.node());
        c.add_battery(p, m, 10.0);
        c.add_resistor(p, mid, 20.0);
        c.add_inductor(mid, m, 10e-3);

        let mut sim = CircuitSim::new(c).with_integrator(Integrator::Trapezoidal);
        assert!(sim.needs_derivative_seed);
        sim.step(Seconds(1e-5));
        assert!(!sim.needs_derivative_seed);

        let same = sim.clone().with_integrator(Integrator::Trapezoidal);
        assert!(!same.needs_derivative_seed);

        let switched = sim.with_integrator(Integrator::BackwardEuler);
        assert!(switched.needs_derivative_seed);
    }

    /// `maybe_seed_trapezoidal_derivatives` ignores backward Euler and
    /// non-positive or non-finite time steps without clearing the pending seed
    /// flag, then seeds `Inductor.volts` and clears the flag on a valid
    /// trapezoidal step; `apply` re-arms seeding on a subsequent switch change.
    #[test]
    fn maybe_seed_trapezoidal_derivatives_guards_and_rearms_on_apply() {
        let mut c = Circuit::new();
        let (p, a, b, m) = (c.node(), c.node(), c.node(), c.node());
        c.add_battery(p, m, 10.0);
        let sw = c.add_switch(p, a, true);
        c.add_resistor(a, b, 20.0);
        let ind = c.add_inductor(b, m, 10e-3);

        // Backward Euler leaves seeding untouched.
        let mut be = CircuitSim::new(c.clone()).with_integrator(Integrator::BackwardEuler);
        be.maybe_seed_trapezoidal_derivatives(1e-6);
        assert!(be.needs_derivative_seed);

        // Non-positive and non-finite dt do not consume the seed flag.
        let mut tr = CircuitSim::new(c).with_integrator(Integrator::Trapezoidal);
        tr.maybe_seed_trapezoidal_derivatives(0.0);
        tr.maybe_seed_trapezoidal_derivatives(-1e-6);
        tr.maybe_seed_trapezoidal_derivatives(f64::NAN);
        assert!(tr.needs_derivative_seed);

        // Valid trapezoidal step seeds v_L(0+) = 10 V and clears the flag.
        tr.maybe_seed_trapezoidal_derivatives(1e-6);
        assert!(!tr.needs_derivative_seed);
        let seeded_v = match *tr.circuit().component(ind) {
            Component::Inductor { volts, .. } => volts,
            _ => panic!("expected inductor"),
        };
        assert!((seeded_v - 10.0).abs() < 1e-12, "got {seeded_v}");

        // Applying an input re-arms derivative seeding.
        tr.apply(CircuitInput::SetSwitch(sw, false));
        assert!(tr.needs_derivative_seed);
    }
}
