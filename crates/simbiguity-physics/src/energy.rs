//! Energy bookkeeping: the quantity a good integrator should (nearly) conserve.

/// A breakdown of a world's mechanical energy, in joules.
///
/// Watching [`Energy::total`] over time is the classic way to tell a good
/// integrator from a bad one: without friction or damping it should stay
/// (almost) constant.
#[derive(Debug, Clone, Copy, Default)]
pub struct Energy {
    /// Energy of motion, the sum of ½·m·v² over moving particles, in joules.
    pub kinetic: f64,
    /// Stored gravitational energy (uniform gravity m·g·h plus attractor and
    /// mutual-gravity −G·M·m / r terms), in joules.
    pub potential_gravity: f64,
    /// Stored elastic energy, ½·k·x² summed over stretched springs, in joules.
    pub potential_spring: f64,
}
impl Energy {
    /// Total mechanical energy: kinetic plus both potentials, in joules.
    pub fn total(&self) -> f64 {
        self.kinetic + self.potential_gravity + self.potential_spring
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifies that total energy is the sum of kinetic and potential.
    #[test]
    fn test_energy_total() {
        let e = Energy {
            kinetic: 10.0,
            potential_gravity: 20.0,
            potential_spring: 30.0,
        };
        assert_eq!(e.total(), 60.0);
    }
}
