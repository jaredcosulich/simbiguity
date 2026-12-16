//! # Circuits quickstart: parallel resistors and Ohm's law
//!
//! Connects a 6 V battery across a 3 Ω resistor and a 6 Ω resistor in
//! parallel, solves the circuit by Modified Nodal Analysis, and compares each
//! branch current and the total battery current against Ohm's law:
//!
//! - 3 Ω branch: `I = V / R = 6 / 3 = 2.0 A`
//! - 6 Ω branch: `I = V / R = 6 / 6 = 1.0 A`
//! - battery (Kirchhoff's current law): `I_total = 2.0 + 1.0 = 3.0 A`
//!
//! Run it with:
//!
//! ```text
//! cargo run -p simbiguity-circuits --example circuits_quickstart
//! ```

use simbiguity_circuits::Circuit;

struct Quickstart {
    branch_3_ohm: f64,
    branch_6_ohm: f64,
    battery_current: f64,
}

fn run() -> Quickstart {
    let mut c = Circuit::new();
    let (plus, minus) = (c.node(), c.node());
    let battery = c.add_battery(plus, minus, 6.0);
    let r3 = c.add_resistor(plus, minus, 3.0);
    let r6 = c.add_resistor(plus, minus, 6.0);

    let analysis = c.solve();
    let solution = analysis
        .solution()
        .expect("parallel resistors solve cleanly");
    Quickstart {
        branch_3_ohm: solution.current(r3),
        branch_6_ohm: solution.current(r6),
        battery_current: solution.current(battery),
    }
}

fn main() {
    let q = run();
    println!("Parallel resistors: 6 V across 3 Ω || 6 Ω");
    println!(
        "  3 Ω branch:  {:.6} A (textbook I = V / R = 2.000000 A)",
        q.branch_3_ohm
    );
    println!(
        "  6 Ω branch:  {:.6} A (textbook I = V / R = 1.000000 A)",
        q.branch_6_ohm
    );
    println!(
        "  battery:     {:.6} A (textbook KCL sum   = 3.000000 A)",
        q.battery_current
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 6 V battery across parallel 3 Ω and 6 Ω resistors drives 2.0 A and
    /// 1.0 A through the branches and 3.0 A from the battery, matching Ohm's
    /// law and Kirchhoff's current law to machine precision.
    #[test]
    fn parallel_resistors_split_current_by_ohms_law() {
        let q = run();
        assert!(
            (q.branch_3_ohm - 2.0).abs() < 1e-12,
            "3 Ω branch = {}",
            q.branch_3_ohm
        );
        assert!(
            (q.branch_6_ohm - 1.0).abs() < 1e-12,
            "6 Ω branch = {}",
            q.branch_6_ohm
        );
        assert!(
            (q.battery_current - 3.0).abs() < 1e-12,
            "battery = {}",
            q.battery_current
        );
    }
}
