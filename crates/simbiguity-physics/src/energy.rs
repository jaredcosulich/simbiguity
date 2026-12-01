#[derive(Debug, Clone, Copy, Default)]
pub struct Energy {
    pub kinetic: f64,
    pub potential_gravity: f64,
    pub potential_spring: f64,
}
impl Energy {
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
