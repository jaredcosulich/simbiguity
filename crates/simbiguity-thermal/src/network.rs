//! Thermal networks: heat capacities joined by thermal links, stepped in time.
//!
//! A **node** is a lump of stuff at one temperature: a cup of tea, the air in
//! a room, the middle of a wall. Its **heat capacity** `C` (J/K) says how many
//! joules it takes to warm it by one kelvin; a node with `C = 0` holds no heat
//! and simply sits at whatever temperature its neighbours dictate (a surface
//! between two layers of a wall). A **boundary** is a node held at a fixed
//! temperature no matter how much heat flows in or out: the outdoors, a
//! thermostat-controlled radiator.
//!
//! A **link** joins two nodes and carries heat from hot to cold at a rate set
//! by its **conductance** `G` (W/K):
//!
//! | Link | Heat flow `q` (W) | Conductance `G` |
//! |---|---|---|
//! | Conduction through a slab | `k·A·(T₁ − T₂)/L` | `k·A/L` |
//! | Convection (Newton's law of cooling) | `h·A·(T₁ − T₂)` | `h·A` |
//! | Radiation (Stefan–Boltzmann) | `ε·σ·A·(T₁⁴ − T₂⁴)` | `ε·σ·A·(T₁² + T₂²)(T₁ + T₂)` |
//!
//! The radiation row uses the exact factorisation
//! `T₁⁴ − T₂⁴ = (T₁² + T₂²)(T₁ + T₂)(T₁ − T₂)`, so radiation becomes a
//! conductance that depends on the temperatures. Each step evaluates it at
//! the temperatures the step starts from (*linearising* it).
//!
//! ## Stepping: backward Euler
//!
//! Each free node obeys the heat balance
//!
//! ```text
//! C_i · dT_i/dt = P_i + Σ_j G_ij · (T_j − T_i)
//! ```
//!
//! (stored heat changes by what the sources put in plus what flows in from
//! the neighbours). [`ThermalNetwork::try_step`] replaces `dT/dt` with
//! `(T_new − T_old)/dt` and evaluates the right-hand side at the **new**
//! temperatures. That is *backward* (implicit) Euler: it needs a linear
//! solve each step, but it never blows up however stiff the network is: a
//! thin sheet of copper next to a thick brick wall steps happily at the
//! wall's pace. Writing `ΔT = T_new − T_old`, the system solved is
//!
//! ```text
//! (C_i/dt)·ΔT_i + Σ_j G_ij·(ΔT_i − ΔT_j) = P_i + Σ_j G_ij·(T_j − T_i)
//! ```
//!
//! which is exactly the nodal-analysis system the circuits engine solves for
//! a resistor–capacitor network, with temperature in place of voltage.

use alloc::vec::Vec;

use simbiguity_core::{Seconds, Simulation, Snapshot};

use crate::error::{in_range, ThermalError};
pub use crate::laws::{
    celsius_to_kelvin, conduction_watts, fin_efficiency, kelvin_to_celsius, pin_fin_heat_watts,
    pin_fin_tip_kelvin, radiated_watts, FinTip, LinkId, LinkKind, NodeId, ThermalInput,
    ThermalState, STEFAN_BOLTZMANN, ZERO_CELSIUS,
};
use crate::solver::{
    add_in_place, assemble_system, free_slots, scatter, solve_steady_state, Link, Node, Slope,
    ThermalSolverCache, RADIATION_ROUNDS,
};

/// A network of heat capacities joined by conduction, convection and
/// radiation, stepped in time by backward Euler. See the [module
/// docs](self) for the maths.
///
/// ```
/// use simbiguity_thermal::{celsius_to_kelvin, kelvin_to_celsius, LinkKind, ThermalNetwork};
/// use simbiguity_core::{Seconds, Simulation};
///
/// // A cup of tea (300 J/K) cooling into a 20 °C room through 0.5 W/K.
/// let mut net = ThermalNetwork::new();
/// let tea = net.add_mass(300.0, celsius_to_kelvin(80.0)).unwrap();
/// let room = net.add_boundary(celsius_to_kelvin(20.0)).unwrap();
/// net.link(tea, room, LinkKind::Conductance(0.5)).unwrap();
/// for _ in 0..600 {
///     net.step(Seconds(1.0));
/// }
/// // After one time constant (τ = C/G = 600 s) it has lost ~63% of the gap.
/// let t = kelvin_to_celsius(net.temperature(tea).unwrap());
/// assert!((t - 42.07).abs() < 0.05);
/// ```
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ThermalNetwork {
    nodes: Vec<Node>,
    links: Vec<Link>,
    state: ThermalState,
    cache: ThermalSolverCache,
}

impl ThermalNetwork {
    /// An empty network at time zero.
    pub fn new() -> ThermalNetwork {
        ThermalNetwork::default()
    }

    /// Adds a node that stores heat: `capacity` J/K (mass × specific heat;
    /// see [`crate::materials::heat_capacity`]) starting at `kelvin`.
    /// A capacity of 0 makes a massless node, such as a surface between two
    /// layers, that holds no heat of its own.
    pub fn add_mass(&mut self, capacity: f64, kelvin: f64) -> Result<NodeId, ThermalError> {
        in_range(capacity, 0.0, f64::MAX, "heat capacity")?;
        self.push_node(capacity, false, kelvin)
    }

    /// Adds a boundary held at `kelvin` however much heat flows through it:
    /// the outdoors, the ground, a thermostat. Move it later with
    /// [`ThermalInput::SetTemperature`].
    pub fn add_boundary(&mut self, kelvin: f64) -> Result<NodeId, ThermalError> {
        self.push_node(0.0, true, kelvin)
    }

    fn push_node(
        &mut self,
        capacity: f64,
        fixed: bool,
        kelvin: f64,
    ) -> Result<NodeId, ThermalError> {
        in_range(kelvin, 0.0, f64::MAX, "temperature (kelvin)")?;
        self.nodes.push(Node {
            capacity,
            fixed,
            power: 0.0,
        });
        self.state.temperatures.push(kelvin);
        self.cache.invalidate();
        Ok(NodeId(self.nodes.len() - 1))
    }

    /// Joins nodes `a` and `b` with a link of the given kind. Heat flows
    /// reported for it are positive from `a` to `b`.
    pub fn link(&mut self, a: NodeId, b: NodeId, kind: LinkKind) -> Result<LinkId, ThermalError> {
        self.check_node(a)?;
        self.check_node(b)?;
        if a == b {
            return Err(ThermalError::SelfLink);
        }
        let kind = kind.validate()?;
        self.links.push(Link {
            a: a.0,
            b: b.0,
            kind,
        });
        let ta = self.state.temperatures[a.0];
        let tb = self.state.temperatures[b.0];
        self.state.flows.push(kind.heat_flow(ta, tb));
        self.cache.invalidate();
        Ok(LinkId(self.links.len() - 1))
    }

    fn check_node(&self, node: NodeId) -> Result<usize, ThermalError> {
        if node.0 < self.nodes.len() {
            Ok(node.0)
        } else {
            Err(ThermalError::UnknownId)
        }
    }

    fn check_link(&self, link: LinkId) -> Result<usize, ThermalError> {
        if link.0 < self.links.len() {
            Ok(link.0)
        } else {
            Err(ThermalError::UnknownId)
        }
    }

    /// Sets the heating power poured into `node`, W.
    pub fn set_power(&mut self, node: NodeId, watts: f64) -> Result<(), ThermalError> {
        let i = self.check_node(node)?;
        in_range(watts, f64::MIN, f64::MAX, "power")?;
        self.nodes[i].power = watts;
        Ok(())
    }

    /// Sets `node`'s temperature, K.
    pub fn set_temperature(&mut self, node: NodeId, kelvin: f64) -> Result<(), ThermalError> {
        let i = self.check_node(node)?;
        in_range(kelvin, 0.0, f64::MAX, "temperature (kelvin)")?;
        self.state.temperatures[i] = kelvin;
        self.refresh_flows();
        Ok(())
    }

    /// Replaces how `link` carries heat.
    pub fn set_link(&mut self, link: LinkId, kind: LinkKind) -> Result<(), ThermalError> {
        let i = self.check_link(link)?;
        self.links[i].kind = kind.validate()?;
        self.cache.invalidate();
        self.refresh_flows();
        Ok(())
    }

    /// `node`'s temperature, K.
    pub fn temperature(&self, node: NodeId) -> Result<f64, ThermalError> {
        Ok(self.state.temperatures[self.check_node(node)?])
    }

    /// The heat flow through `link` from its first node to its second, W.
    pub fn flow(&self, link: LinkId) -> Result<f64, ThermalError> {
        Ok(self.state.flows[self.check_link(link)?])
    }

    /// `node`'s heat capacity in J/K (its "capacitance" in the circuit
    /// analogy), or `None` for a boundary, which acts like a battery holding
    /// its temperature fixed.
    pub fn capacity(&self, node: NodeId) -> Result<Option<f64>, ThermalError> {
        let n = self.nodes[self.check_node(node)?];
        Ok(if n.fixed { None } else { Some(n.capacity) })
    }

    /// The heating power poured into `node`, W (a current source in the
    /// circuit analogy).
    pub fn power(&self, node: NodeId) -> Result<f64, ThermalError> {
        Ok(self.nodes[self.check_node(node)?].power)
    }

    /// `link`'s conductance at the current temperatures, W/K; its thermal
    /// resistance (a resistor in the circuit analogy) is the reciprocal.
    pub fn conductance(&self, link: LinkId) -> Result<f64, ThermalError> {
        let l = self.links[self.check_link(link)?];
        let temps = &self.state.temperatures;
        Ok(l.kind.conductance(temps[l.a], temps[l.b]))
    }

    /// Simulated time since the network was built, s.
    pub fn time(&self) -> f64 {
        self.state.time
    }

    /// Number of nodes (masses and boundaries).
    pub fn node_count(&self) -> usize {
        self.nodes.len()
    }

    /// Number of links.
    pub fn link_count(&self) -> usize {
        self.links.len()
    }

    /// The heat stored in the free (non-boundary) nodes, `Σ C_i·T_i` in
    /// joules measured from absolute zero. In a network with no sources and
    /// no boundaries this never changes: heat moves around but is never
    /// made or destroyed.
    pub fn stored_energy(&self) -> f64 {
        self.nodes
            .iter()
            .zip(&self.state.temperatures)
            .filter(|(n, _)| !n.fixed)
            .map(|(n, t)| n.capacity * t)
            .sum()
    }

    fn refresh_flows(&mut self) {
        let temps = &self.state.temperatures;
        for (flow, l) in self.state.flows.iter_mut().zip(&self.links) {
            *flow = l.kind.heat_flow(temps[l.a], temps[l.b]);
        }
    }

    /// Replaces all node temperatures in one pass and refreshes every link flow.
    pub(crate) fn apply_temperatures(&mut self, temps: Vec<f64>) {
        self.state.temperatures = temps;
        self.refresh_flows();
    }

    /// Whether any node is free to change temperature (not a boundary).
    fn has_free_nodes(&self) -> bool {
        self.nodes.iter().any(|n| !n.fixed)
    }

    /// Whether any link radiates, which makes the steady state nonlinear.
    fn has_radiation(&self) -> bool {
        self.links
            .iter()
            .any(|l| matches!(l.kind, LinkKind::Radiation { .. }))
    }

    /// Solves for the change `ΔT` of every free node, given each node's
    /// storage term `C/dt`, the temperatures `temps` the flows are evaluated
    /// at, and which slope to stamp.
    fn solve_change(
        &mut self,
        storage: f64,
        temps: &[f64],
        slope: Slope,
    ) -> Result<Vec<f64>, ThermalError> {
        let (slot, n) = free_slots(&self.nodes);
        let (a, b) = assemble_system(&self.nodes, &self.links, &slot, n, storage, temps, slope);
        let delta = self.cache.solve_cached(&a, &b)?;
        Ok(scatter(&slot, &delta))
    }

    /// Advances the network by `dt` seconds with one backward-Euler step,
    /// or explains why it could not (the temperatures are then unchanged).
    pub fn try_step(&mut self, dt: Seconds) -> Result<(), ThermalError> {
        let dt = in_range(dt.get(), f64::MIN_POSITIVE, f64::MAX, "time step")?;
        if self.has_free_nodes() {
            let temps = self.state.temperatures.clone();
            let delta = self.solve_change(1.0 / dt, &temps, Slope::Conductance)?;
            add_in_place(&mut self.state.temperatures, &delta);
        }
        self.state.time += dt;
        self.refresh_flows();
        Ok(())
    }

    /// The temperatures the network would settle to if left forever with
    /// its current sources and boundaries, K, without changing it.
    ///
    /// With no radiation links this is one linear solve, like the DC
    /// operating point of a circuit. Radiation makes it nonlinear, so it
    /// takes a fixed number of Newton rounds, each following the tangent of
    /// every `T⁴` curve from the latest estimate (fixed, not "until close",
    /// so the answer is bit-identical everywhere). Needs at least one boundary reachable from
    /// every free node: a closed box has no unique resting temperature
    /// without knowing its energy, and is reported as a solve error.
    pub fn steady_state(&self) -> Result<Vec<f64>, ThermalError> {
        if !self.has_free_nodes() {
            return Ok(self.state.temperatures.clone());
        }
        let rounds = if self.has_radiation() {
            RADIATION_ROUNDS
        } else {
            1
        };
        solve_steady_state(
            &self.nodes,
            &self.links,
            &self.state.temperatures,
            rounds,
            &self.cache,
        )
    }
}

impl Simulation for ThermalNetwork {
    type State = ThermalState;
    type Input = ThermalInput;

    /// One backward-Euler step; a failure is recorded in
    /// [`ThermalState::last_error`] and leaves the temperatures unchanged.
    fn step(&mut self, dt: Seconds) {
        self.state.last_error = self.try_step(dt).err();
    }

    fn apply(&mut self, input: ThermalInput) {
        let result = match input {
            ThermalInput::SetPower { node, watts } => self.set_power(node, watts),
            ThermalInput::SetTemperature { node, kelvin } => self.set_temperature(node, kelvin),
            ThermalInput::SetLink { link, kind } => self.set_link(link, kind),
        };
        self.state.last_error = result.err();
    }

    fn state(&self) -> &ThermalState {
        &self.state
    }
}

impl Snapshot for ThermalNetwork {
    type Snapshot = ThermalNetwork;

    fn snapshot(&self) -> ThermalNetwork {
        self.clone()
    }

    fn restore(&mut self, snapshot: &ThermalNetwork) {
        *self = snapshot.clone();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    /// The exact answer for a single mass cooling through one conductance:
    /// `T(t) = T_room + (T_0 − T_room)·e^(−t/τ)` with `τ = C/G`.
    fn exact_cooling(t0: f64, room: f64, tau: f64, t: f64) -> f64 {
        room + (t0 - room) * exp_series(-t / tau)
    }

    /// Reference radiating block: 1000 J/K black body (`ε = 1`, `A = 0.01 m²`)
    /// starting at 1000 K (`k = ε·σ·A/C`).
    const RADIATING_BLOCK_CAPACITY: f64 = 1000.0;
    const RADIATING_BLOCK_T0: f64 = 1000.0;
    const RADIATING_BLOCK_AREA: f64 = 0.01;
    const RADIATING_BLOCK_K: f64 =
        STEFAN_BOLTZMANN * RADIATING_BLOCK_AREA / RADIATING_BLOCK_CAPACITY;

    /// Antiderivative `F(T) = [ln((T − T_e)/(T + T_e)) − 2·atan(T/T_e)] / (4·T_e³)`
    /// for the lumped Stefan–Boltzmann cooling ODE `dT/dt = −k·(T⁴ − T_e⁴)`
    /// (Incropera et al., 6th ed., §5.3, Eq. 5.18).
    fn radiative_cooling_antiderivative(t: f64, te: f64) -> f64 {
        (((t - te) / (t + te)).ln() - 2.0 * (t / te).atan()) / (4.0 * te * te * te)
    }

    /// Vacuum limit (`T_e → 0`) of lumped Stefan–Boltzmann cooling:
    /// `T(t) = T₀·(1 + 3·k·T₀³·t)^(−1/3)`.
    fn vacuum_radiative_cooling(t0: f64, k: f64, t: f64) -> f64 {
        t0 / (1.0 + 3.0 * k * t0 * t0 * t0 * t).cbrt()
    }

    /// Closed-form elapsed time for lumped Stefan–Boltzmann cooling from `t0`
    /// down to `target` against environment `te`: `t = (F(T₀) − F(target)) / k`.
    fn exact_radiative_cooling_time(t0: f64, te: f64, k: f64, target: f64) -> f64 {
        (radiative_cooling_antiderivative(t0, te) - radiative_cooling_antiderivative(target, te))
            / k
    }

    /// Closed-form lumped Stefan–Boltzmann cooling temperature `T(t)` for
    /// `dT/dt = −k·(T⁴ − T_e⁴)` with `k = ε·σ·A/C` (Incropera et al., 6th ed.,
    /// §5.3, Eq. 5.18), inverting `k·t = F(T₀) − F(T)` by 200 deterministic
    /// bisection iterations on `[T_e, T₀]`.
    fn exact_radiative_cooling(t0: f64, te: f64, k: f64, t: f64) -> f64 {
        if t == 0.0 {
            return t0;
        }
        if te <= 0.0 {
            return vacuum_radiative_cooling(t0, k, t);
        }
        let target = radiative_cooling_antiderivative(t0, te) - k * t;
        let mut lo = te;
        let mut hi = t0;
        for _ in 0..200 {
            let mid = 0.5 * (lo + hi);
            if mid <= te || radiative_cooling_antiderivative(mid, te) < target {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        0.5 * (lo + hi)
    }

    /// A 1000 J/K black body (`ε = 1`, `A = 0.01 m²`) starting at 1000 K and
    /// radiating to a fixed boundary at `te` kelvin.
    fn radiating_block_network(te: f64) -> (ThermalNetwork, NodeId) {
        let mut net = ThermalNetwork::new();
        let block = net
            .add_mass(RADIATING_BLOCK_CAPACITY, RADIATING_BLOCK_T0)
            .unwrap();
        let env = net.add_boundary(te).unwrap();
        net.link(
            block,
            env,
            LinkKind::Radiation {
                emissivity: 1.0,
                area: RADIATING_BLOCK_AREA,
            },
        )
        .unwrap();
        (net, block)
    }

    /// The radiating block's temperature in kelvin after `seconds` stepped at `dt`.
    fn radiating_block_after(te: f64, seconds: f64, dt: f64) -> f64 {
        let (mut net, block) = radiating_block_network(te);
        let steps = (seconds / dt).round() as usize;
        for _ in 0..steps {
            net.try_step(Seconds(dt)).unwrap();
        }
        net.temperature(block).unwrap()
    }

    /// `e^x` from its Taylor series (the engine has no `libm`); accurate to
    /// the last bit for the small `|x|` these tests use.
    fn exp_series(x: f64) -> f64 {
        let mut term = 1.0;
        let mut sum = 1.0;
        for k in 1..60 {
            term *= x / k as f64;
            sum += term;
        }
        sum
    }

    /// A cup of tea (300 J/K at 80 °C) joined to a 20 °C room by 0.5 W/K:
    /// time constant τ = 300 / 0.5 = 600 s.
    fn tea_network() -> (ThermalNetwork, NodeId, LinkId) {
        let mut net = ThermalNetwork::new();
        let tea = net.add_mass(300.0, celsius_to_kelvin(80.0)).unwrap();
        let room = net.add_boundary(celsius_to_kelvin(20.0)).unwrap();
        let link = net.link(tea, room, LinkKind::Conductance(0.5)).unwrap();
        (net, tea, link)
    }

    /// The tea's temperature in °C after `seconds` stepped at `dt`.
    fn tea_after(seconds: f64, dt: f64) -> f64 {
        let (mut net, tea, _) = tea_network();
        let steps = (seconds / dt).round() as usize;
        for _ in 0..steps {
            net.try_step(Seconds(dt)).unwrap();
        }
        kelvin_to_celsius(net.temperature(tea).unwrap())
    }

    // ---- The plan's acceptance values -------------------------------------

    /// Newton's law of cooling: after one time constant (τ = C/G = 600 s)
    /// the tea has lost 1 − 1/e ≈ 63% of its 60 K lead over the room, so it
    /// reads 20 + 60/e ≈ 42.07 °C. Backward Euler with 1 s steps lands
    /// within 0.05 K of that.
    #[test]
    fn tea_cools_to_forty_two_degrees_after_one_time_constant() {
        let t = tea_after(600.0, 1.0);
        assert!((t - 42.07).abs() < 0.05, "tea at {t} °C");
        assert!((exact_cooling(80.0, 20.0, 600.0, 600.0) - 42.073).abs() < 1e-3);
    }

    /// Backward Euler is *first order*: its error is proportional to the
    /// step. So doubling the step from 1 s to 2 s should double the error
    /// against the exact exponential: the ratio of errors is about 2.
    #[test]
    fn cooling_converges_to_the_exact_exponential_as_dt_shrinks() {
        let exact = exact_cooling(80.0, 20.0, 600.0, 600.0);
        let coarse = (tea_after(600.0, 2.0) - exact).abs();
        let fine = (tea_after(600.0, 1.0) - exact).abs();
        let ratio = coarse / fine;
        assert!((ratio - 2.0).abs() < 0.1, "error ratio {ratio}");
    }

    /// Lumped Stefan–Boltzmann radiative cooling (Incropera et al., 6th ed.,
    /// §5.3, Eq. 5.18): a 1000 J/K black body (ε = 1, A = 0.01 m²) cooling
    /// from 1000 K in a 300 K room follows `k·t = F(T₀) − F(T)` within 0.05 K
    /// at 600 s, 1800 s and 3600 s when stepped at dt = 1 s.
    #[test]
    fn radiating_block_cools_as_the_lumped_stefan_boltzmann_solution() {
        let (mut net, block) = radiating_block_network(300.0);
        let checkpoints = [
            (600usize, 792.869_f64),
            (1800usize, 631.245_f64),
            (3600usize, 527.799_f64),
        ];
        assert_eq!(
            exact_radiative_cooling(RADIATING_BLOCK_T0, 300.0, RADIATING_BLOCK_K, 0.0),
            RADIATING_BLOCK_T0
        );
        let mut elapsed = 0usize;
        for (target_s, expected_k) in checkpoints {
            for _ in elapsed..target_s {
                net.try_step(Seconds(1.0)).unwrap();
            }
            elapsed = target_s;
            let simulated = net.temperature(block).unwrap();
            let exact = exact_radiative_cooling(
                RADIATING_BLOCK_T0,
                300.0,
                RADIATING_BLOCK_K,
                target_s as f64,
            );
            std::println!(
                "t={target_s} s: sim={simulated:.3} K, exact={exact:.3} K, err={:+.4} K",
                simulated - exact
            );
            assert!(
                (exact - expected_k).abs() < 1e-3,
                "closed form at {target_s} s: {exact:.4} K vs {expected_k} K"
            );
            assert!(
                (simulated - exact).abs() < 0.05,
                "at {target_s} s: sim {simulated:.4} K vs exact {exact:.4} K"
            );
            assert!(
                (simulated - expected_k).abs() < 0.05,
                "at {target_s} s: sim {simulated:.4} K vs expected {expected_k} K"
            );
        }
    }

    /// The secant-linearised backward-Euler step (`Slope::Conductance`) on a
    /// nonlinear `T⁴` radiation link is first-order in `dt`: halving `dt`
    /// halves the error against the exact Eq. 5.18 curve at t = 1800 s, so
    /// `error(dt = 2 s) / error(dt = 1 s)` lands within `2.0 ± 0.15`.
    #[test]
    fn radiative_cooling_converges_at_first_order() {
        let exact = exact_radiative_cooling(RADIATING_BLOCK_T0, 300.0, RADIATING_BLOCK_K, 1800.0);
        let err_for = |dt: f64| {
            let sim = radiating_block_after(300.0, 1800.0, dt);
            let err = (sim - exact).abs();
            std::println!("dt={dt:>4.1} s: sim={sim:.4} K, exact={exact:.4} K, |err|={err:.5} K");
            err
        };
        let err_10 = err_for(10.0);
        let err_5 = err_for(5.0);
        let err_2 = err_for(2.0);
        let err_1 = err_for(1.0);
        assert!(err_10 > err_5 && err_5 > err_2 && err_2 > err_1);
        let ratio_10_5 = err_10 / err_5;
        let ratio_2_1 = err_2 / err_1;
        assert!(
            (ratio_10_5 - 2.0).abs() < 0.15,
            "error(10 s) / error(5 s) = {ratio_10_5:.4}"
        );
        assert!(
            (ratio_2_1 - 2.0).abs() < 0.15,
            "error(2 s) / error(1 s) = {ratio_2_1:.4}"
        );
    }

    /// In near-vacuum (`T_e = 3 K`, where `T_e⁴` is ~1e-10 of `T⁴`), lumped
    /// radiative cooling reduces to the cube-root law
    /// `T(t) = T₀·(1 + 3·k·T₀³·t)^(−1/3)`, reaching 626.739 K at t = 1800 s.
    #[test]
    fn radiating_block_in_near_vacuum_follows_the_cube_root_law() {
        let cube_root = vacuum_radiative_cooling(RADIATING_BLOCK_T0, RADIATING_BLOCK_K, 1800.0);
        assert_eq!(
            exact_radiative_cooling(RADIATING_BLOCK_T0, 0.0, RADIATING_BLOCK_K, 1800.0),
            cube_root
        );
        let exact_3k = exact_radiative_cooling(RADIATING_BLOCK_T0, 3.0, RADIATING_BLOCK_K, 1800.0);
        let simulated = radiating_block_after(3.0, 1800.0, 1.0);
        std::println!(
            "near-vacuum (3 K) at 1800 s: sim={simulated:.3} K, cube_root={cube_root:.3} K, err={:+.4} K",
            simulated - cube_root
        );
        assert!(
            (cube_root - 626.739).abs() < 1e-3,
            "cube-root closed form: {cube_root:.4} K"
        );
        assert!(
            (exact_3k - cube_root).abs() < 1e-6,
            "Eq. 5.18 at 3 K ({exact_3k:.6} K) vs vacuum limit ({cube_root:.6} K)"
        );
        assert!(
            (simulated - cube_root).abs() < 0.05,
            "near-vacuum sim {simulated:.4} K vs cube-root {cube_root:.4} K"
        );
        assert!(
            (simulated - 626.739).abs() < 0.05,
            "near-vacuum sim {simulated:.4} K vs 626.739 K"
        );
    }

    /// Stepping at dt = 1 s until the 1000 K radiating block crosses 500 K
    /// and linearly interpolating between the straddling steps matches the
    /// closed-form Eq. 5.18 crossing time of 4397.9 s within 2 s.
    #[test]
    fn time_to_cool_to_500_k_matches_the_closed_form() {
        let te = 300.0_f64;
        let target = 500.0_f64;
        let exact_time =
            exact_radiative_cooling_time(RADIATING_BLOCK_T0, te, RADIATING_BLOCK_K, target);

        let (mut net, block) = radiating_block_network(te);
        let dt = 1.0_f64;
        let mut prev_t = net.temperature(block).unwrap();
        let mut prev_time = 0.0_f64;
        let mut steps = 0usize;
        while net.temperature(block).unwrap() > target {
            prev_t = net.temperature(block).unwrap();
            prev_time = net.time();
            net.try_step(Seconds(dt)).unwrap();
            steps += 1;
            assert!(steps < 20_000, "block failed to cool to {target} K");
        }
        let cur_t = net.temperature(block).unwrap();
        let frac = (prev_t - target) / (prev_t - cur_t);
        let crossing_time = prev_time + frac * dt;
        std::println!(
            "500 K crossing: sim={crossing_time:.2} s, exact={exact_time:.2} s, err={:+.3} s",
            crossing_time - exact_time
        );
        assert!(
            (exact_time - 4397.9).abs() < 0.1,
            "closed-form 500 K crossing: {exact_time:.3} s"
        );
        assert!(
            (crossing_time - exact_time).abs() < 2.0,
            "500 K crossing {crossing_time:.3} s vs exact {exact_time:.3} s"
        );
        assert!(
            (crossing_time - 4397.9).abs() < 2.0,
            "500 K crossing {crossing_time:.3} s vs 4397.9 s"
        );
    }

    /// Heating with no losses is pure storage: 1 kW for 60 s pours 60 kJ
    /// into a kilogram of water (c = 4186 J/(kg·K)), warming it by
    /// ΔT = P·t/(m·c) = 60 000 / 4186 ≈ 14.33 K, whatever the step size.
    #[test]
    fn kilowatt_heater_warms_a_kilogram_of_water() {
        let mut net = ThermalNetwork::new();
        let water = net.add_mass(4186.0, 293.15).unwrap();
        net.set_power(water, 1000.0).unwrap();
        for _ in 0..60 {
            net.try_step(Seconds(1.0)).unwrap();
        }
        let rise = net.temperature(water).unwrap() - 293.15;
        assert!((rise - 14.33).abs() < 0.01, "rose {rise} K");
    }

    /// Layers in series add their thermal resistances, exactly like
    /// resistors: 20 cm of brick (R = 0.2/(0.72×10) = 0.02778 K/W) plus
    /// 2 cm of plaster (R = 0.02/(0.5×10) = 0.004 K/W) make 0.03178 K/W, so
    /// 20 K drives 20/0.03178 ≈ 629.4 W through both. The massless node
    /// between them settles wherever the two flows match.
    #[test]
    fn two_layer_wall_conducts_like_resistors_in_series() {
        let mut net = ThermalNetwork::new();
        let inside = net.add_boundary(293.15).unwrap();
        let between = net.add_mass(0.0, 283.15).unwrap();
        let outside = net.add_boundary(273.15).unwrap();
        let plaster = net
            .link(
                inside,
                between,
                LinkKind::Conduction {
                    conductivity: 0.5,
                    area: 10.0,
                    thickness: 0.02,
                },
            )
            .unwrap();
        let brick = net
            .link(
                between,
                outside,
                LinkKind::Conduction {
                    conductivity: 0.72,
                    area: 10.0,
                    thickness: 0.2,
                },
            )
            .unwrap();
        net.try_step(Seconds(1.0)).unwrap();
        let q = net.flow(plaster).unwrap();
        assert!((q - 629.4).abs() < 0.1, "{q} W");
        assert!((net.flow(brick).unwrap() - q).abs() < 1e-9);
    }

    /// Heat is never made or destroyed: three masses at different
    /// temperatures, joined to each other but to no boundary or source,
    /// share their heat while the total `Σ C·T` stays the same to within
    /// 1e-9 J after 100 steps.
    #[test]
    fn energy_is_conserved_in_a_closed_network() {
        let mut net = ThermalNetwork::new();
        let a = net.add_mass(10.0, 350.0).unwrap();
        let b = net.add_mass(20.0, 300.0).unwrap();
        let c = net.add_mass(5.0, 280.0).unwrap();
        net.link(a, b, LinkKind::Conductance(0.3)).unwrap();
        net.link(b, c, LinkKind::Conductance(0.1)).unwrap();
        net.link(
            a,
            c,
            LinkKind::Radiation {
                emissivity: 0.9,
                area: 0.01,
            },
        )
        .unwrap();
        let before = net.stored_energy();
        for _ in 0..100 {
            net.try_step(Seconds(1.0)).unwrap();
        }
        let drift = net.stored_energy() - before;
        assert!(drift.abs() < 1e-9, "drifted {drift} J");
        assert!(net.temperature(a).unwrap() < 350.0);
    }

    /// Determinism: snapshot a network, run it on, restore and run the same
    /// steps again; every temperature and flow comes out bit-for-bit equal.
    /// Puzzle checking, undo and replay all rely on this.
    #[test]
    fn thermal_snapshot_restore_replay_is_bit_identical() {
        let (mut net, tea, _) = tea_network();
        let room = NodeId(1);
        net.link(
            tea,
            room,
            LinkKind::Radiation {
                emissivity: 0.95,
                area: 0.01,
            },
        )
        .unwrap();
        for _ in 0..50 {
            net.step(Seconds(0.5));
        }
        let saved = net.snapshot();
        let run = |net: &mut ThermalNetwork| {
            for _ in 0..200 {
                net.step(Seconds(0.5));
            }
            net.state().clone()
        };
        let first = run(&mut net);
        net.restore(&saved);
        let second = run(&mut net);
        let bits = |s: &ThermalState| -> Vec<u64> {
            s.temperatures
                .iter()
                .chain(&s.flows)
                .chain(core::iter::once(&s.time))
                .map(|x| x.to_bits())
                .collect()
        };
        assert_eq!(bits(&first), bits(&second));
    }

    /// The assembled system for the tea: one unknown, whose diagonal is
    /// C/dt + G = 300 + 0.5 for a 1 s step, and whose right-hand side is the
    /// flow out to the room, −G·(T_tea − T_room) = −30 W.
    #[test]
    fn assemble_builds_the_tea_heat_balance() {
        let (net, _, _) = tea_network();
        let (slot, n) = free_slots(&net.nodes);
        assert_eq!((slot.clone(), n), (vec![Some(0), None], 1));
        let (a, b) = assemble_system(
            &net.nodes,
            &net.links,
            &slot,
            n,
            1.0,
            &net.state.temperatures,
            Slope::Conductance,
        );
        let csc = a.to_csc();
        assert!((csc.values[0] - 300.5).abs() < 1e-12);
        assert!((b[0] + 30.0).abs() < 1e-9);
    }

    /// Only links of the radiation kind make the steady state nonlinear,
    /// and a network of boundaries alone has nothing free to solve for.
    #[test]
    fn network_reports_radiation_and_free_nodes() {
        let (mut net, tea, _) = tea_network();
        assert!(net.has_free_nodes());
        assert!(!net.has_radiation());
        let room = NodeId(1);
        net.link(
            tea,
            room,
            LinkKind::Radiation {
                emissivity: 0.9,
                area: 0.01,
            },
        )
        .unwrap();
        assert!(net.has_radiation());
        let mut walls = ThermalNetwork::new();
        walls.add_boundary(300.0).unwrap();
        assert!(!walls.has_free_nodes());
    }

    // ---- Building and stepping ---------------------------------------------

    /// A link must join two different nodes that the network handed out;
    /// anything else is refused with a reason.
    #[test]
    fn links_to_unknown_or_same_nodes_are_refused() {
        let (mut net, tea, link) = tea_network();
        let g = LinkKind::Conductance(1.0);
        assert_eq!(net.link(tea, tea, g), Err(ThermalError::SelfLink));
        assert_eq!(net.link(tea, NodeId(9), g), Err(ThermalError::UnknownId));
        assert_eq!(net.flow(LinkId(9)), Err(ThermalError::UnknownId));
        assert_eq!(net.set_link(LinkId(9), g), Err(ThermalError::UnknownId));
        assert_eq!(net.temperature(NodeId(9)), Err(ThermalError::UnknownId));
        assert_eq!((net.node_count(), net.link_count()), (2, 1));
        assert!(net.flow(link).is_ok());
    }

    /// Temperatures are absolute: a negative kelvin or a NaN heat capacity
    /// is refused before it can enter the network.
    #[test]
    fn impossible_nodes_are_refused() {
        let mut net = ThermalNetwork::new();
        assert_eq!(
            net.add_boundary(-1.0),
            Err(ThermalError::InvalidParameter("temperature (kelvin)"))
        );
        assert_eq!(
            net.add_mass(f64::NAN, 300.0),
            Err(ThermalError::InvalidParameter("heat capacity"))
        );
        assert_eq!(net.node_count(), 0);
    }

    /// A massless node with no links has nothing to pin its temperature
    /// down, so the step's equations have no unique answer. The step is
    /// refused with a solve error and leaves every temperature and the
    /// clock exactly as they were.
    #[test]
    fn floating_massless_node_fails_the_step_and_changes_nothing() {
        let mut net = ThermalNetwork::new();
        let lone = net.add_mass(0.0, 300.0).unwrap();
        let before = net.clone();
        assert!(matches!(
            net.try_step(Seconds(1.0)),
            Err(ThermalError::Solve(_))
        ));
        assert_eq!(net, before);
        net.step(Seconds(1.0));
        assert!(matches!(
            net.state().last_error,
            Some(ThermalError::Solve(_))
        ));
        assert_eq!(net.temperature(lone), Ok(300.0));
    }

    /// The time step must be a positive number; zero is refused.
    #[test]
    fn zero_time_step_is_refused() {
        let (mut net, _, _) = tea_network();
        assert_eq!(
            net.try_step(Seconds(0.0)),
            Err(ThermalError::InvalidParameter("time step"))
        );
        assert_eq!(net.time(), 0.0);
    }

    /// Backward Euler is unconditionally stable: a thin copper sheet (tiny
    /// heat capacity, huge conductance) next to a brick wall, stepped at a
    /// whole hour, stays between the two starting temperatures instead of
    /// oscillating off to infinity as forward Euler would.
    #[test]
    fn stiff_network_steps_stably_with_a_huge_step() {
        let mut net = ThermalNetwork::new();
        let copper = net.add_mass(1.0, 350.0).unwrap();
        let wall = net.add_mass(1e6, 290.0).unwrap();
        let outside = net.add_boundary(280.0).unwrap();
        net.link(copper, wall, LinkKind::Conductance(1000.0))
            .unwrap();
        net.link(wall, outside, LinkKind::Conductance(5.0)).unwrap();
        for _ in 0..24 {
            net.try_step(Seconds(3600.0)).unwrap();
            let t = net.temperature(copper).unwrap();
            assert!((280.0..=350.0).contains(&t), "copper at {t} K");
        }
        assert!((net.time() - 86_400.0).abs() < 1e-9);
    }

    /// Inputs from outside change the network: power on a node, a new
    /// temperature, a new link kind. A bad input is recorded in
    /// `last_error` and the next good one clears it.
    #[test]
    fn inputs_apply_and_record_errors() {
        let (mut net, tea, link) = tea_network();
        net.apply(ThermalInput::SetPower {
            node: tea,
            watts: 12.0,
        });
        assert_eq!(net.power(tea), Ok(12.0));
        net.apply(ThermalInput::SetTemperature {
            node: tea,
            kelvin: 330.0,
        });
        assert_eq!(net.temperature(tea), Ok(330.0));
        assert!((net.flow(link).unwrap() - 0.5 * (330.0 - 293.15)).abs() < 1e-9);
        net.apply(ThermalInput::SetLink {
            link,
            kind: LinkKind::Conductance(2.0),
        });
        assert_eq!(net.conductance(link), Ok(2.0));
        net.apply(ThermalInput::SetPower {
            node: NodeId(7),
            watts: 1.0,
        });
        assert_eq!(net.state().last_error, Some(ThermalError::UnknownId));
        net.apply(ThermalInput::SetPower {
            node: tea,
            watts: 0.0,
        });
        assert_eq!(net.state().last_error, None);
    }

    /// Setting a temperature directly pours a fresh cup (80 °C) or moves a
    /// boundary (the outdoors cooling at night), and the link's heat flow
    /// follows at once: 0.5 W/K × (353.15 − 283.15) K = 35 W. A negative
    /// kelvin or an unknown node is refused and changes nothing.
    #[test]
    fn set_temperature_moves_a_node_and_its_flows() {
        let (mut net, tea, link) = tea_network();
        let room = NodeId(1);
        net.set_temperature(room, 283.15).unwrap();
        assert_eq!(net.temperature(room), Ok(283.15));
        assert!((net.flow(link).unwrap() - 35.0).abs() < 1e-9);
        assert_eq!(
            net.set_temperature(tea, -1.0),
            Err(ThermalError::InvalidParameter("temperature (kelvin)"))
        );
        assert_eq!(
            net.set_temperature(NodeId(5), 300.0),
            Err(ThermalError::UnknownId)
        );
        assert_eq!(net.temperature(tea), Ok(353.15));
    }

    /// The circuit analogy's readings: a mass reports its heat capacity
    /// (a capacitor), a boundary reports none (a battery holding its
    /// temperature).
    #[test]
    fn capacity_is_none_for_a_boundary() {
        let (net, tea, _) = tea_network();
        assert_eq!(net.capacity(tea), Ok(Some(300.0)));
        assert_eq!(net.capacity(NodeId(1)), Ok(None));
    }

    /// Stored heat counts only the masses: a boundary is an endless
    /// reservoir and is left out of `Σ C·T`.
    #[test]
    fn stored_energy_counts_masses_only() {
        let (net, _, _) = tea_network();
        assert!((net.stored_energy() - 300.0 * 353.15).abs() < 1e-9);
    }

    // ---- Steady state ------------------------------------------------------

    /// Left forever, the tea ends at room temperature, and asking does not
    /// change the network itself.
    #[test]
    fn steady_state_of_cooling_tea_is_room_temperature() {
        let (net, tea, _) = tea_network();
        let settled = net.steady_state().unwrap();
        assert!((settled[tea.index()] - 293.15).abs() < 1e-9);
        assert_eq!(net.temperature(tea), Ok(353.15));
    }

    /// A 100 W heater in a box losing 4 W/K to a 10 °C outside settles
    /// 100/4 = 25 K warmer: 35 °C, the thermal version of V = I·R.
    #[test]
    fn steady_state_of_heated_box_is_power_times_resistance() {
        let mut net = ThermalNetwork::new();
        let boxed = net.add_mass(1000.0, 283.15).unwrap();
        let outside = net.add_boundary(283.15).unwrap();
        net.link(boxed, outside, LinkKind::Conductance(4.0))
            .unwrap();
        net.set_power(boxed, 100.0).unwrap();
        let settled = net.steady_state().unwrap();
        assert!((kelvin_to_celsius(settled[0]) - 35.0).abs() < 1e-9);
    }

    /// With radiation the balance is nonlinear, but the fixed rounds still
    /// find the temperature where a heated black plate radiates away
    /// exactly what it receives: P = σ·A·(T⁴ − T₀⁴).
    #[test]
    fn steady_state_balances_radiation_with_power() {
        let mut net = ThermalNetwork::new();
        let plate = net.add_mass(50.0, 300.0).unwrap();
        let room = net.add_boundary(300.0).unwrap();
        net.link(
            plate,
            room,
            LinkKind::Radiation {
                emissivity: 1.0,
                area: 0.1,
            },
        )
        .unwrap();
        net.set_power(plate, 200.0).unwrap();
        let t = net.steady_state().unwrap()[0];
        let out = radiated_watts(1.0, 0.1, t) - radiated_watts(1.0, 0.1, 300.0);
        assert!((out - 200.0).abs() < 1e-6, "radiates {out} W at {t} K");
    }

    /// A small, hot radiator (a lamp bulb's worth of power on 1 cm² of black
    /// surface) settles at well over three times the room's absolute
    /// temperature. Re-using the secant conductance as the slope would
    /// overshoot further every round there; Newton's tangents still land
    /// on the exact balance P = σ·A·(T⁴ − T₀⁴).
    #[test]
    fn steady_state_finds_a_radiator_far_hotter_than_its_room() {
        let mut net = ThermalNetwork::new();
        let filament = net.add_mass(0.1, 300.0).unwrap();
        let room = net.add_boundary(300.0).unwrap();
        net.link(
            filament,
            room,
            LinkKind::Radiation {
                emissivity: 1.0,
                area: 1e-4,
            },
        )
        .unwrap();
        net.set_power(filament, 60.0).unwrap();
        let t = net.steady_state().unwrap()[0];
        let out = radiated_watts(1.0, 1e-4, t) - radiated_watts(1.0, 1e-4, 300.0);
        assert!(t > 900.0, "settled at {t} K");
        assert!((out - 60.0).abs() < 1e-6, "radiates {out} W at {t} K");
    }

    /// A network of boundaries only is already settled: its steady state is
    /// just its temperatures, with no solve to fail.
    #[test]
    fn steady_state_of_boundaries_only_is_their_temperatures() {
        let mut net = ThermalNetwork::new();
        let a = net.add_boundary(300.0).unwrap();
        let b = net.add_boundary(280.0).unwrap();
        net.link(a, b, LinkKind::Conductance(1.0)).unwrap();
        assert_eq!(net.steady_state(), Ok(vec![300.0, 280.0]));
    }
}
