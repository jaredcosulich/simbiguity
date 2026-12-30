//! Readout diagnostics for moisture sheets (coffee-ring contrast and grain
//! spread anisotropy).

use simbiguity_math::float;
use simbiguity_moisture::Sheet;

/// Computes `(ring_ratio, grain_aspect)` for the readouts panel:
/// - `ring_ratio`: peak stain at the rim divided by stain at the sheet centre;
/// - `grain_aspect`: horizontal-to-vertical wetted-spread standard-deviation ratio.
pub(crate) fn sheet_diagnostics(sheet: &Sheet) -> (f64, f64) {
    let (w, h) = sheet.dimensions();
    let cx = w / 2;
    let cy = h / 2;
    let center_stain = sheet.stain(cx, cy);
    let mut peak_rim = 0.0f64;
    for r in 2..(w / 2) {
        for &(px, py) in &[
            (cx + r, cy),
            (cx - r, cy),
            (cx, cy + r),
            (cx, cy.saturating_sub(r)),
        ] {
            if px < w && py < h {
                peak_rim = peak_rim.max(sheet.stain(px, py));
            }
        }
    }
    let ring_ratio = if center_stain > 1e-6 {
        peak_rim / center_stain
    } else if peak_rim > 1e-6 {
        9.99
    } else {
        1.0
    };

    let (mut sum_w, mut mx, mut my) = (0.0, 0.0, 0.0);
    for y in 0..h {
        for x in 0..w {
            let wt = sheet.moisture_content(x, y) + sheet.stain(x, y);
            if wt > 1e-6 {
                sum_w += wt;
                mx += wt * x as f64;
                my += wt * y as f64;
            }
        }
    }
    let aspect = if sum_w > 1e-9 {
        mx /= sum_w;
        my /= sum_w;
        let (mut vx, mut vy) = (0.0, 0.0);
        for y in 0..h {
            for x in 0..w {
                let wt = sheet.moisture_content(x, y) + sheet.stain(x, y);
                if wt > 1e-6 {
                    let dx = x as f64 - mx;
                    let dy = y as f64 - my;
                    vx += wt * dx * dx;
                    vy += wt * dy * dy;
                }
            }
        }
        if vy > 1e-9 {
            float::sqrt(vx / vy)
        } else {
            1.0
        }
    } else {
        1.0
    };

    (ring_ratio, aspect)
}

#[cfg(test)]
mod tests {
    use super::*;
    use simbiguity_math::Vec2;
    use simbiguity_moisture::SheetMaterial;

    /// A completely dry sheet reports neutral `(1.0, 1.0)` diagnostics.
    #[test]
    fn sheet_diagnostics_dry_sheet_is_neutral() {
        let sheet = Sheet::from_catalog(11, 11, 1.5e-3, 0.3e-3, "paper").unwrap();
        let (ring, aspect) = sheet_diagnostics(&sheet);
        assert_eq!(ring, 1.0);
        assert_eq!(aspect, 1.0);
    }

    /// Anisotropic paper wicking reports a horizontal-to-vertical aspect ratio above 1.2.
    #[test]
    fn sheet_diagnostics_detects_anisotropic_grain_spread() {
        let catalog = simbiguity_materials::find("paper").unwrap();
        let mat = SheetMaterial::from_material(catalog, 0.12e-3)
            .unwrap()
            .with_grain_anisotropy(3.2, 0.55)
            .unwrap();
        let mut sheet = Sheet::new(21, 21, 1.5e-3, mat)
            .unwrap()
            .with_evaporation(false);
        let (pw, ph) = sheet.physical_size();
        sheet
            .drip_solute(Vec2::new(pw * 0.5, ph * 0.5), 4.0e-9, 1.0, 3.0e-3)
            .unwrap();
        for _ in 0..20 {
            sheet.step_seconds(1.0);
        }
        let (_ring, aspect) = sheet_diagnostics(&sheet);
        assert!(aspect > 1.2, "expected aspect > 1.2, got {aspect:.3}");
    }
}
