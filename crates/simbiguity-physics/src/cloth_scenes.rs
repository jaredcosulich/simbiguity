//! Ready-made cloth and rope scenes from around a house, used by the
//! physics demo and handy as starting points.
//!
//! Every scene is built so that a breeze along `+z` is the interesting
//! one: it blows through the curtain, along the flag and across the rope.
//! [`set_breeze`] sets it.

use crate::cloth::{Cloth, ClothMaterial, Collider};
use crate::error::PhysicsError;
use crate::world::{PhysicsInput, World};
use simbiguity_math::vec::Vec3;

/// First positive zero `j₀,₁` of the Bessel function `J₀` (Abramowitz &
/// Stegun, Table 9.5).
const J01: f64 = 2.404_825_557_695_773;

/// Bessel function of the first kind `J₀(x)` via its alternating power
/// series `Σ (−1)^k (x²/4)^k / (k!)²`.
pub(crate) fn bessel_j0(x: f64) -> f64 {
    let q = -0.25 * x * x;
    let mut term = 1.0;
    let mut sum = 1.0;
    for k in 1..=40 {
        let kf = f64::from(k);
        term *= q / (kf * kf);
        sum += term;
        if simbiguity_math::float::abs(term) <= 1e-16 * simbiguity_math::float::abs(sum) {
            break;
        }
    }
    sum
}

/// Bernoulli's fundamental period `T₁ = 4π √(L / g) / j₀,₁` (seconds) for a
/// uniform hanging chain of length `length` metres in gravity `gravity` m/s².
/// Returns `NaN` if `length` or `gravity` is not positive and finite.
pub fn bernoulli_hanging_chain_period(length: f64, gravity: f64) -> f64 {
    if !(length.is_finite() && length > 0.0 && gravity.is_finite() && gravity > 0.0) {
        return f64::NAN;
    }
    4.0 * core::f64::consts::PI * simbiguity_math::float::sqrt(length / gravity) / J01
}

/// Displaces a vertical hanging chain into a Bernoulli normal mode
/// `x_i = amplitude · J₀(bessel_zero · √(z_i / L))` while keeping every
/// link at its exact rest length.
pub(crate) fn seed_hanging_chain_mode(cloth: &mut Cloth, bessel_zero: f64, amplitude: f64) {
    let segments = cloth.constraints.len();
    if segments == 0 || cloth.positions.len() != segments + 1 {
        return;
    }
    let anchor = cloth.positions[0];
    let link = cloth.constraints[0].rest;
    let mut prev_x = anchor.x;
    let mut prev_y = anchor.y;
    cloth.velocities.fill(Vec3::ZERO);
    for i in 1..=segments {
        let z_frac = (segments - i) as f64 / segments as f64;
        let x =
            anchor.x + amplitude * bessel_j0(bessel_zero * simbiguity_math::float::sqrt(z_frac));
        let dx = x - prev_x;
        let dy = -simbiguity_math::float::sqrt((link * link - dx * dx).max(0.0));
        let y = prev_y + dy;
        cloth.positions[i] = Vec3::new(x, y, anchor.z);
        prev_x = x;
        prev_y = y;
    }
}

/// The five scenes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClothScene {
    /// A curtain 1.4 m wide and 2 m tall hanging from a rail; it sways
    /// when the breeze starts.
    Curtain,
    /// A 2.5 m rope hung between two hooks 2 m apart: a catenary.
    Rope,
    /// A 1.8 m square tablecloth dropped onto a 1 m square table.
    Tablecloth,
    /// A 1.5 × 1 m flag on a pole in a steady 6 m/s wind.
    Flag,
    /// A 1 m chain hung from a single hook and nudged into Bernoulli's
    /// first hanging-chain mode (period 1.668 s).
    HangingChain,
}

impl ClothScene {
    /// The scene for a demo preset number (`0` curtain, `1` rope, `2`
    /// tablecloth, `3` flag, `4` hanging chain).
    pub fn from_index(i: u32) -> Option<Self> {
        match i {
            0 => Some(ClothScene::Curtain),
            1 => Some(ClothScene::Rope),
            2 => Some(ClothScene::Tablecloth),
            3 => Some(ClothScene::Flag),
            4 => Some(ClothScene::HangingChain),
            _ => None,
        }
    }

    /// Where a camera should look and from how far, metres.
    pub fn framing(self) -> (Vec3, f64) {
        match self {
            ClothScene::Curtain => (Vec3::new(0.0, 1.5, 0.0), 4.5),
            ClothScene::Rope => (Vec3::new(0.0, 1.6, 0.0), 4.0),
            ClothScene::Tablecloth => (Vec3::new(0.0, 0.6, 0.0), 4.0),
            ClothScene::Flag => (Vec3::new(0.0, 2.2, 0.8), 5.0),
            ClothScene::HangingChain => (Vec3::new(0.0, 1.5, 0.0), 2.5),
        }
    }

    /// A world holding the scene, gravity on.
    pub fn build(self) -> Result<World, PhysicsError> {
        let mut w = World::new();
        let cloth = match self {
            ClothScene::Curtain => curtain()?,
            ClothScene::Rope => rope()?,
            ClothScene::Tablecloth => tablecloth()?,
            ClothScene::Flag => flag()?,
            ClothScene::HangingChain => hanging_chain()?,
        };
        w.add_cloth(cloth);
        Ok(w)
    }
}

/// Queues a breeze of `speed` m/s along `+z` on every cloth in `world`,
/// applied at the start of the next step.
pub fn set_breeze(world: &mut World, speed: f64) {
    for i in 0..world.cloths.len() {
        world.apply(PhysicsInput::SetWind {
            cloth: crate::id::ClothId(i),
            velocity: Vec3::new(0.0, 0.0, speed),
        });
    }
}

fn curtain() -> Result<Cloth, PhysicsError> {
    let (cols, rows) = (28, 40);
    let mut c = Cloth::grid(
        Vec3::new(-0.7, 2.4, 0.0),
        Vec3::new(1.4, 0.0, 0.0),
        Vec3::new(0.0, -2.0, 0.0),
        cols,
        rows,
        0.6,
        ClothMaterial::default(),
    )?;
    for i in 0..=cols {
        c.pin(c.index(i, 0))?;
    }
    c.drag_coefficient = 1.28;
    c.damping = 0.2;
    // The rail it hangs from, and the floor.
    c.colliders.push(Collider::Capsule {
        a: Vec3::new(-0.85, 2.43, 0.0),
        b: Vec3::new(0.85, 2.43, 0.0),
        radius: 0.02,
    });
    c.colliders.push(Collider::Plane {
        normal: Vec3::Y,
        offset: 0.0,
    });
    Ok(c)
}

fn rope() -> Result<Cloth, PhysicsError> {
    let mut c = Cloth::rope(
        Vec3::new(-1.0, 2.0, 0.0),
        Vec3::new(1.0, 2.0, 0.0),
        2.5,
        64,
        1.0,
    )?;
    c.damping = 0.5;
    Ok(c)
}

fn tablecloth() -> Result<Cloth, PhysicsError> {
    let mut c = Cloth::grid(
        Vec3::new(-0.9, 1.2, -0.9),
        Vec3::new(1.8, 0.0, 0.0),
        Vec3::new(0.0, 0.0, 1.8),
        30,
        30,
        0.4,
        ClothMaterial::default(),
    )?;
    c.drag_coefficient = 1.28;
    c.damping = 0.5;
    c.colliders.push(Collider::Box {
        center: Vec3::new(0.0, 0.75, 0.0),
        half: Vec3::new(0.5, 0.03, 0.5),
    });
    c.colliders.push(Collider::Plane {
        normal: Vec3::Y,
        offset: 0.0,
    });
    for (x, z) in [(-0.45, -0.45), (0.45, -0.45), (-0.45, 0.45), (0.45, 0.45)] {
        c.colliders.push(Collider::Capsule {
            a: Vec3::new(x, 0.0, z),
            b: Vec3::new(x, 0.72, z),
            radius: 0.03,
        });
    }
    Ok(c)
}

fn flag() -> Result<Cloth, PhysicsError> {
    let (cols, rows) = (30, 20);
    let mut c = Cloth::grid(
        Vec3::new(0.0, 3.0, 0.03),
        Vec3::new(0.0, 0.0, 1.5),
        Vec3::new(0.0, -1.0, 0.0),
        cols,
        rows,
        0.15,
        ClothMaterial::default(),
    )?;
    for j in 0..=rows {
        c.pin(c.index(0, j))?;
    }
    c.drag_coefficient = 1.28;
    c.damping = 0.1;
    c.wind = Vec3::new(0.0, 0.0, 6.0);
    c.colliders.push(Collider::Capsule {
        a: Vec3::new(0.0, 0.0, 0.0),
        b: Vec3::new(0.0, 3.1, 0.0),
        radius: 0.025,
    });
    Ok(c)
}

fn hanging_chain() -> Result<Cloth, PhysicsError> {
    let mut c = Cloth::rope(
        Vec3::new(0.0, 2.0, 0.0),
        Vec3::new(0.0, 1.0, 0.0),
        1.0,
        64,
        1.0,
    )?;
    c.unpin(64)?;
    seed_hanging_chain_mode(&mut c, J01, 0.06);
    Ok(c)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The demo picks a scene by number: 0 to 4 are the curtain, rope,
    /// tablecloth, flag and hanging chain, and any other number is no scene
    /// at all.
    #[test]
    fn scenes_are_numbered_for_the_demo() {
        assert_eq!(ClothScene::from_index(0), Some(ClothScene::Curtain));
        assert_eq!(ClothScene::from_index(1), Some(ClothScene::Rope));
        assert_eq!(ClothScene::from_index(2), Some(ClothScene::Tablecloth));
        assert_eq!(ClothScene::from_index(3), Some(ClothScene::Flag));
        assert_eq!(ClothScene::from_index(4), Some(ClothScene::HangingChain));
        assert_eq!(ClothScene::from_index(5), None);
    }

    /// Every scene builds a world with exactly one cloth that steps
    /// without error, and the camera framing looks at something above the
    /// floor from a positive distance.
    #[test]
    fn every_scene_builds_and_steps() {
        for i in 0..5 {
            let scene = ClothScene::from_index(i).unwrap();
            let mut w = scene.build().unwrap();
            assert_eq!(w.cloths.len(), 1);
            w.step(1.0 / 60.0).unwrap();
            let (target, distance) = scene.framing();
            assert!(target.y > 0.0 && distance > 0.0);
        }
    }

    /// `bessel_j0` returns 1 at zero, vanishes at `j₀,₁` and `j₀,₂`, and
    /// agrees with tabulated values so hanging-chain mode seeding is accurate.
    #[test]
    fn bessel_j0_matches_reference_values_and_zeros() {
        assert!((bessel_j0(0.0) - 1.0).abs() < 1e-15);
        assert!(bessel_j0(J01).abs() < 1e-14);
        assert!(bessel_j0(5.520_078_110_286_311).abs() < 1e-13);
        assert!((bessel_j0(1.0) - 0.765_197_686_557_966_6).abs() < 1e-14);
        assert!((bessel_j0(-1.0) - bessel_j0(1.0)).abs() < 1e-15);
    }

    /// `seed_hanging_chain_mode` places particles on the Bessel mode shape
    /// while preserving exact rest link lengths, zeroes velocities, and
    /// ignores empty or mismatched cloth buffers safely.
    #[test]
    fn seed_hanging_chain_mode_preserves_link_lengths_and_handles_empty() {
        let mut c = Cloth::rope(
            Vec3::new(0.0, 2.0, 0.0),
            Vec3::new(0.0, 1.0, 0.0),
            1.0,
            64,
            1.0,
        )
        .unwrap();
        c.unpin(64).unwrap();
        c.velocities[32] = Vec3::new(1.0, 2.0, 3.0);
        seed_hanging_chain_mode(&mut c, J01, 0.02);

        assert_eq!(c.positions[0], Vec3::new(0.0, 2.0, 0.0));
        assert!((c.positions[64].x - 0.02).abs() < 1e-14);
        assert!(c.velocities.iter().all(|v| *v == Vec3::ZERO));
        assert!((c.polyline_length() - 1.0).abs() < 1e-12);

        let mut degenerate = c.clone();
        degenerate.constraints.clear();
        let before = degenerate.positions.clone();
        seed_hanging_chain_mode(&mut degenerate, J01, 0.05);
        assert_eq!(degenerate.positions, before);
    }

    /// `bernoulli_hanging_chain_period` evaluates `4π √(L/g) / j₀,₁` for valid
    /// inputs (1.668368 s for 1 m at 9.81 m/s²) and returns `NaN` for invalid
    /// lengths or gravities.
    #[test]
    fn bernoulli_hanging_chain_period_matches_formula_and_guards_invalid() {
        let t1 = bernoulli_hanging_chain_period(1.0, 9.81);
        assert!((t1 - 1.668_368).abs() < 1e-6, "t1={t1}");
        let t_4m = bernoulli_hanging_chain_period(4.0, 9.81);
        assert!((t_4m - 2.0 * t1).abs() < 1e-12);
        assert!(bernoulli_hanging_chain_period(0.0, 9.81).is_nan());
        assert!(bernoulli_hanging_chain_period(-1.0, 9.81).is_nan());
        assert!(bernoulli_hanging_chain_period(1.0, 0.0).is_nan());
        assert!(bernoulli_hanging_chain_period(f64::NAN, 9.81).is_nan());
        assert!(bernoulli_hanging_chain_period(1.0, f64::INFINITY).is_nan());
    }

    /// The curtain hangs still until a breeze is set. A 1.5 m/s breeze
    /// along +z is an input like any other, so after a second of it the
    /// curtain has been pushed forward, along +z.
    #[test]
    fn breeze_pushes_the_curtain_along_plus_z() {
        let mut w = ClothScene::Curtain.build().unwrap();
        assert_eq!(w.cloths[0].wind, Vec3::ZERO);
        set_breeze(&mut w, 1.5);
        for _ in 0..60 {
            w.step(1.0 / 60.0).unwrap();
        }
        assert_eq!(w.cloths[0].wind, Vec3::new(0.0, 0.0, 1.5));
        let furthest = w.cloths[0]
            .positions
            .iter()
            .map(|p| p.z)
            .fold(f64::MIN, f64::max);
        assert!(furthest > 0.05, "furthest {furthest}");
    }

    /// The flag is the one scene with wind from the start: 6 m/s along +z,
    /// so it streams out from its pole.
    #[test]
    fn flag_flies_in_its_own_wind() {
        let w = ClothScene::Flag.build().unwrap();
        assert_eq!(w.cloths[0].wind, Vec3::new(0.0, 0.0, 6.0));
    }
}
