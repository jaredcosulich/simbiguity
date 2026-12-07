//! The circuit as data: nodes, and components placed between them.

use alloc::vec::Vec;

use crate::component::Component;
use crate::error::CircuitError;
use crate::solution::Analysis;

/// A junction in the circuit. Created by [`Circuit::node`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct NodeId(pub(crate) usize);

impl NodeId {
    /// Position of this node in creation order (0, 1, 2, …).
    pub const fn index(self) -> usize {
        self.0
    }

    /// Reconstruct from an index.
    pub const fn from_index(index: usize) -> Self {
        Self(index)
    }
}

/// A placed component. Returned by the `add_*` builder methods.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ComponentId(pub(crate) usize);

impl ComponentId {
    /// Position of this component in placement order (0, 1, 2, …).
    pub const fn index(self) -> usize {
        self.0
    }

    /// Reconstruct from an index.
    pub const fn from_index(index: usize) -> Self {
        Self(index)
    }
}

/// A component and the two nodes it connects.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placed {
    /// What it is and its values.
    pub component: Component,
    /// Terminal `a` (a battery's `+`, or a BJT's collector).
    pub a: NodeId,
    /// Terminal `b` (a battery's `−`, or a BJT's base).
    pub b: NodeId,
    /// Terminal `c` (a BJT's emitter).
    pub c: Option<NodeId>,
    /// Terminal `d`.
    pub d: Option<NodeId>,
}

/// A DC circuit: the complete, deterministic description of what is on the
/// board. Its state is just this data, so a clone is a perfect snapshot.
///
/// **Ground is implicit**: unless [`Circuit::set_ground`] picks a node, each
/// connected piece of the circuit measures its voltages from the `−` terminal
/// of its first battery.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Circuit {
    pub(crate) node_count: usize,
    pub(crate) parts: Vec<Placed>,
    pub(crate) ground: Option<NodeId>,
    pub(crate) solver: SolverKind,
}

/// The linear solver to use for Modified Nodal Analysis.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SolverKind {
    /// O(N^3) dense LU solver. Best for small circuits.
    Dense,
    /// Fill-reducing left-looking sparse LU solver. Best for large circuits.
    Sparse,
    /// Chooses Sparse if N >= 64, else Dense.
    #[default]
    Auto,
}

impl Circuit {
    /// An empty circuit.
    pub fn new() -> Circuit {
        Circuit::default()
    }

    /// Creates a new node (junction) and returns its id.
    pub fn node(&mut self) -> NodeId {
        self.node_count += 1;
        NodeId(self.node_count - 1)
    }

    /// Number of nodes created so far.
    pub fn node_count(&self) -> usize {
        self.node_count
    }

    /// Places any component between nodes `a` and `b`.
    ///
    /// # Panics
    /// If `a` or `b` was not created by this circuit's [`Circuit::node`].
    pub fn add(&mut self, component: Component, a: NodeId, b: NodeId) -> ComponentId {
        assert!(
            a.0 < self.node_count && b.0 < self.node_count,
            "node does not belong to this circuit"
        );
        self.parts.push(Placed {
            component,
            a,
            b,
            c: None,
            d: None,
        });
        ComponentId(self.parts.len() - 1)
    }

    /// Like [`Circuit::add`], but returns [`CircuitError::UnknownNode`]
    /// instead of panicking when `a` or `b` came from a different circuit.
    /// Use it when the node ids arrive from outside your own code (a saved
    /// file, a level editor, another program).
    pub fn try_add(
        &mut self,
        component: Component,
        a: NodeId,
        b: NodeId,
    ) -> Result<ComponentId, CircuitError> {
        for node in [a, b] {
            if node.0 >= self.node_count {
                return Err(CircuitError::UnknownNode(node));
            }
        }
        Ok(self.add(component, a, b))
    }

    /// Places a 3-terminal component (e.g. BJT) between nodes `a`, `b`, and `c`.
    pub fn add_3(&mut self, component: Component, a: NodeId, b: NodeId, c: NodeId) -> ComponentId {
        assert!(
            a.0 < self.node_count && b.0 < self.node_count && c.0 < self.node_count,
            "node does not belong to this circuit"
        );
        self.parts.push(Placed {
            component,
            a,
            b,
            c: Some(c),
            d: None,
        });
        ComponentId(self.parts.len() - 1)
    }

    /// Places a 4-terminal component between nodes `a`, `b`, `c`, and `d`.
    pub fn add_4(
        &mut self,
        component: Component,
        a: NodeId,
        b: NodeId,
        c: NodeId,
        d: NodeId,
    ) -> ComponentId {
        assert!(
            a.0 < self.node_count
                && b.0 < self.node_count
                && c.0 < self.node_count
                && d.0 < self.node_count,
            "node does not belong to this circuit"
        );
        self.parts.push(Placed {
            component,
            a,
            b,
            c: Some(c),
            d: Some(d),
        });
        ComponentId(self.parts.len() - 1)
    }

    /// Adds a BJT. `c` is collector, `b` is base, `e` is emitter.
    #[allow(clippy::too_many_arguments)]
    pub fn add_bjt(
        &mut self,
        c: NodeId,
        b: NodeId,
        e: NodeId,
        polarity: crate::component::Polarity,
        saturation_amps: f64,
        beta_f: f64,
        beta_r: f64,
    ) -> ComponentId {
        self.add_3(
            Component::Bjt {
                polarity,
                saturation_amps,
                beta_f,
                beta_r,
            },
            c,
            b,
            e,
        )
    }

    /// Adds a VCVS (Voltage Controlled Voltage Source).
    pub fn add_vcvs(
        &mut self,
        out_plus: NodeId,
        out_minus: NodeId,
        ctrl_plus: NodeId,
        ctrl_minus: NodeId,
        gain: f64,
    ) -> ComponentId {
        self.add_4(
            Component::Vcvs { gain },
            out_plus,
            out_minus,
            ctrl_plus,
            ctrl_minus,
        )
    }

    /// Adds an Op-Amp. `ctrl_plus` is non-inverting input, `ctrl_minus` is inverting input, `out` is the output.
    pub fn add_opamp(
        &mut self,
        ctrl_plus: NodeId,
        ctrl_minus: NodeId,
        out: NodeId,
        gain: f64,
        v_sat: f64,
    ) -> ComponentId {
        self.add_3(Component::OpAmp { gain, v_sat }, ctrl_plus, ctrl_minus, out)
    }

    /// An ideal battery: `plus` sits `emf` volts above `minus`.
    pub fn add_battery(&mut self, plus: NodeId, minus: NodeId, emf: f64) -> ComponentId {
        self.add(Component::battery(emf), plus, minus)
    }

    /// A real battery with internal resistance: its terminal voltage sags as
    /// it delivers current.
    pub fn add_battery_with_internal(
        &mut self,
        plus: NodeId,
        minus: NodeId,
        emf: f64,
        internal_r: f64,
    ) -> ComponentId {
        self.add(
            Component::Battery {
                emf,
                internal_r,
                charge: None,
            },
            plus,
            minus,
        )
    }

    /// A battery that runs down: a full cell of `chemistry` holding
    /// `capacity_ah` amp-hours. Step it in a [`crate::CircuitSim`] and its
    /// state of charge falls as it delivers current, its voltage following
    /// the chemistry's discharge curve.
    pub fn add_cell(
        &mut self,
        plus: NodeId,
        minus: NodeId,
        chemistry: crate::chemistry::Chemistry,
        capacity_ah: f64,
    ) -> ComponentId {
        self.add(Component::cell(chemistry, capacity_ah, 1.0), plus, minus)
    }

    /// `true` when any part is a battery that runs down. Such a circuit
    /// changes every step even if nobody touches it, because its cells'
    /// voltages fall as they drain.
    pub fn has_cells(&self) -> bool {
        self.parts.iter().any(|p| p.component.charge().is_some())
    }

    /// A resistor of `r` ohms.
    pub fn add_resistor(&mut self, a: NodeId, b: NodeId, r: f64) -> ComponentId {
        self.add(Component::Resistor { r }, a, b)
    }

    /// A diode (Shockley model).
    pub fn add_diode(
        &mut self,
        a: NodeId,
        b: NodeId,
        saturation_amps: f64,
        emission: f64,
    ) -> ComponentId {
        self.add(
            Component::Diode {
                saturation_amps,
                emission,
            },
            a,
            b,
        )
    }

    /// An LED.
    pub fn add_led(
        &mut self,
        a: NodeId,
        b: NodeId,
        color: &'static str,
        rated_amps: f64,
        saturation_amps: f64,
        emission: f64,
    ) -> ComponentId {
        self.add(
            Component::Led {
                color,
                rated_amps,
                saturation_amps,
                emission,
                blown: false,
            },
            a,
            b,
        )
    }

    /// A bulb rated `rated_power` watts at `rated_voltage` volts.
    pub fn add_bulb(
        &mut self,
        a: NodeId,
        b: NodeId,
        rated_voltage: f64,
        rated_power: f64,
    ) -> ComponentId {
        self.add(Component::bulb(rated_voltage, rated_power), a, b)
    }

    /// A real tungsten-filament bulb rated `rated_power` watts at
    /// `rated_voltage` volts, starting cold (see [`crate::filament`]).
    pub fn add_tungsten_bulb(
        &mut self,
        a: NodeId,
        b: NodeId,
        rated_voltage: f64,
        rated_power: f64,
    ) -> ComponentId {
        self.add(Component::tungsten_bulb(rated_voltage, rated_power), a, b)
    }

    /// A switch, initially `closed` or open.
    pub fn add_switch(&mut self, a: NodeId, b: NodeId, closed: bool) -> ComponentId {
        self.add(Component::Switch { closed }, a, b)
    }

    /// A capacitor.
    pub fn add_capacitor(&mut self, a: NodeId, b: NodeId, farads: f64) -> ComponentId {
        self.add(Component::capacitor(farads), a, b)
    }

    /// An inductor.
    pub fn add_inductor(&mut self, a: NodeId, b: NodeId, henries: f64) -> ComponentId {
        self.add(Component::inductor(henries), a, b)
    }

    /// A signal source.
    #[allow(clippy::too_many_arguments)]
    pub fn add_signal_source(
        &mut self,
        a: NodeId,
        b: NodeId,
        waveform: u8,
        amplitude: f64,
        frequency: f64,
        phase: f64,
        offset: f64,
    ) -> ComponentId {
        self.add(
            Component::SignalSource {
                waveform,
                amplitude,
                frequency,
                phase,
                offset,
            },
            a,
            b,
        )
    }

    /// Joins two nodes with an ideal wire.
    pub fn connect(&mut self, a: NodeId, b: NodeId) -> ComponentId {
        self.add(Component::Wire, a, b)
    }

    /// Chooses the node that reads 0 V.
    pub fn set_ground(&mut self, node: NodeId) {
        self.ground = Some(node);
    }

    /// The explicitly chosen ground, if any.
    pub fn ground(&self) -> Option<NodeId> {
        self.ground
    }

    /// Chooses the linear solver explicitly.
    pub fn set_solver(&mut self, kind: SolverKind) {
        self.solver = kind;
    }

    /// Every placed component, in placement order.
    pub fn parts(&self) -> &[Placed] {
        &self.parts
    }

    /// The component with this id.
    pub fn component(&self, id: ComponentId) -> &Component {
        &self.parts[id.0].component
    }

    /// The component with this id, or [`CircuitError::UnknownComponent`]
    /// if the id came from a different circuit. [`Circuit::component`]
    /// panics in that case; prefer this one for ids you didn't create.
    pub fn try_component(&self, id: ComponentId) -> Result<&Component, CircuitError> {
        self.parts
            .get(id.0)
            .map(|placed| &placed.component)
            .ok_or(CircuitError::UnknownComponent(id))
    }

    /// Mutable access to a component, to change its values.
    pub fn component_mut(&mut self, id: ComponentId) -> &mut Component {
        &mut self.parts[id.0].component
    }

    /// Flips a switch. Returns the new state (`true` = closed), or `None` if
    /// the component is not a switch.
    pub fn toggle_switch(&mut self, id: ComponentId) -> Option<bool> {
        match self.component_mut(id) {
            Component::Switch { closed } => {
                *closed = !*closed;
                Some(*closed)
            }
            _ => None,
        }
    }

    /// Sets a switch closed (`true`) or open. Anything that is not a switch
    /// is left unchanged.
    pub fn set_switch(&mut self, id: ComponentId, closed: bool) {
        if let Component::Switch { closed: c } = self.component_mut(id) {
            *c = closed;
        }
    }

    /// Replaces a blown bulb with a fresh one of the same rating (a fresh
    /// tungsten bulb starts cold).
    pub fn replace_bulb(&mut self, id: ComponentId) {
        let component = self.component_mut(id);
        if let Component::Bulb { blown, .. } | Component::TungstenBulb { blown, .. } = component {
            *blown = false;
            component.cool_filament();
        }
    }

    /// Solves the circuit. Never panics on a bad circuit: problems come back
    /// as [`crate::CircuitIssue`]s in the [`Analysis`].
    ///
    /// Bulbs pushed past their limit blow (most overloaded first, then the
    /// circuit is re-solved), so the returned solution is what the learner
    /// would see once the smoke clears. `solve` does not modify `self`; use
    /// [`crate::CircuitSim`] for bulbs that stay blown.
    pub fn solve(&self) -> Analysis {
        crate::mna::analyze(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A switch with one component in a circuit, plus that switch's id.
    fn one(component: Component) -> (Circuit, ComponentId) {
        let mut c = Circuit::new();
        let (a, b) = (c.node(), c.node());
        let id = c.add(component, a, b);
        (c, id)
    }

    /// set_switch sets a switch to exactly the requested state.
    #[test]
    fn set_switch_sets_the_state() {
        let (mut c, id) = one(Component::Switch { closed: false });
        c.set_switch(id, true);
        assert_eq!(*c.component(id), Component::Switch { closed: true });
        c.set_switch(id, true);
        assert_eq!(*c.component(id), Component::Switch { closed: true });
        c.set_switch(id, false);
        assert_eq!(*c.component(id), Component::Switch { closed: false });
    }

    /// set_switch on anything else is a no-op.
    #[test]
    fn set_switch_ignores_non_switches() {
        let (mut c, id) = one(Component::Resistor { r: 2.0 });
        c.set_switch(id, true);
        assert_eq!(*c.component(id), Component::Resistor { r: 2.0 });
    }

    /// toggle_switch flips and reports the new state, or None for a
    /// non-switch.
    #[test]
    fn toggle_switch_flips_and_reports() {
        let (mut c, id) = one(Component::Switch { closed: false });
        assert_eq!(c.toggle_switch(id), Some(true));
        assert_eq!(c.toggle_switch(id), Some(false));
        let (mut c, id) = one(Component::Wire);
        assert_eq!(c.toggle_switch(id), None);
    }

    /// replace_bulb restores a blown bulb to a fresh one of the same rating.
    #[test]
    fn replace_bulb_unblows() {
        let (mut c, id) = one(Component::bulb(6.0, 3.0));
        c.component_mut(id).blow();
        c.replace_bulb(id);
        assert_eq!(*c.component(id), Component::bulb(6.0, 3.0));
    }

    /// Ids are handed out in creation order.
    #[test]
    fn ids_follow_creation_order() {
        let mut c = Circuit::new();
        let (a, b) = (c.node(), c.node());
        assert_eq!((a.index(), b.index(), c.node_count()), (0, 1, 2));
        assert_eq!(c.connect(a, b).index(), 0);
        assert_eq!(c.add_resistor(a, b, 1.0).index(), 1);
        assert_eq!(c.parts().len(), 2);
        c.set_ground(b);
        assert_eq!(c.ground(), Some(b));
    }

    /// Placing a component on a node from elsewhere panics.
    #[test]
    #[should_panic(expected = "node does not belong")]
    fn foreign_node_panics() {
        let mut c = Circuit::new();
        let a = c.node();
        c.add_resistor(a, NodeId(5), 1.0);
    }

    /// Replacing a blown tungsten bulb screws in a fresh, cold one: it is
    /// intact again and its filament starts at room temperature, ready to
    /// surge when it is next switched on.
    #[test]
    fn replace_tungsten_bulb_gives_a_cold_intact_one() {
        let (mut c, id) = one(Component::TungstenBulb {
            rated_voltage: 12.0,
            rated_power: 6.0,
            kelvin: 2800.0,
            blown: true,
        });
        c.replace_bulb(id);
        assert_eq!(*c.component(id), Component::tungsten_bulb(12.0, 6.0));
    }

    /// Replacing a blown ideal bulb makes it intact again; "replacing" a
    /// part that is not a bulb does nothing.
    #[test]
    fn replace_bulb_restores_ideal_bulb_and_ignores_others() {
        let (mut c, id) = one(Component::Bulb {
            rated_voltage: 12.0,
            rated_power: 6.0,
            blown: true,
        });
        c.replace_bulb(id);
        assert_eq!(*c.component(id), Component::bulb(12.0, 6.0));
        let (mut c, id) = one(Component::Resistor { r: 5.0 });
        c.replace_bulb(id);
        assert_eq!(*c.component(id), Component::Resistor { r: 5.0 });
    }

    /// A circuit with a battery that runs down says so; one with only an
    /// ordinary battery and a resistor does not.
    #[test]
    fn has_cells_spots_a_battery_that_runs_down() {
        let mut c = Circuit::new();
        let (p, m) = (c.node(), c.node());
        c.add_battery(p, m, 9.0);
        c.add_resistor(p, m, 10.0);
        assert!(!c.has_cells());
        c.add_cell(p, m, crate::Chemistry::NimhAa, 2.0);
        assert!(c.has_cells());
    }

    /// `add_cell` places a full cell of the asked-for chemistry and
    /// capacity.
    #[test]
    fn add_cell_places_a_full_cell() {
        let mut c = Circuit::new();
        let (p, m) = (c.node(), c.node());
        let id = c.add_cell(p, m, crate::Chemistry::LeadAcid12V, 7.0);
        assert_eq!(
            *c.component(id),
            Component::cell(crate::Chemistry::LeadAcid12V, 7.0, 1.0)
        );
    }

    /// `try_add` places a part between this circuit's nodes, but refuses a
    /// node id from another circuit with `UnknownNode` (where `add` would
    /// panic) and leaves the circuit unchanged.
    #[test]
    fn try_add_refuses_a_foreign_node() {
        let mut c = Circuit::new();
        let (a, b) = (c.node(), c.node());
        let r = Component::Resistor { r: 100.0 };
        let id = c.try_add(r, a, b).expect("both nodes belong to c");
        assert_eq!(*c.component(id), r);

        let foreign = NodeId(7);
        assert_eq!(
            c.try_add(r, a, foreign),
            Err(CircuitError::UnknownNode(foreign))
        );
        assert_eq!(
            c.try_add(r, foreign, b),
            Err(CircuitError::UnknownNode(foreign))
        );
        assert!(
            c.try_component(ComponentId(1)).is_err(),
            "nothing was added"
        );
    }

    /// `try_component` returns a part this circuit holds, and
    /// `UnknownComponent` for an id it never handed out.
    #[test]
    fn try_component_refuses_a_foreign_id() {
        let (c, id) = one(Component::Resistor { r: 220.0 });
        assert_eq!(c.try_component(id), Ok(&Component::Resistor { r: 220.0 }));
        let foreign = ComponentId(3);
        assert_eq!(
            c.try_component(foreign),
            Err(CircuitError::UnknownComponent(foreign))
        );
    }

    /// The error explains itself in a sentence a learner can read.
    #[test]
    fn circuit_error_reads_as_a_sentence() {
        let e = CircuitError::UnknownNode(NodeId(4));
        assert_eq!(alloc::format!("{e}"), "node 4 is not in this circuit");
        let e = CircuitError::UnknownComponent(ComponentId(2));
        assert_eq!(alloc::format!("{e}"), "component 2 is not in this circuit");
    }
}
