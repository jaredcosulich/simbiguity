//! Battery chemistries: how a cell's voltage and internal resistance change
//! as it runs down.
//!
//! A battery stores a fixed amount of **charge**. Its capacity is quoted in
//! **amp-hours** (Ah): a 2 Ah cell can deliver 2 A for one hour, or 0.5 A for
//! four hours, before it is flat. One amp-hour is 3600 coulombs. The
//! fraction still left is the **state of charge** (SoC): `1.0` full, `0.0`
//! empty.
//!
//! As a cell drains, two things happen, and both make a torch dim:
//!
//! - **Its open-circuit voltage falls.** The voltage comes from the chemical
//!   reaction between the electrodes. As the reactants are used up (zinc and
//!   manganese dioxide in an alkaline cell) the reaction's driving force drops,
//!   so the voltage with no current flowing slides down a *discharge curve*.
//! - **Its internal resistance rises.** Reaction products build up on the
//!   electrodes and the electrolyte thins, so ions move less easily. More of
//!   the cell's voltage is then lost inside it whenever current flows.
//!
//! Each chemistry here is a small table: the open-circuit voltage and the
//! internal resistance at every 10% of state of charge, read from the
//! manufacturer's published curves and rounded. Between table points the
//! value is interpolated in a straight line. Tables are easy to read, easy to
//! check by hand and easy to extend with a new chemistry.
//!
//! These are teaching values, not a data sheet: real curves also depend on
//! the load, the temperature and the cell's age.

/// The number of table points: one at every 10% of state of charge, from
/// empty (`0.0`) to full (`1.0`).
const POINTS: usize = 11;

/// What a battery is made of. Each chemistry has its own discharge curve and
/// decides whether the cell can be recharged.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Chemistry {
    /// A 1.5 V alkaline AA cell (zinc / manganese dioxide). Starts near
    /// 1.6 V and slopes steadily down. Not rechargeable.
    ///
    /// Source: Energizer E91 product data sheet (open-circuit and loaded
    /// discharge curves, 21 °C).
    AlkalineAa,
    /// A 1.2 V nickel-metal hydride AA cell. Holds a nearly flat 1.2–1.3 V
    /// for most of its charge, then falls off a cliff at the end.
    /// Rechargeable.
    ///
    /// Source: Panasonic eneloop BK-3MCC data sheet (discharge
    /// characteristics at 0.2 C).
    NimhAa,
    /// A 9 V alkaline battery: six small alkaline cells in series inside one
    /// case, so its curve is the alkaline cell's times six, with a much higher
    /// internal resistance. Not rechargeable.
    ///
    /// Source: Energizer 522 product data sheet.
    Alkaline9V,
    /// A 12 V sealed lead-acid battery (six 2 V cells in series), as in a car
    /// or an alarm system. Its open-circuit voltage falls almost in a straight
    /// line with state of charge, which is why a voltmeter makes a good fuel
    /// gauge for it. Rechargeable.
    ///
    /// Source: Yuasa NP7-12 data sheet and the common resting-voltage /
    /// state-of-charge table for lead-acid batteries.
    LeadAcid12V,
}

impl Chemistry {
    /// Every chemistry, in a fixed order (handy for menus and tests).
    pub const ALL: [Chemistry; 4] = [
        Chemistry::AlkalineAa,
        Chemistry::NimhAa,
        Chemistry::Alkaline9V,
        Chemistry::LeadAcid12V,
    ];

    /// A short human-readable name.
    pub fn name(self) -> &'static str {
        match self {
            Chemistry::AlkalineAa => "alkaline AA",
            Chemistry::NimhAa => "NiMH AA",
            Chemistry::Alkaline9V => "9 V alkaline",
            Chemistry::LeadAcid12V => "12 V lead-acid",
        }
    }

    /// Whether pushing current back into the cell restores its charge.
    /// Alkaline cells are *primary* cells: their reaction does not run
    /// backwards safely, so they refuse charge.
    pub fn is_rechargeable(self) -> bool {
        matches!(self, Chemistry::NimhAa | Chemistry::LeadAcid12V)
    }

    /// A typical capacity in amp-hours, for when a learner just wants "a
    /// normal one". (Real capacity shrinks under heavy loads.)
    pub fn typical_capacity_ah(self) -> f64 {
        match self {
            Chemistry::AlkalineAa => 2.5,
            Chemistry::NimhAa => 2.0,
            Chemistry::Alkaline9V => 0.55,
            Chemistry::LeadAcid12V => 7.0,
        }
    }

    /// Open-circuit voltage table, volts, at SoC = 0.0, 0.1, …, 1.0.
    fn voltage_table(self) -> &'static [f64; POINTS] {
        match self {
            Chemistry::AlkalineAa => &[
                0.95, 1.12, 1.19, 1.24, 1.28, 1.32, 1.35, 1.38, 1.42, 1.48, 1.58,
            ],
            Chemistry::NimhAa => &[
                1.00, 1.18, 1.22, 1.24, 1.25, 1.26, 1.27, 1.28, 1.29, 1.32, 1.40,
            ],
            Chemistry::Alkaline9V => &[
                5.70, 6.72, 7.14, 7.44, 7.68, 7.92, 8.10, 8.28, 8.52, 8.88, 9.48,
            ],
            Chemistry::LeadAcid12V => &[
                11.31, 11.51, 11.66, 11.81, 11.96, 12.10, 12.24, 12.37, 12.50, 12.62, 12.73,
            ],
        }
    }

    /// Internal resistance table, ohms, at SoC = 0.0, 0.1, …, 1.0.
    fn resistance_table(self) -> &'static [f64; POINTS] {
        match self {
            Chemistry::AlkalineAa => &[
                0.60, 0.40, 0.30, 0.25, 0.22, 0.20, 0.18, 0.17, 0.16, 0.15, 0.15,
            ],
            Chemistry::NimhAa => &[
                0.060, 0.040, 0.035, 0.032, 0.030, 0.030, 0.030, 0.029, 0.028, 0.028, 0.028,
            ],
            Chemistry::Alkaline9V => &[6.0, 4.0, 3.0, 2.5, 2.2, 2.0, 1.9, 1.8, 1.7, 1.7, 1.7],
            Chemistry::LeadAcid12V => &[
                0.045, 0.036, 0.032, 0.029, 0.027, 0.025, 0.024, 0.023, 0.023, 0.023, 0.023,
            ],
        }
    }

    /// The open-circuit voltage (the EMF) at a state of charge, in volts.
    /// `soc` is clamped to `0..=1`.
    pub fn open_circuit_voltage(self, soc: f64) -> f64 {
        interpolate(self.voltage_table(), soc)
    }

    /// The internal resistance at a state of charge, in ohms. `soc` is
    /// clamped to `0..=1`.
    pub fn internal_resistance(self, soc: f64) -> f64 {
        interpolate(self.resistance_table(), soc)
    }
}

/// Straight-line interpolation in a table with one point every 10% of state
/// of charge. At a table point (say exactly 50%) the fraction is zero, so the
/// table value comes back exactly.
fn interpolate(table: &[f64; POINTS], soc: f64) -> f64 {
    let x = clamp_soc(soc) * (POINTS - 1) as f64;
    // `x` is in 0..=10; truncation is the floor here.
    let i = (x as usize).min(POINTS - 2);
    let frac = x - i as f64;
    table[i] + (table[i + 1] - table[i]) * frac
}

/// Keeps a state of charge inside `0..=1`, the only range a cell can be in.
/// A value that is not a number at all (`NaN`) is treated as empty, so a bad
/// input can never make a cell look full.
fn clamp_soc(soc: f64) -> f64 {
    if soc.is_nan() {
        0.0
    } else {
        soc.clamp(0.0, 1.0)
    }
}

/// Rounds a crumb of leftover charge (below [`FLAT`]) down to exactly zero,
/// so a cell that has delivered all its charge reads as flat rather than
/// `0.0000000000001` full.
fn snap_flat(soc: f64) -> f64 {
    if soc < FLAT {
        0.0
    } else {
        soc
    }
}

/// The charge stored in a battery that can run down: its chemistry, its
/// capacity, and how full it is now.
///
/// State of charge is tracked by **coulomb counting**: every step, the
/// charge that flowed out (`I · dt` coulombs) is subtracted from what is
/// left. Dividing by the capacity in coulombs (`3600 · capacity_ah`) turns
/// that into a fraction of a full cell.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Charge {
    /// What the cell is made of.
    pub chemistry: Chemistry,
    /// How much charge a full cell holds, in amp-hours.
    pub capacity_ah: f64,
    /// The fraction of that charge still in the cell: `1.0` full, `0.0` flat.
    pub soc: f64,
}

/// What happened when current flowed through a cell for one step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChargeFlow {
    /// The cell delivered or absorbed charge normally (or nothing flowed).
    Normal,
    /// Current was pushed into a cell that cannot be recharged; its state of
    /// charge was left unchanged.
    Refused,
}

/// Below this state of charge a cell counts as flat. Coulomb counting adds
/// up thousands of small steps, and rounding can leave a crumb of charge
/// (around `1e-13`) where the exact answer is zero.
const FLAT: f64 = 1e-9;

impl Charge {
    /// A cell of the given chemistry and capacity (amp-hours), `soc` full
    /// (`1.0` = fully charged). Values are stored as given; check them with
    /// [`Charge::is_valid`].
    pub fn new(chemistry: Chemistry, capacity_ah: f64, soc: f64) -> Charge {
        Charge {
            chemistry,
            capacity_ah,
            soc,
        }
    }

    /// A full cell of the given chemistry and capacity.
    pub fn full(chemistry: Chemistry, capacity_ah: f64) -> Charge {
        Charge::new(chemistry, capacity_ah, 1.0)
    }

    /// `true` when the values make physical sense: a positive, finite
    /// capacity and a state of charge in `0..=1`.
    pub fn is_valid(&self) -> bool {
        self.capacity_ah.is_finite()
            && self.capacity_ah > 0.0
            && self.soc.is_finite()
            && (0.0..=1.0).contains(&self.soc)
    }

    /// `true` once the cell has no charge left to give.
    pub fn is_drained(&self) -> bool {
        self.soc <= 0.0
    }

    /// The cell's EMF at its present state of charge.
    pub fn emf(&self) -> f64 {
        self.chemistry.open_circuit_voltage(self.soc)
    }

    /// The cell's internal resistance at its present state of charge.
    pub fn internal_r(&self) -> f64 {
        self.chemistry.internal_resistance(self.soc)
    }

    /// Counts the charge that flowed in `dt` seconds at `amps` (positive =
    /// the cell delivering current, negative = current pushed into it).
    ///
    /// `ΔSoC = −I · dt / (3600 · capacity_ah)`, clamped to `0..=1`. A cell
    /// that cannot be recharged ignores current pushed into it and reports
    /// [`ChargeFlow::Refused`].
    pub fn count(&mut self, amps: f64, dt: f64) -> ChargeFlow {
        if amps < 0.0 && !self.chemistry.is_rechargeable() {
            return ChargeFlow::Refused;
        }
        let used = amps * dt / (3600.0 * self.capacity_ah);
        self.soc = snap_flat(clamp_soc(self.soc - used));
        ChargeFlow::Normal
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// At exactly 50% charge the interpolation fraction is zero, so an
    /// alkaline AA cell's open-circuit voltage is the table's 50% entry,
    /// 1.32 V, exactly. Between points it lies on the straight line: at 55%
    /// it is halfway between 1.32 V and 1.35 V.
    #[test]
    fn alkaline_open_circuit_voltage_follows_its_curve() {
        let alk = Chemistry::AlkalineAa;
        assert_eq!(alk.open_circuit_voltage(0.5), 1.32);
        assert_eq!(alk.open_circuit_voltage(1.0), 1.58);
        assert_eq!(alk.open_circuit_voltage(0.0), 0.95);
        assert!((alk.open_circuit_voltage(0.55) - 1.335).abs() < 1e-12);
    }

    /// Every chemistry's voltage falls (or stays level) and its internal
    /// resistance rises (or stays level) as it drains, at every one of the
    /// 11 table points. This is why a torch dims on two counts at once.
    #[test]
    fn every_chemistry_sags_and_stiffens_as_it_drains() {
        for chem in Chemistry::ALL {
            for k in 0..POINTS - 1 {
                let lo = k as f64 / 10.0;
                let hi = (k + 1) as f64 / 10.0;
                assert!(chem.open_circuit_voltage(lo) <= chem.open_circuit_voltage(hi));
                assert!(chem.internal_resistance(lo) >= chem.internal_resistance(hi));
            }
        }
    }

    /// A state of charge outside `0..=1` is clamped to the nearest end, and
    /// `NaN` counts as empty, so the tables are never read out of range.
    #[test]
    fn clamp_soc_keeps_charge_between_empty_and_full() {
        assert_eq!(clamp_soc(0.3), 0.3);
        assert_eq!(clamp_soc(-0.2), 0.0);
        assert_eq!(clamp_soc(1.7), 1.0);
        assert_eq!(clamp_soc(f64::NAN), 0.0);
        assert_eq!(clamp_soc(f64::INFINITY), 1.0);
    }

    /// Rounding leftovers smaller than `FLAT` (one part in a billion) snap
    /// to exactly zero; any real amount of charge is kept as it is.
    #[test]
    fn snap_flat_rounds_crumbs_of_charge_to_zero() {
        assert_eq!(snap_flat(1e-13), 0.0);
        assert_eq!(snap_flat(0.0), 0.0);
        assert_eq!(snap_flat(1e-6), 1e-6);
        assert_eq!(snap_flat(0.5), 0.5);
    }

    /// `Charge::new` stores exactly what it is given, and `Charge::full` is
    /// the same cell at 100%.
    #[test]
    fn new_and_full_build_the_same_cell_at_full_charge() {
        let c = Charge::new(Chemistry::NimhAa, 2.0, 0.4);
        assert_eq!(c.chemistry, Chemistry::NimhAa);
        assert_eq!(c.capacity_ah, 2.0);
        assert_eq!(c.soc, 0.4);
        assert_eq!(
            Charge::full(Chemistry::NimhAa, 2.0),
            Charge::new(Chemistry::NimhAa, 2.0, 1.0)
        );
    }

    /// A worked example of coulomb counting: a 2 Ah cell delivering 0.5 A
    /// for one hour (3600 one-second steps) uses 0.5 Ah, a quarter of its
    /// capacity, so it is three quarters full.
    #[test]
    fn two_amp_hour_cell_at_half_amp_for_an_hour_is_three_quarters_full() {
        let mut c = Charge::full(Chemistry::NimhAa, 2.0);
        for _ in 0..3600 {
            c.count(0.5, 1.0);
        }
        assert!((c.soc - 0.75).abs() < 1e-9);
    }

    /// The same cell at a constant 0.5 A lasts 2 Ah / 0.5 A = 4 hours =
    /// 14 400 s. Counting one-second steps, it goes flat on step 14 400 and
    /// not one step earlier.
    #[test]
    fn two_amp_hour_cell_at_half_amp_lasts_four_hours() {
        let mut c = Charge::full(Chemistry::NimhAa, 2.0);
        let mut seconds = 0u32;
        while !c.is_drained() && seconds < 20_000 {
            c.count(0.5, 1.0);
            seconds += 1;
        }
        assert!(seconds.abs_diff(14_400) <= 1, "lasted {seconds} s");
    }

    /// Pushing current into a NiMH cell raises its charge, but never past
    /// 100%. An alkaline cell refuses: its charge stays put and `count`
    /// says `Refused`.
    #[test]
    fn nimh_cell_recharges_and_alkaline_refuses() {
        let mut nimh = Charge::new(Chemistry::NimhAa, 2.0, 0.5);
        assert_eq!(nimh.count(-1.0, 360.0), ChargeFlow::Normal);
        assert!((nimh.soc - 0.55).abs() < 1e-12);
        nimh.count(-10.0, 3600.0);
        assert_eq!(nimh.soc, 1.0);

        let mut alk = Charge::new(Chemistry::AlkalineAa, 2.5, 0.5);
        assert_eq!(alk.count(-1.0, 360.0), ChargeFlow::Refused);
        assert_eq!(alk.soc, 0.5);
    }

    /// NiMH and lead-acid cells can be recharged; alkaline cells (AA and
    /// 9 V) are primary cells and cannot.
    #[test]
    fn only_nimh_and_lead_acid_are_rechargeable() {
        assert!(Chemistry::NimhAa.is_rechargeable());
        assert!(Chemistry::LeadAcid12V.is_rechargeable());
        assert!(!Chemistry::AlkalineAa.is_rechargeable());
        assert!(!Chemistry::Alkaline9V.is_rechargeable());
    }

    /// Typical capacities a learner can start from: 2.5 Ah alkaline AA,
    /// 2.0 Ah NiMH AA, 0.55 Ah 9 V, 7 Ah lead-acid. Each is a valid full
    /// cell, and each chemistry has a name to show in a menu.
    #[test]
    fn typical_capacities_and_names_for_every_chemistry() {
        let caps: alloc::vec::Vec<f64> = Chemistry::ALL
            .iter()
            .map(|c| c.typical_capacity_ah())
            .collect();
        assert_eq!(caps, [2.5, 2.0, 0.55, 7.0]);
        for chem in Chemistry::ALL {
            assert!(Charge::full(chem, chem.typical_capacity_ah()).is_valid());
            assert!(!chem.name().is_empty());
        }
        assert_eq!(Chemistry::NimhAa.name(), "NiMH AA");
    }

    /// Capacity must be a positive finite number and the state of charge
    /// must lie in `0..=1`; anything else is not a real cell.
    #[test]
    fn charge_validity_needs_positive_capacity_and_soc_in_range() {
        assert!(Charge::full(Chemistry::LeadAcid12V, 7.0).is_valid());
        assert!(!Charge::full(Chemistry::LeadAcid12V, 0.0).is_valid());
        assert!(!Charge::full(Chemistry::LeadAcid12V, f64::NAN).is_valid());
        assert!(!Charge::new(Chemistry::LeadAcid12V, 7.0, 1.5).is_valid());
        assert!(!Charge::new(Chemistry::LeadAcid12V, 7.0, -0.1).is_valid());
    }
}
