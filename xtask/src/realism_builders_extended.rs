//! Builders for the 38 additional manifest-derived 3D demos beyond the original
//! 18 canonical demos, keeping every 3D demo in the workspace scorable against
//! the native path-traced reference.

use simbiguity_aeolian_wasm::{AeolianView, SceneKind as AeolianSceneKind};
use simbiguity_aurora_wasm::{AuroraView, PresetKind as AuroraPresetKind};
use simbiguity_avalanche_wasm::{AvalancheView, PresetKind as AvalanchePresetKind};
use simbiguity_circuits_view::CircuitView;
use simbiguity_evolution_wasm::{EvolutionView, PresetKind as EvolutionPresetKind};
use simbiguity_films_wasm::{FilmsView, SceneKind as FilmsSceneKind};
use simbiguity_flocks_wasm::{FlocksView, SceneKind as FlocksSceneKind};
use simbiguity_fluids_wasm::room::{RoomKind, RoomView};
use simbiguity_glaciers_wasm::{GlacierView, SceneKind as GlacierSceneKind};
use simbiguity_groundwater_wasm::{GroundwaterView, PresetKind as GroundwaterPresetKind};
use simbiguity_hurricanes_wasm::{HurricaneView, PresetKind as HurricanePresetKind};
use simbiguity_ice_wasm::{IceView, PresetKind as IcePresetKind};
use simbiguity_lava_wasm::{LavaView, SceneKind as LavaSceneKind};
use simbiguity_math::Vec3;
use simbiguity_moisture_wasm::{MoistureView, SceneKind as MoistureSceneKind};
use simbiguity_orbits_wasm::{OrbitsView, PresetKind as OrbitsPresetKind};
use simbiguity_physics::constraints::Ground;
use simbiguity_physics::{RigidBody, Shape, World};
use simbiguity_physics_view::breakage::Breakage;
use simbiguity_physics_view::granular::GranularDemo;
use simbiguity_physics_view::hands::Hands;
use simbiguity_physics_view::mechanisms::Mechanisms;
use simbiguity_physics_view::smooth::Smooth;
use simbiguity_physics_view::softbody::SoftBodies;
use simbiguity_physics_view::PhysicsView;
use simbiguity_plants_wasm::presets::SceneKind as GardenSceneKind;
use simbiguity_plants_wasm::view::GardenView;
use simbiguity_render::OrbitCamera;
use simbiguity_render_wasm::air::AirView;
use simbiguity_render_wasm::air_scene::AirRoom;
use simbiguity_render_wasm::models::ModelView;
use simbiguity_render_wasm::night::NightView;
use simbiguity_render_wasm::night_scene::NightMode;
use simbiguity_render_wasm::obscura::ObscuraView;
use simbiguity_render_wasm::obscura_scene::Sky as ObscuraSky;
use simbiguity_render_wasm::sun::SunView;
use simbiguity_render_wasm::sun_scene::SunSettings;
use simbiguity_render_wasm::weather::WeatherView;
use simbiguity_render_wasm::weather_scene::WeatherSettings;
use simbiguity_rivers_wasm::scene::RiversView;
use simbiguity_rivers_wasm::scenes::{RiverScene, SceneKind as RiverSceneKind};
use simbiguity_snow_wasm::{SceneKind as WinterSceneKind, WinterView};
use simbiguity_surf_wasm::{PresetKind as SurfPresetKind, SurfView};
use simbiguity_wildfire_wasm::scene::WildfireRender;
use simbiguity_wildfire_wasm::scenes::{PresetKind as WildfirePresetKind, WildfireScene};
use simbiguity_wind_wasm::{SceneKind as WindSceneKind, WindView};

use crate::realism_builders::{CanonicalDemo, DemoCamera};

const CHAIR_SBMESH: &[u8] = include_bytes!("../../site/models/chair.sbmesh");

fn build_circuit_variant(
    slug: &'static str,
    title: &'static str,
    volts: f64,
    closed: bool,
    yaw_deg: f64,
) -> CanonicalDemo {
    let mut v = CircuitView::new(volts, closed);
    v.camera.yaw = yaw_deg.to_radians();
    v.seek(0.5);
    let _ = v.encode(64, 40);
    CanonicalDemo {
        slug,
        title,
        scene: v.scene().clone(),
        camera: DemoCamera::Orbit(v.camera),
    }
}

fn build_analogies_demo() -> CanonicalDemo {
    let mut world = World::new();
    world.ground = Some(Ground {
        y: 0.0,
        restitution: 0.4,
        friction: 0.5,
    });
    for (x, y) in [(-0.6, 0.5), (0.6, 0.7)] {
        if let Ok(body) = RigidBody::new(1.0, Shape::Sphere { r: 0.25 }, Vec3::new(x, y, 0.0)) {
            world.bodies.push(body);
        }
    }
    let mut view = PhysicsView::new();
    view.camera = OrbitCamera {
        target: Vec3::new(0.0, 0.45, 0.0),
        yaw: 24f64.to_radians(),
        pitch: 18f64.to_radians(),
        distance: 3.0,
        ..OrbitCamera::default()
    };
    view.update(&world);
    CanonicalDemo {
        slug: "analogies",
        title: "Same Equation, Two Worlds",
        scene: view.scene,
        camera: DemoCamera::Orbit(view.camera),
    }
}

fn build_render_wasm_demo(slug: &str) -> Option<CanonicalDemo> {
    match slug {
        "air" => {
            let v = AirView::new(AirRoom::Sunbeam, true);
            Some(CanonicalDemo {
                slug: "air",
                title: "Light in the Air",
                scene: v.scene,
                camera: DemoCamera::Orbit(v.camera),
            })
        }
        "imported-model" => {
            let v = ModelView::from_bytes(CHAIR_SBMESH).ok()?;
            Some(CanonicalDemo {
                slug: "imported-model",
                title: "Imported 3D Models",
                scene: v.scene,
                camera: DemoCamera::Orbit(v.camera),
            })
        }
        "night" => {
            let v = NightView::new(NightMode::Lamp, 0.2, true, true);
            Some(CanonicalDemo {
                slug: "night",
                title: "Night Vision",
                scene: v.scene,
                camera: DemoCamera::Orbit(v.camera),
            })
        }
        "obscura" => {
            let v = ObscuraView::new(0.015, 0.35, ObscuraSky::Sunny, true);
            Some(CanonicalDemo {
                slug: "obscura",
                title: "Camera Obscura",
                scene: v.scene,
                camera: DemoCamera::Orbit(v.camera),
            })
        }
        "sun" => {
            let v = SunView::new(SunSettings::default()).ok()?;
            Some(CanonicalDemo {
                slug: "sun",
                title: "Sun and Sky",
                scene: v.scene,
                camera: DemoCamera::Orbit(v.camera),
            })
        }
        "weather" => {
            let v = WeatherView::new(WeatherSettings::default()).ok()?;
            Some(CanonicalDemo {
                slug: "weather",
                title: "Weather Through a Window",
                scene: v.room.scene,
                camera: DemoCamera::Orbit(v.camera),
            })
        }
        _ => None,
    }
}

fn build_physics_view_demo(slug: &str) -> Option<CanonicalDemo> {
    match slug {
        "breakage" => {
            let v = Breakage::new().ok()?;
            Some(CanonicalDemo {
                slug: "breakage",
                title: "Breakage & Fracture",
                scene: v.scene,
                camera: DemoCamera::Orbit(v.camera),
            })
        }
        "granular" => {
            let v = GranularDemo::new().ok()?;
            Some(CanonicalDemo {
                slug: "granular",
                title: "Granular Matter",
                scene: v.scene,
                camera: DemoCamera::Orbit(v.camera),
            })
        }
        "hands" => {
            let mut v = Hands::new().ok()?;
            let _ = v.encode(64, 40);
            Some(CanonicalDemo {
                slug: "hands",
                title: "Direct Manipulation & Hands",
                scene: v.scene().clone(),
                camera: DemoCamera::Orbit(v.camera()),
            })
        }
        "mechanisms" => {
            let mut v = Mechanisms::new().ok()?;
            let _ = v.encode(64, 40);
            Some(CanonicalDemo {
                slug: "mechanisms",
                title: "Mechanisms & Hinges",
                scene: v.scene().clone(),
                camera: DemoCamera::Orbit(v.camera()),
            })
        }
        "smoothness" => {
            let mut v = Smooth::new().ok()?;
            let _ = v.encode(64, 40);
            Some(CanonicalDemo {
                slug: "smoothness",
                title: "Smooth Motion & Temporal Anti-Aliasing",
                scene: v.scene().clone(),
                camera: DemoCamera::Orbit(v.camera()),
            })
        }
        "softbodies" => {
            let v = SoftBodies::new().ok()?;
            Some(CanonicalDemo {
                slug: "softbodies",
                title: "Soft Bodies",
                scene: v.scene,
                camera: DemoCamera::Orbit(v.camera),
            })
        }
        _ => None,
    }
}

fn build_earth_atmosphere_demo(slug: &str) -> Option<CanonicalDemo> {
    match slug {
        "dunes" => {
            let v = AeolianView::new(AeolianSceneKind::Barchans).ok()?;
            Some(CanonicalDemo {
                slug: "dunes",
                title: "Dunes & Snow Drifts",
                scene: v.scene,
                camera: DemoCamera::Orbit(v.camera),
            })
        }
        "aurora" => {
            let v = AuroraView::new(AuroraPresetKind::Substorm).ok()?;
            Some(CanonicalDemo {
                slug: "aurora",
                title: "Aurora Borealis",
                scene: v.scene,
                camera: DemoCamera::Orbit(v.camera),
            })
        }
        "avalanche" => {
            let v = AvalancheView::new(AvalanchePresetKind::Dry).ok()?;
            Some(CanonicalDemo {
                slug: "avalanche",
                title: "Alpine Avalanche",
                scene: v.scene,
                camera: DemoCamera::Orbit(v.camera),
            })
        }
        "glaciers" => {
            let v = GlacierView::new(GlacierSceneKind::Grow).ok()?;
            Some(CanonicalDemo {
                slug: "glaciers",
                title: "Glaciers & Valley Carving",
                scene: v.scene,
                camera: DemoCamera::Orbit(v.camera),
            })
        }
        "caves" => {
            let v = GroundwaterView::new(GroundwaterPresetKind::Hillside).ok()?;
            Some(CanonicalDemo {
                slug: "caves",
                title: "Caves & Groundwater",
                scene: v.scene,
                camera: DemoCamera::Orbit(v.camera),
            })
        }
        "hurricanes" => {
            let v = HurricaneView::new(HurricanePresetKind::Orbit).ok()?;
            Some(CanonicalDemo {
                slug: "hurricanes",
                title: "Tropical Cyclones & Hurricanes",
                scene: v.scene,
                camera: DemoCamera::Orbit(v.orbit_camera),
            })
        }
        "frozen-lake" => {
            let v = IceView::new(IcePresetKind::Turnover).ok()?;
            Some(CanonicalDemo {
                slug: "frozen-lake",
                title: "Frozen Lakes & Polar Sea Ice",
                scene: v.scene,
                camera: DemoCamera::Orbit(v.camera),
            })
        }
        "lava" => {
            let v = LavaView::new(LavaSceneKind::Channel).ok()?;
            Some(CanonicalDemo {
                slug: "lava",
                title: "Cooling Lava Flows",
                scene: v.scene,
                camera: DemoCamera::Orbit(v.camera),
            })
        }
        "rivers" => {
            let sim = RiverScene::build(RiverSceneKind::Valley, 0.03, 0.0, false, 0.0).ok()?;
            let v = RiversView::new(sim);
            Some(CanonicalDemo {
                slug: "rivers",
                title: "3D Rivers & Shallow Water",
                scene: v.scene,
                camera: DemoCamera::Orbit(v.camera),
            })
        }
        "winter" => {
            let v = WinterView::new(WinterSceneKind::Overnight).ok()?;
            Some(CanonicalDemo {
                slug: "winter",
                title: "Winter Garden: Snow & Freezing Ponds",
                scene: v.scene,
                camera: DemoCamera::Orbit(v.camera),
            })
        }
        "surf" => {
            let v = SurfView::new(SurfPresetKind::Spilling).ok()?;
            Some(CanonicalDemo {
                slug: "surf",
                title: "Breaking Surf & Coastal Rip Currents",
                scene: v.scene,
                camera: DemoCamera::Orbit(v.camera),
            })
        }
        "wildfire" => {
            let ws =
                WildfireScene::build(WildfirePresetKind::Landscape, 6.0, 270.0, 0.08, 0).ok()?;
            let v = WildfireRender::new(&ws);
            Some(CanonicalDemo {
                slug: "wildfire",
                title: "3D Wildfire Spread & Embers",
                scene: v.scene,
                camera: DemoCamera::Orbit(v.camera),
            })
        }
        "wind" => {
            let v = WindView::new(WindSceneKind::CalmMorning).ok()?;
            Some(CanonicalDemo {
                slug: "wind",
                title: "3D Wind Field & Gusts",
                scene: v.scene,
                camera: DemoCamera::Orbit(v.camera),
            })
        }
        _ => None,
    }
}

fn build_life_fluid_space_demo(slug: &str) -> Option<CanonicalDemo> {
    match slug {
        "garden" => {
            let v = GardenView::new(GardenSceneKind::FieldOak, u32::MAX, 0, 42).ok()?;
            Some(CanonicalDemo {
                slug: "garden",
                title: "Growing Trees & Leaves",
                scene: v.scene,
                camera: DemoCamera::Orbit(v.camera),
            })
        }
        "evolution" => {
            let v = EvolutionView::new(EvolutionPresetKind::Clean1848).ok()?;
            Some(CanonicalDemo {
                slug: "evolution",
                title: "Peppered Moth Woodland",
                scene: v.scene,
                camera: DemoCamera::Orbit(v.camera),
            })
        }
        "films" => {
            let v = FilmsView::new(FilmsSceneKind::Bubble, 42).ok()?;
            Some(CanonicalDemo {
                slug: "films",
                title: "Soap Films & Bubbles",
                scene: v.scene,
                camera: DemoCamera::Orbit(v.camera),
            })
        }
        "flocks" => {
            let kind = FlocksSceneKind::Murmuration;
            let v = FlocksView::new(kind, kind.default_count(), 42).ok()?;
            Some(CanonicalDemo {
                slug: "flocks",
                title: "Flocks & Murmurations",
                scene: v.scene,
                camera: DemoCamera::Orbit(v.camera),
            })
        }
        "fluids" => {
            let v = RoomView::new(RoomKind::Candle).ok()?;
            Some(CanonicalDemo {
                slug: "fluids",
                title: "Fluids in a Room",
                scene: v.scene,
                camera: DemoCamera::Orbit(v.camera),
            })
        }
        "moisture" => {
            let v = MoistureView::new(MoistureSceneKind::Paper).ok()?;
            Some(CanonicalDemo {
                slug: "moisture",
                title: "Porous Moisture & Wetting",
                scene: v.scene,
                camera: DemoCamera::Orbit(v.camera),
            })
        }
        "orbits" => {
            let v = OrbitsView::new(OrbitsPresetKind::Inner, 42).ok()?;
            Some(CanonicalDemo {
                slug: "orbits",
                title: "Orbits & the Solar System",
                scene: v.scene,
                camera: DemoCamera::Orbit(v.camera),
            })
        }
        _ => None,
    }
}

/// Builds any of the 38 extended manifest-derived 3D demos by slug.
pub(crate) fn build_extended_demo(slug: &str) -> Option<CanonicalDemo> {
    build_render_wasm_demo(slug)
        .or_else(|| build_physics_view_demo(slug))
        .or_else(|| build_earth_atmosphere_demo(slug))
        .or_else(|| build_life_fluid_space_demo(slug))
        .or_else(|| match slug {
            "circuit-3d-parallel" => Some(build_circuit_variant(
                "circuit-3d-parallel",
                "Parallel Circuit in 3D",
                12.0,
                true,
                25.0,
            )),
            "circuit-lab" => Some(build_circuit_variant(
                "circuit-lab",
                "Circuit Lab 3D Bench",
                9.0,
                true,
                -20.0,
            )),
            "circuit-puzzles" => Some(build_circuit_variant(
                "circuit-puzzles",
                "Circuit Puzzles 3D Board",
                6.0,
                true,
                15.0,
            )),
            "sandbox" => Some(build_circuit_variant(
                "sandbox",
                "3D Circuit Sandbox",
                12.0,
                false,
                -12.0,
            )),
            "analogies" => Some(build_analogies_demo()),
            _ => None,
        })
}
