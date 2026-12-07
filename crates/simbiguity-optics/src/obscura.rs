//! The camera obscura: a dark room with a small hole, and the garden
//! outside painted upside down on the far wall.
//!
//! This puts [`crate::aperture`] together for one instrument. Given the
//! hole and how far away the wall is, [`CameraObscura::image`] says how
//! bright the picture is, how blurred, how big the garden appears, and
//! how the hole compares with the sharpest one possible. A renderer can
//! take those plain numbers and draw the picture (simbiguity's renderer
//! does it with a projected-image light), but nothing here knows about
//! rendering.

use crate::aperture::{f_number, image_illuminance, rayleigh_optimum, Pinhole};
use crate::error::{positive, OpticsError};

/// A dark room with a round hole in one wall.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CameraObscura {
    /// The hole's diameter, metres.
    pub hole: f64,
    /// From the hole to the wall the image falls on, metres.
    pub screen_distance: f64,
    /// The wavelength blur is worked out for, metres.
    pub wavelength: f64,
}

/// What the picture on the wall is like.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ObscuraImage {
    /// Illuminance at the picture's centre, lux.
    pub illuminance: f64,
    /// The disc each point of the scene smears into, metres.
    pub blur: f64,
    /// The hole that would give the sharpest picture, metres.
    pub optimum_hole: f64,
    /// The room's f-number (screen distance over hole).
    pub f_number: f64,
    /// Image size over object size for the scene (negative: upside down).
    pub magnification: f64,
}

impl CameraObscura {
    /// A room whose wall is `screen_distance` metres from a hole `hole`
    /// metres across, with blur worked out at `wavelength`.
    pub fn new(
        hole: f64,
        screen_distance: f64,
        wavelength: f64,
    ) -> Result<CameraObscura, OpticsError> {
        Ok(CameraObscura {
            hole: positive(hole, "hole diameter")?,
            screen_distance: positive(screen_distance, "screen distance")?,
            wavelength: positive(wavelength, "wavelength")?,
        })
    }

    /// The picture of a scene of `luminance` cd/m² that is
    /// `scene_distance` metres outside the hole.
    pub fn image(&self, luminance: f64, scene_distance: f64) -> Result<ObscuraImage, OpticsError> {
        let s = self.screen_distance;
        let pin = Pinhole::new(self.hole)?;
        Ok(ObscuraImage {
            illuminance: image_illuminance(luminance, self.hole, s, 0.0)?,
            blur: pin.blur(s, scene_distance, self.wavelength)?,
            optimum_hole: rayleigh_optimum(s, self.wavelength)?,
            f_number: f_number(s, self.hole)?,
            magnification: -s / positive(scene_distance, "scene distance")?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::aperture::GREEN;

    /// A 3 m room with Rayleigh's 2.44 mm hole, looking at a 1000 cd/m²
    /// garden 20 m away: about half a millilux, f/1230, the hole already
    /// the best possible, and a tree 20 m away shrunk to 3/20 of its size
    /// and turned upside down.
    #[test]
    fn a_three_metre_room() {
        let room = CameraObscura::new(2.44e-3, 3.0, GREEN).unwrap();
        let img = room.image(1000.0, 20.0).unwrap();
        assert!((img.illuminance - 5.2e-4).abs() < 5.2e-6, "{img:?}");
        assert!((img.optimum_hole - 2.44e-3).abs() < 1e-5);
        assert!((img.f_number - 1229.5).abs() < 0.1);
        assert!((img.magnification + 0.15).abs() < 1e-12);
        // Geometry (≈ 2.8 mm) and diffraction (≈ 1.65 mm) combine to ≈ 3.3 mm.
        assert!(img.blur > 3.0e-3 && img.blur < 3.5e-3, "{}", img.blur);
    }

    /// Opening the hole from 2 mm to 8 mm makes the picture 16 times
    /// brighter and, past the optimum, blurrier: the camera obscura's
    /// trade-off between seeing it at all and seeing it sharply.
    #[test]
    fn a_wider_hole_is_brighter_and_blurrier() {
        let small = CameraObscura::new(2e-3, 3.0, GREEN)
            .unwrap()
            .image(1000.0, 20.0)
            .unwrap();
        let big = CameraObscura::new(8e-3, 3.0, GREEN)
            .unwrap()
            .image(1000.0, 20.0)
            .unwrap();
        assert!((big.illuminance / small.illuminance - 16.0).abs() < 1e-9);
        assert!(big.blur > 2.0 * small.blur);
    }

    /// A room with no hole, or a wall at no distance, is refused.
    #[test]
    fn impossible_rooms_are_refused() {
        assert!(CameraObscura::new(0.0, 3.0, GREEN).is_err());
        assert!(CameraObscura::new(2e-3, -3.0, GREEN).is_err());
    }
}
