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

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_core::{Seconds, Simulation, Snapshot};
use simbiguity_math::{lu_solve, DenseMatrix};

use crate::error::{in_range, ThermalError};

/// The Stefan–Boltzmann constant σ, W/(m²·K⁴): a perfect black body at
/// temperature `T` kelvin radiates `σ·T⁴` watts from every square metre.
/// CODATA 2018 value (exact since the 2019 SI redefinition).
pub const STEFAN_BOLTZMANN: f64 = 5.670_374_419e-8;

/// 0 °C in kelvin. Radiation needs absolute temperatures, so the engine
/// works in kelvin throughout; convert at the edges with
/// [`celsius_to_kelvin`] and [`kelvin_to_celsius`].
pub const ZERO_CELSIUS: f64 = 273.15;

/// Degrees Celsius to kelvin: `T_K = T_°C + 273.15`.
pub fn celsius_to_kelvin(celsius: f64) -> f64 {
    celsius + ZERO_CELSIUS
}

/// Kelvin to degrees Celsius: `T_°C = T_K − 273.15`.
pub fn kelvin_to_celsius(kelvin: f64) -> f64 {
    kelvin - ZERO_CELSIUS
}

/// Fourier's law for a flat slab: the heat flow `k·A·ΔT/L` in watts through
/// a slab of conductivity `k` W/(m·K), face area `A` m² and thickness `L` m
/// whose faces differ by `ΔT` kelvin. A 20 cm brick wall (k = 0.72) of
/// 10 m² with 20 K across it conducts 720 W.
pub fn conduction_watts(conductivity: f64, area: f64, thickness: f64, delta_t: f64) -> f64 {
    conductivity * area * delta_t / thickness
}

/// Stefan–Boltzmann: the power `ε·σ·A·T⁴` in watts radiated by a surface of
/// emissivity `ε`, area `A` m² at `T` kelvin. One square metre of black body
/// (ε = 1) at 1000 K, a dull red glow, radiates about 56.7 kW.
pub fn radiated_watts(emissivity: f64, area: f64, kelvin: f64) -> f64 {
    let t2 = kelvin * kelvin;
    emissivity * STEFAN_BOLTZMANN * area * t2 * t2
}

/// A handle to a node, handed out by [`ThermalNetwork::add_mass`] or
/// [`ThermalNetwork::add_boundary`]. Its number is the node's position in
/// [`ThermalState::temperatures`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct NodeId(usize);

impl NodeId {
    /// The node's index into [`ThermalState::temperatures`].
    pub const fn index(self) -> usize {
        self.0
    }
}

/// A handle to a link, handed out by [`ThermalNetwork::link`]. Its number is
/// the link's position in [`ThermalState::flows`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LinkId(usize);

impl LinkId {
    /// The link's index into [`ThermalState::flows`].
    pub const fn index(self) -> usize {
        self.0
    }
}

/// How a link carries heat between its two nodes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum LinkKind {
    /// Through a solid slab (Fourier's law): conductance `k·A/L`.
    Conduction {
        /// Thermal conductivity `k`, W/(m·K).
        conductivity: f64,
        /// Face area `A`, m².
        area: f64,
        /// Thickness `L` along the heat flow, m.
        thickness: f64,
    },
    /// Between a surface and a moving fluid (Newton's law of cooling):
    /// conductance `h·A`.
    Convection {
        /// Heat-transfer coefficient `h`, W/(m²·K). Still indoor air is
        /// roughly 2–25; wind or a fan pushes it far higher.
        coefficient: f64,
        /// Wetted area `A`, m².
        area: f64,
    },
    /// Radiation from a small surface to large surroundings
    /// (Stefan–Boltzmann): `q = ε·σ·A·(T₁⁴ − T₂⁴)`.
    Radiation {
        /// Emissivity `ε` of the radiating surface, `0..=1`.
        emissivity: f64,
        /// Radiating area `A`, m².
        area: f64,
    },
    /// A plain conductance `G` in W/K, for anything already lumped: a
    /// measured U-value times area, ventilation (`ṁ·c`), or a value carried
    /// straight over from the electrical analogy (`G = 1/R`).
    Conductance(f64),
}

impl LinkKind {
    /// Checks every number is finite and physical.
    fn validate(self) -> Result<LinkKind, ThermalError> {
        match self {
            LinkKind::Conduction {
                conductivity,
                area,
                thickness,
            } => {
                in_range(conductivity, 0.0, f64::MAX, "conductivity")?;
                in_range(area, 0.0, f64::MAX, "area")?;
                in_range(thickness, f64::MIN_POSITIVE, f64::MAX, "thickness")?;
            }
            LinkKind::Convection { coefficient, area } => {
                in_range(coefficient, 0.0, f64::MAX, "convection coefficient")?;
                in_range(area, 0.0, f64::MAX, "area")?;
            }
            LinkKind::Radiation { emissivity, area } => {
                in_range(emissivity, 0.0, 1.0, "emissivity")?;
                in_range(area, 0.0, f64::MAX, "area")?;
            }
            LinkKind::Conductance(g) => {
                in_range(g, 0.0, f64::MAX, "conductance")?;
            }
        }
        Ok(self)
    }

    /// The conductance `G` in W/K between nodes at `t1` and `t2` kelvin, so
    /// that the heat flow from 1 to 2 is `G·(t1 − t2)`. Constant for every
    /// kind except radiation, whose `G = ε·σ·A·(t1² + t2²)(t1 + t2)` grows
    /// steeply with temperature.
    pub fn conductance(self, t1: f64, t2: f64) -> f64 {
        match self {
            LinkKind::Conduction {
                conductivity,
                area,
                thickness,
            } => conductivity * area / thickness,
            LinkKind::Convection { coefficient, area } => coefficient * area,
            LinkKind::Radiation { emissivity, area } => {
                emissivity * STEFAN_BOLTZMANN * area * (t1 * t1 + t2 * t2) * (t1 + t2)
            }
            LinkKind::Conductance(g) => g,
        }
    }

    /// How fast the heat flow from 1 to 2 changes as each end warms, W/K:
    /// `(∂q/∂t1, −∂q/∂t2)`. For a linear link both are just `G`. For
    /// radiation, `q = ε·σ·A·(t1⁴ − t2⁴)` steepens with temperature, so the
    /// slopes are `4·ε·σ·A·t1³` and `4·ε·σ·A·t2³`: the tangent lines Newton's
    /// method follows to find a radiating steady state.
    pub fn slopes(self, t1: f64, t2: f64) -> (f64, f64) {
        match self {
            LinkKind::Radiation { emissivity, area } => {
                let k = 4.0 * emissivity * STEFAN_BOLTZMANN * area;
                (k * t1 * t1 * t1, k * t2 * t2 * t2)
            }
            _ => {
                let g = self.conductance(t1, t2);
                (g, g)
            }
        }
    }

    /// The heat flow in watts from a node at `t1` to a node at `t2` kelvin
    /// (negative when heat flows the other way).
    pub fn heat_flow(self, t1: f64, t2: f64) -> f64 {
        self.conductance(t1, t2) * (t1 - t2)
    }

    /// The thermal resistance `R = 1/G` in K/W at `t1`, `t2`: the thermal
    /// twin of an electrical resistance. Layers in series add their
    /// resistances, just like resistors in series.
    pub fn resistance(self, t1: f64, t2: f64) -> f64 {
        1.0 / self.conductance(t1, t2)
    }
}

/// One lump of the network.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Node {
    /// Heat capacity `C`, J/K (ignored for a boundary).
    capacity: f64,
    /// Held at its temperature regardless of heat flow.
    fixed: bool,
    /// Heat put in by a source (a fire, a bulb, a heater), W.
    power: f64,
}

/// A link between two nodes.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Link {
    a: usize,
    b: usize,
    kind: LinkKind,
}

/// Everything an observer can read from a thermal network.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ThermalState {
    /// Simulated time, s.
    pub time: f64,
    /// Every node's temperature in kelvin, indexed by [`NodeId::index`].
    pub temperatures: Vec<f64>,
    /// Every link's heat flow in watts from its first node to its second,
    /// indexed by [`LinkId::index`], at the current temperatures.
    pub flows: Vec<f64>,
    /// Why the most recent [`Simulation::step`] or [`Simulation::apply`]
    /// failed, if it did. A failed step leaves the temperatures unchanged.
    pub last_error: Option<ThermalError>,
}

/// A change requested from outside the network.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ThermalInput {
    /// Sets the heat a source pours into a node, W (0 turns it off). A
    /// caller coupling engines passes a bulb's wasted electrical power here.
    SetPower {
        /// The heated node.
        node: NodeId,
        /// Heating power, W (negative for a cooler, such as a fridge coil).
        watts: f64,
    },
    /// Sets a node's temperature, K: moves a boundary (the outdoors cools at
    /// night) or resets a mass (a fresh cup of tea).
    SetTemperature {
        /// The node.
        node: NodeId,
        /// New temperature, K.
        kelvin: f64,
    },
    /// Replaces how a link carries heat (open a window, draw the curtains).
    SetLink {
        /// The link.
        link: LinkId,
        /// Its new kind.
        kind: LinkKind,
    },
}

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

    /// Positions of the free nodes in the solve (boundaries are not unknowns).
    fn free_slots(&self) -> (Vec<Option<usize>>, usize) {
        let mut slot = vec![None; self.nodes.len()];
        let mut n = 0;
        for (i, node) in self.nodes.iter().enumerate() {
            if !node.fixed {
                slot[i] = Some(n);
                n += 1;
            }
        }
        (slot, n)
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

    /// Builds the heat-balance system `A·ΔT = b` over the `n` free nodes
    /// (row-major `A`): each node's storage term `C·storage` and source
    /// power, then every link's stamp, with flows evaluated at `temps`.
    /// A time step stamps each link's conductance `G` (radiation
    /// linearised); a steady-state round stamps its Newton `slopes`.
    fn assemble(
        &self,
        slot: &[Option<usize>],
        n: usize,
        storage: f64,
        temps: &[f64],
        slope: Slope,
    ) -> (Vec<f64>, Vec<f64>) {
        let mut a = vec![0.0; n * n];
        let mut b = vec![0.0; n];
        for (node, s) in self.nodes.iter().zip(slot) {
            if let Some(s) = *s {
                a[s * n + s] += node.capacity * storage;
                b[s] += node.power;
            }
        }
        for l in &self.links {
            let (ta, tb) = (temps[l.a], temps[l.b]);
            let g = l.kind.conductance(ta, tb);
            let k = match slope {
                Slope::Conductance => (g, g),
                Slope::Newton => l.kind.slopes(ta, tb),
            };
            stamp_link(&mut a, &mut b, n, (slot[l.a], slot[l.b]), k, g * (ta - tb));
        }
        (a, b)
    }

    /// Solves for the change `ΔT` of every free node, given each node's
    /// storage term `C/dt` (all zero for a steady state), the temperatures
    /// `temps` the flows are evaluated at, and which slope to stamp.
    fn solve_change(
        &self,
        storage: f64,
        temps: &[f64],
        slope: Slope,
    ) -> Result<Vec<f64>, ThermalError> {
        let (slot, n) = self.free_slots();
        let (a, b) = self.assemble(&slot, n, storage, temps, slope);
        let matrix = DenseMatrix::from_row_major(n, n, a)
            .ok_or(ThermalError::InvalidParameter("network size"))?;
        let delta = lu_solve(&matrix, &b)?;
        Ok(scatter(&slot, &delta))
    }

    /// Advances the network by `dt` seconds with one backward-Euler step,
    /// or explains why it could not (the temperatures are then unchanged).
    pub fn try_step(&mut self, dt: Seconds) -> Result<(), ThermalError> {
        let dt = in_range(dt.get(), f64::MIN_POSITIVE, f64::MAX, "time step")?;
        if self.has_free_nodes() {
            let delta =
                self.solve_change(1.0 / dt, &self.state.temperatures, Slope::Conductance)?;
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
        let mut temps = self.state.temperatures.clone();
        if !self.has_free_nodes() {
            return Ok(temps);
        }
        let rounds = if self.has_radiation() {
            RADIATION_ROUNDS
        } else {
            1
        };
        for _ in 0..rounds {
            let delta = self.solve_change(0.0, &temps, Slope::Newton)?;
            add_in_place(&mut temps, &delta);
        }
        Ok(temps)
    }
}

/// How many Newton rounds [`ThermalNetwork::steady_state`] takes when the
/// network radiates. A fixed count (not "until close") keeps the answer
/// bit-identical on every machine; Newton doubles its correct digits each
/// round once close, so 40 is far more than any scene here needs.
const RADIATION_ROUNDS: usize = 40;

/// Which slope a link stamps into the system matrix.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Slope {
    /// The conductance `G` at the start of the step on both ends: the
    /// linearised backward-Euler step.
    Conductance,
    /// Each end's tangent [`LinkKind::slopes`]: one Newton round.
    Newton,
}

/// Adds one link into the system `A·ΔT = b`: its slopes `k = (k1, k2)`
/// (how the flow changes as each end warms) and its flow `q` from its first
/// node to its second at the evaluation temperatures. `slots` are the two
/// nodes' rows, `None` for a boundary.
///
/// This is the *stamp* of nodal analysis. For a plain conductance
/// `k1 = k2 = G`: `+G` on each free end's diagonal, `−G` between two free
/// ends, and the flow leaves the first end's right-hand side and arrives
/// at the second's. A boundary end contributes nothing to `A`, because its
/// temperature never changes.
fn stamp_link(
    a: &mut [f64],
    b: &mut [f64],
    n: usize,
    slots: (Option<usize>, Option<usize>),
    k: (f64, f64),
    q: f64,
) {
    let (k1, k2) = k;
    if let Some(sa) = slots.0 {
        a[sa * n + sa] += k1;
        b[sa] -= q;
    }
    if let Some(sb) = slots.1 {
        a[sb * n + sb] += k2;
        b[sb] += q;
    }
    if let (Some(sa), Some(sb)) = slots {
        a[sa * n + sb] -= k2;
        a[sb * n + sa] -= k1;
    }
}

/// Spreads the solved changes of the free nodes (`delta`, in solve order)
/// back over every node: a free node gets its change, a boundary `0`.
fn scatter(slot: &[Option<usize>], delta: &[f64]) -> Vec<f64> {
    slot.iter()
        .map(|s| s.and_then(|s| delta.get(s).copied()).unwrap_or(0.0))
        .collect()
}

/// `temps[i] += delta[i]` for every node.
fn add_in_place(temps: &mut [f64], delta: &[f64]) {
    for (t, d) in temps.iter_mut().zip(delta) {
        *t += d;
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

    /// The exact answer for a single mass cooling through one conductance:
    /// `T(t) = T_room + (T_0 − T_room)·e^(−t/τ)` with `τ = C/G`.
    fn exact_cooling(t0: f64, room: f64, tau: f64, t: f64) -> f64 {
        room + (t0 - room) * exp_series(-t / tau)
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

    /// Fourier's law by hand: a 20 cm brick wall (k = 0.72 W/(m·K)) of 10 m²
    /// with 20 K across it conducts q = k·A·ΔT/L = 0.72 × 10 × 20 / 0.2 =
    /// 720 W. The same number comes out of a conduction link in a network.
    #[test]
    fn brick_wall_conducts_seven_hundred_twenty_watts() {
        assert!((conduction_watts(0.72, 10.0, 0.2, 20.0) - 720.0).abs() < 1e-9);
        let brick = LinkKind::Conduction {
            conductivity: 0.72,
            area: 10.0,
            thickness: 0.2,
        };
        assert!((brick.heat_flow(293.15, 273.15) - 720.0).abs() < 1e-9);
    }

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

    /// Stefan–Boltzmann by hand: one square metre of a perfect black body
    /// (ε = 1) at 1000 K radiates σ·T⁴ = 5.670374e-8 × 10¹² ≈ 56 704 W,
    /// the dull red glow of an electric hob: 56 kW and change.
    #[test]
    fn blackbody_square_metre_at_1000_k_radiates() {
        let watts = radiated_watts(1.0, 1.0, 1000.0);
        assert!((watts - 56_704.0).abs() < 1.0, "{watts} W");
        let kilowatts = watts / 1000.0;
        assert!((kilowatts - 56.0).abs() < 1.0, "{kilowatts} kW");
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

    // ---- Laws and helpers --------------------------------------------------

    /// Celsius and kelvin differ by exactly 273.15: water freezes at 0 °C =
    /// 273.15 K and boils at 100 °C = 373.15 K, and the two helpers undo
    /// each other.
    #[test]
    fn celsius_and_kelvin_convert_both_ways() {
        assert_eq!(celsius_to_kelvin(0.0), 273.15);
        assert_eq!(celsius_to_kelvin(100.0), 373.15);
        assert_eq!(kelvin_to_celsius(273.15), 0.0);
        assert!((kelvin_to_celsius(celsius_to_kelvin(37.0)) - 37.0).abs() < 1e-12);
    }

    /// Each link kind turns its physical numbers into a conductance:
    /// conduction k·A/L, convection h·A, a plain G as given, and radiation
    /// ε·σ·A·(T₁²+T₂²)(T₁+T₂), which grows steeply as things get hotter.
    #[test]
    fn link_kinds_give_their_textbook_conductances() {
        let conduction = LinkKind::Conduction {
            conductivity: 1.0,
            area: 2.0,
            thickness: 0.5,
        };
        assert_eq!(conduction.conductance(0.0, 0.0), 4.0);
        let convection = LinkKind::Convection {
            coefficient: 10.0,
            area: 0.3,
        };
        assert!((convection.conductance(0.0, 0.0) - 3.0).abs() < 1e-12);
        assert_eq!(LinkKind::Conductance(0.7).conductance(1.0, 2.0), 0.7);
        let rad = LinkKind::Radiation {
            emissivity: 1.0,
            area: 1.0,
        };
        let cool = rad.conductance(300.0, 290.0);
        let hot = rad.conductance(1000.0, 290.0);
        assert!(hot > 10.0 * cool);
    }

    /// The radiation conductance is built so that `G·(T₁ − T₂)` is exactly
    /// the Stefan–Boltzmann net exchange `ε·σ·A·(T₁⁴ − T₂⁴)`.
    #[test]
    fn radiation_link_flow_matches_stefan_boltzmann() {
        let rad = LinkKind::Radiation {
            emissivity: 0.8,
            area: 0.5,
        };
        let expected = radiated_watts(0.8, 0.5, 400.0) - radiated_watts(0.8, 0.5, 300.0);
        assert!((rad.heat_flow(400.0, 300.0) - expected).abs() < 1e-9);
    }

    /// Heat flows from hot to cold: the flow from 1 to 2 is positive when 1
    /// is hotter and reverses sign when the ends are swapped. Resistance is
    /// the reciprocal of conductance (R = 1/G).
    #[test]
    fn heat_flow_runs_hot_to_cold_and_resistance_is_reciprocal() {
        let g = LinkKind::Conductance(4.0);
        assert_eq!(g.heat_flow(310.0, 300.0), 40.0);
        assert_eq!(g.heat_flow(300.0, 310.0), -40.0);
        assert_eq!(g.resistance(0.0, 0.0), 0.25);
    }

    /// Links with impossible numbers are refused and the error names the
    /// culprit: a negative conductivity, a zero thickness, an emissivity
    /// above 1, a NaN conductance.
    #[test]
    fn link_validation_names_the_bad_number() {
        let bad = |kind: LinkKind| kind.validate().unwrap_err();
        assert_eq!(
            bad(LinkKind::Conduction {
                conductivity: -1.0,
                area: 1.0,
                thickness: 1.0
            }),
            ThermalError::InvalidParameter("conductivity")
        );
        assert_eq!(
            bad(LinkKind::Conduction {
                conductivity: 1.0,
                area: 1.0,
                thickness: 0.0
            }),
            ThermalError::InvalidParameter("thickness")
        );
        assert_eq!(
            bad(LinkKind::Radiation {
                emissivity: 1.5,
                area: 1.0
            }),
            ThermalError::InvalidParameter("emissivity")
        );
        assert_eq!(
            bad(LinkKind::Convection {
                coefficient: 5.0,
                area: -1.0
            }),
            ThermalError::InvalidParameter("area")
        );
        assert_eq!(
            bad(LinkKind::Conductance(f64::NAN)),
            ThermalError::InvalidParameter("conductance")
        );
        assert!(LinkKind::Conductance(0.0).validate().is_ok());
    }

    /// The link stamp of nodal analysis: between two free nodes it puts +g
    /// on both diagonals and −g off the diagonal, and moves the flow q out
    /// of the first node's right-hand side into the second's.
    #[test]
    fn stamp_link_between_two_free_nodes() {
        let mut a = vec![0.0; 4];
        let mut b = vec![0.0; 2];
        stamp_link(&mut a, &mut b, 2, (Some(0), Some(1)), (3.0, 3.0), 6.0);
        assert_eq!(a, vec![3.0, -3.0, -3.0, 3.0]);
        assert_eq!(b, vec![-6.0, 6.0]);
    }

    /// With unequal Newton slopes (a radiating link whose ends differ in
    /// temperature) each column carries its own end's slope: row 1 reads
    /// `k1·ΔT1 − k2·ΔT2`, row 2 the negation, so the two rows still sum to
    /// zero and heat is neither made nor lost.
    #[test]
    fn stamp_link_with_unequal_slopes_keeps_each_column_balanced() {
        let mut a = vec![0.0; 4];
        let mut b = vec![0.0; 2];
        stamp_link(&mut a, &mut b, 2, (Some(0), Some(1)), (4.0, 1.0), 2.0);
        assert_eq!(a, vec![4.0, -1.0, -4.0, 1.0]);
        assert_eq!(a[0] + a[2], 0.0);
        assert_eq!(a[1] + a[3], 0.0);
    }

    /// A linear link's slope is its conductance on both ends; a radiating
    /// link's slope at each end is the tangent of `ε·σ·A·T⁴` there,
    /// `4·ε·σ·A·T³`.
    #[test]
    fn slopes_are_conductance_or_the_t_to_the_fourth_tangent() {
        assert_eq!(LinkKind::Conductance(2.0).slopes(400.0, 300.0), (2.0, 2.0));
        let rad = LinkKind::Radiation {
            emissivity: 0.5,
            area: 2.0,
        };
        let (k1, k2) = rad.slopes(400.0, 300.0);
        assert!((k1 - 4.0 * STEFAN_BOLTZMANN * 400f64.powi(3)).abs() < 1e-12);
        assert!((k2 - 4.0 * STEFAN_BOLTZMANN * 300f64.powi(3)).abs() < 1e-12);
    }

    /// A boundary end of a link is not an unknown, so only the free end's
    /// diagonal and right-hand side change; there is nothing off-diagonal.
    #[test]
    fn stamp_link_to_a_boundary_touches_only_the_free_end() {
        let mut a = vec![0.0; 1];
        let mut b = vec![0.0; 1];
        stamp_link(&mut a, &mut b, 1, (Some(0), None), (2.0, 2.0), 5.0);
        assert_eq!((a[0], b[0]), (2.0, -5.0));
        let mut a = vec![0.0; 1];
        let mut b = vec![0.0; 1];
        stamp_link(&mut a, &mut b, 1, (None, Some(0)), (2.0, 2.0), 5.0);
        assert_eq!((a[0], b[0]), (2.0, 5.0));
    }

    /// Scattering puts each solved change back on its own node and gives
    /// every boundary a change of zero.
    #[test]
    fn scatter_returns_changes_in_node_order() {
        let slot = [Some(0), None, Some(1)];
        assert_eq!(scatter(&slot, &[1.5, -2.0]), vec![1.5, 0.0, -2.0]);
        assert_eq!(scatter(&[None, None], &[]), vec![0.0, 0.0]);
    }

    /// Adding the changes in place moves each temperature by its own change.
    #[test]
    fn add_in_place_adds_element_by_element() {
        let mut t = vec![300.0, 310.0];
        add_in_place(&mut t, &[1.0, -2.5]);
        assert_eq!(t, vec![301.0, 307.5]);
    }

    /// The assembled system for the tea: one unknown, whose diagonal is
    /// C/dt + G = 300 + 0.5 for a 1 s step, and whose right-hand side is the
    /// flow out to the room, −G·(T_tea − T_room) = −30 W.
    #[test]
    fn assemble_builds_the_tea_heat_balance() {
        let (net, _, _) = tea_network();
        let (slot, n) = net.free_slots();
        assert_eq!((slot.clone(), n), (vec![Some(0), None], 1));
        let (a, b) = net.assemble(&slot, n, 1.0, &net.state.temperatures, Slope::Conductance);
        assert!((a[0] - 300.5).abs() < 1e-12);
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
