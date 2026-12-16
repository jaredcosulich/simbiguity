//! Named animal coat-pattern presets.
//!
//! Each preset bundles a validated [`Model`], a suggested default [`Domain`],
//! and an initialization strategy (`seed_pattern`) so callers and demos can
//! reproduce distinctive biological markings deterministically from a seed.

use crate::domain::Domain;
use crate::models::{GiererMeinhardt, GrayScott, Model, Schnakenberg};
use crate::pattern::Pattern;
use crate::MorphogenesisError;

/// Named biological coat-pattern presets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Preset {
    /// Leopard spots (Schnakenberg kinetics: spots on a wide body, rings on a
    /// narrow tail under the exact same parameters).
    Leopard,
    /// Zebra stripes (Gray–Scott stripe/labyrinth regime).
    Zebra,
    /// Cheetah dense spots (higher-`γ` Schnakenberg kinetics with shorter
    /// wavelength).
    Cheetah,
    /// Giraffe reticulated polygons (Gray–Scott inverted-spot / hole regime).
    Giraffe,
    /// Pufferfish labyrinthine mazes (Gray–Scott maze regime).
    Pufferfish,
    /// Gray–Scott mitosis: spots that grow, elongate, and divide (Pearson 1993).
    Mitosis,
    /// Gierer–Meinhardt spotted coat (classic short-range activator,
    /// long-range inhibitor with mild saturation).
    GiererMeinhardtSpots,
}

impl Preset {
    /// Human-readable name of this preset.
    pub fn name(self) -> &'static str {
        match self {
            Preset::Leopard => "Leopard",
            Preset::Zebra => "Zebra",
            Preset::Cheetah => "Cheetah",
            Preset::Giraffe => "Giraffe",
            Preset::Pufferfish => "Pufferfish",
            Preset::Mitosis => "Gray–Scott Mitosis",
            Preset::GiererMeinhardtSpots => "Gierer–Meinhardt Spots",
        }
    }

    /// Reaction–diffusion [`Model`] parameters for this preset.
    pub fn model(self) -> Model {
        match self {
            Preset::Leopard => leopard_model(),
            Preset::Zebra => zebra_model(),
            Preset::Cheetah => cheetah_model(),
            Preset::Giraffe => giraffe_model(),
            Preset::Pufferfish => pufferfish_model(),
            Preset::Mitosis => mitosis_model(),
            Preset::GiererMeinhardtSpots => gierer_meinhardt_spots_model(),
        }
    }
}

/// Leopard coat kinetics: Schnakenberg (`a = 0.1, b = 0.9, γ = 1.0, D_u = 1.0, D_v = 20.0`).
///
/// Forms hexagonal spots on a wide body (`λ* ≈ 12.4`) and transverse rings on a
/// narrow cylinder tail (`C < λ*`).
pub fn leopard_model() -> Model {
    Model::Schnakenberg(Schnakenberg {
        a: 0.1,
        b: 0.9,
        gamma: 1.0,
        d_u: 1.0,
        d_v: 20.0,
    })
}

/// Zebra stripe kinetics: Gray–Scott (`F = 0.042, k = 0.060, D_u = 0.16, D_v = 0.08`).
pub fn zebra_model() -> Model {
    Model::GrayScott(GrayScott {
        feed: 0.042,
        kill: 0.060,
        d_u: 0.16,
        d_v: 0.08,
    })
}

/// Cheetah dense-spot kinetics: Schnakenberg (`a = 0.08, b = 0.92, γ = 2.2, D_u = 1.0, D_v = 22.0`).
pub fn cheetah_model() -> Model {
    Model::Schnakenberg(Schnakenberg {
        a: 0.08,
        b: 0.92,
        gamma: 2.2,
        d_u: 1.0,
        d_v: 22.0,
    })
}

/// Giraffe reticulated-patch kinetics: Gray–Scott (`F = 0.046, k = 0.0594, D_u = 0.16, D_v = 0.08`).
pub fn giraffe_model() -> Model {
    Model::GrayScott(GrayScott {
        feed: 0.046,
        kill: 0.0594,
        d_u: 0.16,
        d_v: 0.08,
    })
}

/// Pufferfish labyrinth kinetics: Gray–Scott (`F = 0.029, k = 0.057, D_u = 0.16, D_v = 0.08`).
pub fn pufferfish_model() -> Model {
    Model::GrayScott(GrayScott {
        feed: 0.029,
        kill: 0.057,
        d_u: 0.16,
        d_v: 0.08,
    })
}

/// Gray–Scott mitosis kinetics (`F = 0.028, k = 0.062, D_u = 0.16, D_v = 0.08`):
/// isolated spots elongate into dumbbells and divide until the domain fills.
pub fn mitosis_model() -> Model {
    Model::GrayScott(GrayScott {
        feed: 0.028,
        kill: 0.062,
        d_u: 0.16,
        d_v: 0.08,
    })
}

/// Gierer–Meinhardt activator–inhibitor spot kinetics (`ρ₀ = 0.02, μ_u = 1.0, μ_v = 1.5, κ = 0.05, γ = 1.0, D_u = 0.5, D_v = 15.0`).
pub fn gierer_meinhardt_spots_model() -> Model {
    Model::GiererMeinhardt(GiererMeinhardt {
        rho_0: 0.02,
        mu_u: 1.0,
        mu_v: 1.5,
        kappa: 0.05,
        gamma: 1.0,
        d_u: 0.5,
        d_v: 15.0,
    })
}

/// Builds a seeded leopard-spot pattern on a `width × height` periodic plane.
pub fn leopard(width: usize, height: usize, seed: u64) -> Result<Pattern, MorphogenesisError> {
    let domain = Domain::plane(width, height, 1.0)?;
    let mut p = Pattern::new(leopard_model(), domain, seed)?;
    p.seed_noise(0.05);
    Ok(p)
}

/// Builds a seeded zebra-stripe pattern on a `width × height` periodic plane.
pub fn zebra(width: usize, height: usize, seed: u64) -> Result<Pattern, MorphogenesisError> {
    let domain = Domain::plane(width, height, 1.0)?;
    let mut p = Pattern::new(zebra_model(), domain, seed)?;
    p.seed_gray_scott_stripes();
    Ok(p)
}

/// Builds a seeded cheetah-spot pattern on a `width × height` periodic plane.
pub fn cheetah(width: usize, height: usize, seed: u64) -> Result<Pattern, MorphogenesisError> {
    let domain = Domain::plane(width, height, 1.0)?;
    let mut p = Pattern::new(cheetah_model(), domain, seed)?;
    p.seed_noise(0.05);
    Ok(p)
}

/// Builds a seeded giraffe-patch pattern on a `width × height` periodic plane.
pub fn giraffe(width: usize, height: usize, seed: u64) -> Result<Pattern, MorphogenesisError> {
    let domain = Domain::plane(width, height, 1.0)?;
    let mut p = Pattern::new(giraffe_model(), domain, seed)?;
    p.seed_gray_scott_scattered(18, 3);
    Ok(p)
}

/// Builds a seeded pufferfish-maze pattern on a `width × height` periodic plane.
pub fn pufferfish(width: usize, height: usize, seed: u64) -> Result<Pattern, MorphogenesisError> {
    let domain = Domain::plane(width, height, 1.0)?;
    let mut p = Pattern::new(pufferfish_model(), domain, seed)?;
    p.seed_gray_scott_scattered(14, 3);
    Ok(p)
}

/// Builds a Gray–Scott mitosis pattern initialized with a small central cluster
/// of spots ready to divide.
pub fn mitosis(width: usize, height: usize, seed: u64) -> Result<Pattern, MorphogenesisError> {
    let domain = Domain::plane(width, height, 1.0)?;
    let mut p = Pattern::new(mitosis_model(), domain, seed)?;
    p.seed_spot(0.5, 0.5, 0.06);
    p.seed_spot(0.36, 0.44, 0.045);
    p.seed_spot(0.64, 0.56, 0.045);
    Ok(p)
}

/// Builds a seeded pattern for any [`Preset`] on a `width × height` plane.
pub fn from_preset(
    preset: Preset,
    width: usize,
    height: usize,
    seed: u64,
) -> Result<Pattern, MorphogenesisError> {
    match preset {
        Preset::Leopard => leopard(width, height, seed),
        Preset::Zebra => zebra(width, height, seed),
        Preset::Cheetah => cheetah(width, height, seed),
        Preset::Giraffe => giraffe(width, height, seed),
        Preset::Pufferfish => pufferfish(width, height, seed),
        Preset::Mitosis => mitosis(width, height, seed),
        Preset::GiererMeinhardtSpots => {
            let domain = Domain::plane(width, height, 1.0)?;
            let mut p = Pattern::new(gierer_meinhardt_spots_model(), domain, seed)?;
            p.seed_noise(0.05);
            Ok(p)
        }
    }
}
