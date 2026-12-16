//! Shared [`ScalarField2`] adapter methods for [`RiverField`].

use simbiguity_core::field::rasterize;
use simbiguity_core::{ScalarField2, Simulation};

use crate::error::RiversError;
use crate::field::RiverField;

impl RiverField {
    /// Sets per-cell rainfall rates (m/s) by sampling any [`ScalarField2`] at
    /// each grid cell centre.
    pub fn set_rain_from_field(&mut self, rain: &impl ScalarField2) -> Result<(), RiversError> {
        let state = self.state();
        let rates = rasterize(rain, state.width(), state.height(), state.cell_size());
        self.set_rain_field(&rates)
    }
}

#[cfg(test)]
mod tests {
    use alloc::vec;
    use simbiguity_core::field::{from_fn, ConstantField2};
    use simbiguity_core::{Seconds, Simulation};

    use crate::{Boundary, RiverField};

    /// Verifies RiverField::set_rain_from_field produces the exact same water
    /// volume and cell depths as set_rain_field with manually sampled rates and
    /// propagates validation errors for negative rainfall.
    #[test]
    fn set_rain_from_field_matches_slice_setter() {
        let w = 8;
        let h = 6;
        let dx = 10.0;
        let bed = vec![0.0; w * h];
        let mut via_field = RiverField::new(w, h, &bed, dx, 0.03).expect("construct field river");
        let mut via_slice = RiverField::new(w, h, &bed, dx, 0.03).expect("construct slice river");
        for r in [&mut via_field, &mut via_slice] {
            r.set_boundaries(
                Boundary::Closed,
                Boundary::Closed,
                Boundary::Closed,
                Boundary::Closed,
            );
        }

        let rain = from_fn(|x, z| 1.0e-5 + 1.0e-7 * x + 2.0e-7 * z);
        via_field
            .set_rain_from_field(&rain)
            .expect("set_rain_from_field should succeed");
        let mut manual = vec![0.0; w * h];
        for row in 0..h {
            for col in 0..w {
                let x = (col as f64 + 0.5) * dx;
                let z = (row as f64 + 0.5) * dx;
                manual[row * w + col] = 1.0e-5 + 1.0e-7 * x + 2.0e-7 * z;
            }
        }
        via_slice
            .set_rain_field(&manual)
            .expect("set_rain_field should succeed");

        via_field.step(Seconds(10.0));
        via_slice.step(Seconds(10.0));
        assert_eq!(via_field.state().depth(), via_slice.state().depth());
        assert_eq!(
            via_field.water_volume().to_bits(),
            via_slice.water_volume().to_bits()
        );

        assert!(via_field
            .set_rain_from_field(&ConstantField2(-1.0e-5))
            .is_err());
    }
}
