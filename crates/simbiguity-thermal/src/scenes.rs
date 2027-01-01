//! Ready-made thermal networks for demos and lessons.
//!
//! Each scene is an ordinary [`ThermalNetwork`] built from catalog materials,
//! plus the names of the temperatures and heat flows worth watching. They are
//! deliberately small, so a learner can draw each one as a circuit:
//!
//! - [`tea_cup`]: a cup of tea cooling on a table.
//! - [`fire_warms_room`]: a cold room warmed by a fire, losing heat through
//!   a brick wall and a single-glazed window.
//! - [`lamp_and_shade`]: a lamp left on, its bulb's wasted power warming a
//!   linen lampshade.

use alloc::vec;
use alloc::vec::Vec;

use crate::error::ThermalError;
pub use crate::fin::{
    pin_fin, pin_fin_ml, pin_fin_profile_celsius, settle_network, FinTip, PinFinParams,
};
use crate::materials::{
    heat_capacity, heat_capacity_of_volume, radiating_surface, still_air, wall,
};
use crate::network::{celsius_to_kelvin, LinkId, LinkKind, NodeId, ThermalNetwork};

/// Heat-transfer coefficient on the outside of a building in a light wind,
/// W/(m²·K). Building standards use about 25 (ISO 6946, outside surface
/// resistance 0.04 m²·K/W).
pub const OUTSIDE_AIR_CONVECTION: f64 = 25.0;

/// Heat-transfer coefficient on the inside of a wall or window, W/(m²·K).
/// ISO 6946 gives an inside surface resistance of 0.13 m²·K/W, about 7.7.
pub const INSIDE_AIR_CONVECTION: f64 = 7.7;

/// A named temperature worth watching.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Probe {
    /// What it is, for a legend ("tea", "room air").
    pub name: &'static str,
    /// Its node.
    pub node: NodeId,
}

/// A named heat flow worth watching.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Gauge {
    /// What it is ("through the window").
    pub name: &'static str,
    /// Its link.
    pub link: LinkId,
}

/// A network ready to step, with what to show and the switchable heater.
#[derive(Debug, Clone, PartialEq)]
pub struct Scene {
    /// The network itself.
    pub network: ThermalNetwork,
    /// Temperatures to plot, in legend order.
    pub probes: Vec<Probe>,
    /// Heat flows to read out.
    pub gauges: Vec<Gauge>,
    /// The node a heater, fire or bulb pours its power into, if any.
    pub heater: Option<NodeId>,
    /// The heater's power when switched on, W.
    pub heater_watts: f64,
    /// A comfortable step for this scene, s: well under its fastest time
    /// constant, so the curves look smooth.
    pub step: f64,
}

/// A 250 ml cup of tea at 80 °C in a 300 g porcelain mug, on a table in a
/// 20 °C room. It loses heat by convection from its surface and sides and by
/// radiation; the mug soaks up some heat first. With no heater.
pub fn tea_cup() -> Result<Scene, ThermalError> {
    let mut net = ThermalNetwork::new();
    let hot = celsius_to_kelvin(80.0);
    let tea = net.add_mass(heat_capacity("water", 0.25)?, hot)?;
    let mug = net.add_mass(heat_capacity("porcelain", 0.3)?, celsius_to_kelvin(20.0))?;
    let room = net.add_boundary(celsius_to_kelvin(20.0))?;
    // Tea wets the inside of the mug (≈ 0.025 m²); water against a wall in
    // free convection, h ≈ 300 W/(m²·K) (Incropera Table 1.1: 50–1000).
    let wetting = net.link(
        tea,
        mug,
        LinkKind::Convection {
            coefficient: 300.0,
            area: 0.025,
        },
    )?;
    // The open top (8 cm across, ≈ 0.005 m²) and the mug's outside (≈ 0.03 m²).
    let surface = net.link(tea, room, still_air(0.005)?)?;
    let sides = net.link(mug, room, still_air(0.03)?)?;
    net.link(tea, room, radiating_surface("water", 0.005)?)?;
    let glow = net.link(mug, room, radiating_surface("porcelain", 0.03)?)?;
    Ok(Scene {
        network: net,
        probes: vec![probe("tea", tea), probe("mug", mug), probe("room", room)],
        gauges: vec![
            gauge("tea into the mug", wetting),
            gauge("off the open top", surface),
            gauge("off the mug's sides", sides),
            gauge("radiated by the mug", glow),
        ],
        heater: None,
        heater_watts: 0.0,
        step: 1.0,
    })
}

/// A 4 × 4 × 2.5 m corner room at 8 °C on a 5 °C day. Its two outside walls
/// are 20 cm brick (18 m²) with a 2 m² single-glazed window; inside, the
/// plaster of the other walls, floor and ceiling soaks up heat. A 1.5 kW
/// fire (on to start) heats the room air. Per square metre the glass loses
/// about two and a half times what the brick does; settling takes hours.
pub fn fire_warms_room() -> Result<Scene, ThermalError> {
    let mut net = ThermalNetwork::new();
    let start = celsius_to_kelvin(8.0);
    let outside = net.add_boundary(celsius_to_kelvin(5.0))?;
    let air = net.add_mass(heat_capacity_of_volume("air", 40.0)?, start)?;
    // Inner walls, floor and ceiling: 50 m² of 1.5 cm plaster facing the air.
    let inner_area = 50.0;
    let plaster = net.add_mass(
        heat_capacity_of_volume("lime-plaster", inner_area * 0.015)?,
        start,
    )?;
    net.link(air, plaster, convection(INSIDE_AIR_CONVECTION, inner_area))?;
    // The outside walls: 18 m² × 0.2 m of brick, lumped as one mass with
    // half its thickness on each side of the middle.
    let wall_area = 18.0;
    let bricks = net.add_mass(heat_capacity_of_volume("brick", wall_area * 0.2)?, start)?;
    let half = wall("brick", wall_area, 0.1)?;
    let wall_in = net.add_mass(0.0, start)?;
    let wall_out = net.add_mass(0.0, start)?;
    net.link(air, wall_in, convection(INSIDE_AIR_CONVECTION, wall_area))?;
    net.link(wall_in, bricks, half)?;
    net.link(bricks, wall_out, half)?;
    let through_wall = net.link(
        wall_out,
        outside,
        convection(OUTSIDE_AIR_CONVECTION, wall_area),
    )?;
    // The window: 2 m² of 4 mm glass, light enough to lump as one mass.
    let glass_area = 2.0;
    let glass = net.add_mass(heat_capacity_of_volume("glass", glass_area * 0.004)?, start)?;
    net.link(air, glass, convection(INSIDE_AIR_CONVECTION, glass_area))?;
    let through_glass = net.link(
        glass,
        outside,
        convection(OUTSIDE_AIR_CONVECTION, glass_area),
    )?;
    // Draughts: the room's air is swapped for outside air once an hour, a
    // conductance of (heat capacity of the air) / (one hour), W/K.
    let ventilation = heat_capacity_of_volume("air", 40.0)? / 3600.0;
    let draught = net.link(air, outside, LinkKind::Conductance(ventilation))?;
    switch_on_heater(Scene {
        network: net,
        probes: vec![
            probe("room air", air),
            probe("brick wall", bricks),
            probe("plaster", plaster),
            probe("window", glass),
            probe("outside", outside),
        ],
        gauges: vec![
            gauge("out through 18 m² of brick", through_wall),
            gauge("out through 2 m² of glass", through_glass),
            gauge("out in draughts", draught),
        ],
        heater: Some(air),
        heater_watts: 1500.0,
        step: 10.0,
    })
}

/// A 60 W incandescent bulb left on under a linen lampshade in a 20 °C room.
/// About 95% of its electrical power leaves as heat rather than light, so
/// 57 W warm the bulb, which radiates and convects to the shade and the
/// room. (A program coupling engines would read the bulb's power from the
/// circuits engine; here it is a fixed number.)
pub fn lamp_and_shade() -> Result<Scene, ThermalError> {
    let mut net = ThermalNetwork::new();
    let room_t = celsius_to_kelvin(20.0);
    let room = net.add_boundary(room_t)?;
    // A 60 W bulb's glass envelope: about 25 g of glass, 0.012 m² of surface.
    let bulb = net.add_mass(heat_capacity("glass", 0.025)?, room_t)?;
    // A linen shade: about 80 g, 0.15 m² of cloth facing the bulb.
    let shade = net.add_mass(heat_capacity("linen", 0.08)?, room_t)?;
    let bulb_area = 0.012;
    // Roughly a third of what the bulb radiates and convects lands on the shade.
    let to_shade = net.link(bulb, shade, radiating_surface("glass", bulb_area / 3.0)?)?;
    let bulb_glow = net.link(
        bulb,
        room,
        radiating_surface("glass", bulb_area * 2.0 / 3.0)?,
    )?;
    let bulb_air = net.link(bulb, room, still_air(bulb_area)?)?;
    let shade_air = net.link(shade, room, still_air(0.3)?)?;
    net.link(shade, room, radiating_surface("linen", 0.15)?)?;
    switch_on_heater(Scene {
        network: net,
        probes: vec![
            probe("bulb glass", bulb),
            probe("lampshade", shade),
            probe("room", room),
        ],
        gauges: vec![
            gauge("bulb to shade (radiation)", to_shade),
            gauge("bulb to room (radiation)", bulb_glow),
            gauge("bulb to room (convection)", bulb_air),
            gauge("shade to room (convection)", shade_air),
        ],
        heater: Some(bulb),
        heater_watts: 57.0,
        step: 0.5,
    })
}

/// A convection link of `coefficient` W/(m²·K) over `area` m².
fn convection(coefficient: f64, area: f64) -> LinkKind {
    LinkKind::Convection { coefficient, area }
}

/// A probe on `node` labelled `name`.
fn probe(name: &'static str, node: NodeId) -> Probe {
    Probe { name, node }
}

/// A gauge on `link` labelled `name`.
fn gauge(name: &'static str, link: LinkId) -> Gauge {
    Gauge { name, link }
}

/// Starts `scene` with its heater on: pours `heater_watts` into the heater
/// node (a scene with no heater is returned unchanged).
fn switch_on_heater(mut scene: Scene) -> Result<Scene, ThermalError> {
    if let Some(node) = scene.heater {
        scene.network.set_power(node, scene.heater_watts)?;
    }
    Ok(scene)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::network::kelvin_to_celsius;
    use simbiguity_core::Seconds;

    /// Steps `scene` for `seconds` at its own comfortable step.
    fn run(scene: &mut Scene, seconds: f64) {
        let steps = (seconds / scene.step).round() as usize;
        for _ in 0..steps {
            scene.network.try_step(Seconds(scene.step)).unwrap();
        }
    }

    /// The temperature of probe `i` in °C.
    fn celsius(scene: &Scene, i: usize) -> f64 {
        kelvin_to_celsius(scene.network.temperature(scene.probes[i].node).unwrap())
    }

    /// The heat flow through gauge `i`, W.
    fn watts(scene: &Scene, i: usize) -> f64 {
        scene.network.flow(scene.gauges[i].link).unwrap()
    }

    /// The probe and gauge constructors just fill in the two fields.
    #[test]
    fn probe_and_gauge_label_their_handles() {
        let mut net = ThermalNetwork::new();
        let a = net.add_mass(1.0, 300.0).unwrap();
        let b = net.add_boundary(290.0).unwrap();
        let l = net.link(a, b, LinkKind::Conductance(1.0)).unwrap();
        assert_eq!(probe("a", a), Probe { name: "a", node: a });
        assert_eq!(gauge("l", l), Gauge { name: "l", link: l });
    }

    /// Switching on the heater pours its rated power into its node; a scene
    /// with no heater is left as it was.
    #[test]
    fn switch_on_heater_sets_the_heater_power() {
        let mut net = ThermalNetwork::new();
        let node = net.add_mass(1.0, 300.0).unwrap();
        let scene = Scene {
            network: net,
            probes: vec![],
            gauges: vec![],
            heater: Some(node),
            heater_watts: 42.0,
            step: 1.0,
        };
        let on = switch_on_heater(scene.clone()).unwrap();
        assert_eq!(on.network.power(node), Ok(42.0));
        let none = Scene {
            heater: None,
            ..scene
        };
        let same = switch_on_heater(none.clone()).unwrap();
        assert_eq!(same, none);
    }

    /// A cup of tea cools: after ten minutes on the table it is well below
    /// 80 °C but still far above the 20 °C room, while the cold mug first
    /// warms up by soaking heat out of the tea.
    #[test]
    fn tea_cools_while_its_mug_warms_first() {
        let mut scene = tea_cup().unwrap();
        assert_eq!(scene.heater, None);
        run(&mut scene, 60.0);
        assert!(celsius(&scene, 1) > 30.0, "mug at {}", celsius(&scene, 1));
        run(&mut scene, 540.0);
        let tea = celsius(&scene, 0);
        assert!((40.0..75.0).contains(&tea), "tea at {tea} °C");
        assert!(watts(&scene, 1) > 0.0);
    }

    /// A 1.5 kW fire warms the cold room: the air rises from 8 °C within an
    /// hour, and the window loses more heat per square metre than the brick
    /// wall (single glazing is a poor insulator).
    #[test]
    fn fire_warms_the_room_and_glass_leaks_more_than_brick() {
        let mut scene = fire_warms_room().unwrap();
        let air = scene.heater.unwrap();
        assert_eq!(scene.network.power(air), Ok(1500.0));
        run(&mut scene, 3600.0);
        assert!(celsius(&scene, 0) > 12.0, "air at {}", celsius(&scene, 0));
        let brick_per_m2 = watts(&scene, 0) / 18.0;
        let glass_per_m2 = watts(&scene, 1) / 2.0;
        assert!(glass_per_m2 > 2.0 * brick_per_m2);
    }

    /// Left on, the lamp's 57 W of wasted heat makes the bulb glass far
    /// hotter than the lampshade, which only warms a little.
    #[test]
    fn lamp_heats_its_bulb_far_more_than_its_shade() {
        let mut scene = lamp_and_shade().unwrap();
        assert_eq!(scene.heater_watts, 57.0);
        run(&mut scene, 600.0);
        let (bulb, shade) = (celsius(&scene, 0), celsius(&scene, 1));
        assert!(bulb > 100.0, "bulb at {bulb} °C");
        assert!(shade > 20.0 && shade < bulb, "shade at {shade} °C");
        assert!(watts(&scene, 0) > 0.0);
    }

    /// Every ready-made scene names at least one probe and one gauge, and
    /// each step is comfortably positive.
    #[test]
    fn every_scene_has_probes_gauges_and_a_step() {
        for scene in [tea_cup(), fire_warms_room(), lamp_and_shade()] {
            let scene = scene.unwrap();
            assert!(!scene.probes.is_empty() && !scene.gauges.is_empty());
            assert!(scene.step > 0.0);
        }
    }
}
