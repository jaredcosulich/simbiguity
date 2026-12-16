//! # Optics quickstart: thin-lens 2f imaging
//!
//! Evaluates the thin-lens equation `1/u + 1/v = 1/f` for a converging lens
//! with focal length `f = 0.05 m` and an object at `u = 2f = 0.10 m`:
//!
//! - image distance: `v = 0.10 m` (real image behind the lens)
//! - magnification: `m = -v / u = -1.0` (same size, inverted)
//!
//! Run it with:
//!
//! ```text
//! cargo run -p simbiguity-optics --example optics_quickstart
//! ```

use simbiguity_optics::{OpticsError, ThinLens};

struct Quickstart {
    image_distance_m: f64,
    magnification: f64,
    is_real: bool,
    is_inverted: bool,
}

fn run() -> Result<Quickstart, OpticsError> {
    let img = ThinLens::new(0.05)?.image(0.10)?;
    Ok(Quickstart {
        image_distance_m: img.distance,
        magnification: img.magnification,
        is_real: img.is_real(),
        is_inverted: img.is_inverted(),
    })
}

fn main() -> Result<(), OpticsError> {
    let q = run()?;
    println!("Thin lens: f = 0.05 m, object at u = 2f = 0.10 m");
    println!(
        "  image distance: {:.4} m (textbook v = 2f = 0.1000 m)",
        q.image_distance_m
    );
    println!(
        "  magnification:  {:.4}   (textbook m = -v/u = -1.0000, real={}, inverted={})",
        q.magnification, q.is_real, q.is_inverted
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Placing an object at 2f (0.10 m) in front of a 0.05 m converging lens
    /// produces a real inverted image at 2f (0.10 m) with magnification -1.
    #[test]
    fn object_at_two_f_images_at_two_f_inverted() {
        let q: Quickstart = run().expect("2f object has a finite real image");
        assert!(
            (q.image_distance_m - 0.10).abs() < 1e-12,
            "distance = {}",
            q.image_distance_m
        );
        assert!(
            (q.magnification + 1.0).abs() < 1e-12,
            "magnification = {}",
            q.magnification
        );
        assert!(q.is_real && q.is_inverted);
    }
}
