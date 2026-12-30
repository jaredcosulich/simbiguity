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

/// The four scenes.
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
}

impl ClothScene {
    /// The scene for a demo preset number (`0` curtain, `1` rope, `2`
    /// tablecloth, `3` flag).
    pub fn from_index(i: u32) -> Option<Self> {
        match i {
            0 => Some(ClothScene::Curtain),
            1 => Some(ClothScene::Rope),
            2 => Some(ClothScene::Tablecloth),
            3 => Some(ClothScene::Flag),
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

#[cfg(test)]
mod tests {
    use super::*;

    /// The demo picks a scene by number: 0 to 3 are the curtain, rope,
    /// tablecloth and flag, and any other number is no scene at all.
    #[test]
    fn scenes_are_numbered_for_the_demo() {
        assert_eq!(ClothScene::from_index(0), Some(ClothScene::Curtain));
        assert_eq!(ClothScene::from_index(1), Some(ClothScene::Rope));
        assert_eq!(ClothScene::from_index(2), Some(ClothScene::Tablecloth));
        assert_eq!(ClothScene::from_index(3), Some(ClothScene::Flag));
        assert_eq!(ClothScene::from_index(4), None);
    }

    /// Every scene builds a world with exactly one cloth that steps
    /// without error, and the camera framing looks at something above the
    /// floor from a positive distance.
    #[test]
    fn every_scene_builds_and_steps() {
        for i in 0..4 {
            let scene = ClothScene::from_index(i).unwrap();
            let mut w = scene.build().unwrap();
            assert_eq!(w.cloths.len(), 1);
            w.step(1.0 / 60.0).unwrap();
            let (target, distance) = scene.framing();
            assert!(target.y > 0.0 && distance > 0.0);
        }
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
