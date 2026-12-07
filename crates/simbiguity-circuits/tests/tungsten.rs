//! End-to-end checks of tungsten-filament bulbs: a bulb whose resistance
//! rises with its temperature, so it draws its rated power at its rated
//! voltage, much less than "a quarter" of it at half voltage, and a big
//! current surge when it is switched on cold.

use simbiguity_circuits::{filament, Circuit, CircuitInput, CircuitSim, Solution};
use simbiguity_core::{Seconds, Simulation};

fn solved(c: &Circuit) -> Solution {
    c.solve().solution().cloned().expect("circuit should solve")
}

/// A 120 V 60 W bulb on a 120 V supply draws its rated 60 W (to within
/// 0.1 %): its filament heats until its resistance is the hot
/// `R = V² / P = 240 Ω`, so `P = V² / R = 14 400 / 240 = 60 W`.
#[test]
fn tungsten_rated_voltage_gives_rated_power() {
    let mut c = Circuit::new();
    let (p, m) = (c.node(), c.node());
    c.add_battery(p, m, 120.0);
    let bulb = c.add_tungsten_bulb(p, m, 120.0, 60.0);
    let s = solved(&c);
    assert!((s.power(bulb) - 60.0).abs() < 0.06, "{}", s.power(bulb));
    let kelvin = s
        .filament_kelvin(bulb)
        .expect("tungsten bulb has a temperature");
    assert!((kelvin - filament::HOT_KELVIN).abs() < 1.0, "{kelvin}");
}

/// Cold, the filament has about a fifteenth of its working resistance:
/// the model's law `R ∝ T^1.2` gives `(2800 / 293)^1.2 ≈ 15.0`. Real bulbs
/// measure between 10 and 15, so the model sits at the top of that range.
#[test]
fn tungsten_cold_to_hot_resistance_ratio() {
    let hot = filament::resistance(120.0, 60.0, filament::HOT_KELVIN);
    let cold = filament::resistance(120.0, 60.0, filament::AMBIENT_KELVIN);
    assert!((hot - 240.0).abs() < 1e-9, "{hot}");
    let ratio = hot / cold;
    assert!((ratio - 15.0).abs() < 1.0, "{ratio}");
}

/// At half its rated voltage an ideal (fixed) resistor would draw a
/// quarter of the power. A tungsten bulb runs cooler, so its resistance
/// drops and it draws about a third: the model gives `P ∝ V^1.54`, and
/// `0.5^1.54 ≈ 0.344`.
#[test]
fn tungsten_half_voltage_power_fraction() {
    let mut c = Circuit::new();
    let (p, m) = (c.node(), c.node());
    c.add_battery(p, m, 60.0);
    let bulb = c.add_tungsten_bulb(p, m, 120.0, 60.0);
    let s = solved(&c);
    let fraction = s.power(bulb) / 60.0;
    assert!((fraction - 0.344).abs() < 0.02, "{fraction}");
}

/// Switched on cold, the filament's low resistance lets a surge of current
/// through (about fifteen times the working current) for the first
/// millisecond; it then heats up and the current settles. A peak of at
/// least eight times the steady current shows the surge, and the bulb
/// survives it because a filament burns out by temperature, not by an
/// instant of current.
#[test]
fn tungsten_inrush_peak_ratio() {
    let mut c = Circuit::new();
    let (p, mid, m) = (c.node(), c.node(), c.node());
    c.add_battery(p, m, 120.0);
    let sw = c.add_switch(p, mid, false);
    let bulb = c.add_tungsten_bulb(mid, m, 120.0, 60.0);
    let mut sim = CircuitSim::new(c);
    sim.step(Seconds(0.001));
    sim.apply(CircuitInput::SetSwitch(sw, true));
    let mut peak: f64 = 0.0;
    let mut last = 0.0;
    for _ in 0..2000 {
        sim.step(Seconds(0.001));
        let s = sim.state().solution().expect("circuit should solve");
        last = s.current(bulb).abs();
        peak = peak.max(last);
    }
    assert!((last - 0.5).abs() < 0.005, "steady current {last}");
    assert!(peak / last >= 8.0, "peak {peak} / steady {last}");
    assert!(
        sim.state().issues().is_empty(),
        "{:?}",
        sim.state().issues()
    );
}

/// Adding tungsten bulbs leaves the ideal bulb exactly as it was: a 12 V
/// 6 W ideal bulb is a fixed `R = 12² / 6 = 24 Ω`, so on 6 V it carries
/// `6 / 24 = 0.25 A` and draws `6² / 24 = 1.5 W` (a quarter of its rating).
/// The largest deviation from those hand-computed values is 0, to within
/// 1e-12.
#[test]
fn ideal_bulb_unchanged() {
    let mut c = Circuit::new();
    let (p, m) = (c.node(), c.node());
    c.add_battery(p, m, 6.0);
    let bulb = c.add_bulb(p, m, 12.0, 6.0);
    let s = solved(&c);
    let deviation = (s.current(bulb) - 0.25)
        .abs()
        .max((s.power(bulb) - 1.5).abs());
    let expected = 0.0;
    assert!((deviation - expected).abs() <= 1e-12, "{deviation}");
    assert_eq!(s.filament_kelvin(bulb), None);
}
