//! # A room with a falling book
//!
//! The smallest "world" built from several simbiguity engines, written the
//! way an outside program (a game, a lesson) would write it:
//!
//! 1. **Load the geometry once.** One room, one table, one book and a rug,
//!    as shared [`TriMesh`]es. The renderer draws them and physics reads
//!    their sizes; nobody keeps a second copy.
//! 2. **Take every number from the material catalog.** The book's mass is
//!    paper's density times the book's volume; its grip on the table is the
//!    paper-on-oak friction; the colours are each material's albedo.
//! 3. **Step the engines together on one clock** ([`Lockstep`]), through the
//!    shared [`Simulation`] contract.
//! 4. **Pass plain numbers between engines.** Physics hands back a position
//!    and an orientation; the renderer receives a transform matrix. Neither
//!    engine knows the other exists.
//!
//! Run it with:
//!
//! ```text
//! cargo run -p simbiguity --example room_with_a_falling_book
//! ```
//!
//! (Inside this repository the four engines it uses are switched on for
//! examples automatically. In your own program, turn them on in your
//! `Cargo.toml`: `features = ["physics", "render", "geometry", "materials"]`.)

use simbiguity::geometry::{RoomMaterials, Transform, TriMesh};
use simbiguity::materials::{self, Material};
use simbiguity::physics::{rigid::RigidBody, Ground, World};
use simbiguity::prelude::*;
use simbiguity::render::{self, encode_frame, CommandBuffer, FrameBuf, Mesh, OrbitCamera};

/// Everything in this example that can fail, one variant per engine.
///
/// Each simbiguity crate has its own error enum; a program that combines
/// several wraps them in one of its own, so `?` works across all of them.
#[derive(Debug)]
enum WorldError {
    /// The room or a piece of furniture had an impossible shape.
    Geometry(GeometryError),
    /// A material was missing from the catalog, or a value was out of range.
    Material(MaterialError),
    /// Physics refused a mass, a size or a time step.
    Physics(PhysicsError),
}

impl std::fmt::Display for WorldError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            WorldError::Geometry(e) => write!(f, "geometry: {e:?}"),
            WorldError::Material(e) => write!(f, "materials: {e:?}"),
            WorldError::Physics(e) => write!(f, "physics: {e:?}"),
        }
    }
}

impl From<GeometryError> for WorldError {
    fn from(e: GeometryError) -> Self {
        WorldError::Geometry(e)
    }
}

impl From<MaterialError> for WorldError {
    fn from(e: MaterialError) -> Self {
        WorldError::Material(e)
    }
}

impl From<PhysicsError> for WorldError {
    fn from(e: PhysicsError) -> Self {
        WorldError::Physics(e)
    }
}

/// The room: 4 m wide, 2.5 m high, 3 m deep (metres, +Y up, per
/// `CONVENTIONS.md`).
const ROOM: Vec3 = Vec3::new(4.0, 2.5, 3.0);
/// A solid oak table top's size and the height of its upper surface.
const TABLE: Vec3 = Vec3::new(1.2, 0.75, 0.6);
/// A hardback-sized book: 24 × 4 × 17 cm.
const BOOK: Vec3 = Vec3::new(0.24, 0.04, 0.17);
/// How high above the table the book is let go, in metres.
const DROP_HEIGHT: f64 = 0.5;
/// How bouncy a book is on wood. The catalog doesn't list restitution (it
/// depends on both objects and the speed), so this is an estimate: a book
/// lands with a dull thud.
const BOOK_RESTITUTION: f64 = 0.1;

/// What one run of the example measured: plain numbers, so a program (or a
/// test) can check them as easily as a person can read them.
#[derive(Debug)]
struct Outcome {
    /// The book's mass in kg: paper's density × the book's volume.
    book_mass: f64,
    /// The paper-on-oak friction coefficient.
    grip: f64,
    /// Simulated time, in seconds.
    seconds: f64,
    /// Height of the book's centre above the table top when the run ends, m.
    resting_height: f64,
    /// Length of the rendered frame's draw-command buffer, in 32-bit words.
    draw_words: usize,
    /// How many meshes the frame drew.
    meshes: usize,
}

fn main() {
    match run() {
        Ok(o) => {
            println!(
                "book: {:.3} kg of paper, paper-on-oak friction {:.2}",
                o.book_mass, o.grip
            );
            println!(
                "after {:.2} s the book's centre is {:.3} m above the table top \
                 (half its thickness is {:.3} m)",
                o.seconds,
                o.resting_height,
                BOOK.y * 0.5
            );
            println!(
                "frame: {} draw-command words for {} meshes, ready for a WebGL2 (or any) backend",
                o.draw_words, o.meshes
            );
        }
        Err(e) => {
            eprintln!("room_with_a_falling_book failed: {e}");
            std::process::exit(1);
        }
    }
}

fn run() -> Result<Outcome, WorldError> {
    // ── 1. Geometry, loaded once ────────────────────────────────────────
    let room = TriMesh::room_shell(
        ROOM,
        &[],
        RoomMaterials {
            floor: "oak",
            walls: "lime-plaster",
            ceiling: "lime-plaster",
        },
    )?;
    let table = TriMesh::cuboid(TABLE).with_material("oak");
    let book = TriMesh::cuboid(BOOK).with_material("paper");
    let rug = TriMesh::cuboid(Vec3::new(2.0, 0.01, 1.5)).with_material("wool-carpet");

    // ── 2. Numbers from the material catalog ────────────────────────────
    let oak = materials::find("oak")?;
    let paper = materials::find("paper")?;
    let wool = materials::find("wool-carpet")?;

    // Mass = density × volume. The volume comes from the same mesh the
    // renderer draws, so the book can't be one size on screen and another
    // in the physics.
    let book_mass = materials::mass(paper, book.volume())?;
    // Paper on oak; fall back to oak's own value if the pair isn't listed.
    let grip = materials::friction_between(paper, oak)
        .or(oak.mechanics.friction.as_ref().map(|f| f.value))
        .unwrap_or(0.5);
    let table_top = TABLE.y;

    // ── 3. Physics ──────────────────────────────────────────────────────
    // Physics collides rigid bodies with one flat ground plane. The book
    // only ever meets the table, so the plane goes at the table top: a
    // plain number (metres) read from the table's geometry.
    let mut world = World::new();
    world.ground = Some(Ground {
        y: table_top,
        restitution: BOOK_RESTITUTION,
        friction: grip,
    });
    let start = Vec3::new(0.0, table_top + DROP_HEIGHT, 0.0);
    let mut body = RigidBody::new_box(book_mass, BOOK * 0.5, start)?;
    // Tip it a little so it lands on an edge and settles, like a real drop.
    body.orientation = Quat::from_axis_angle(Vec3::new(1.0, 0.0, 0.3), 0.25);
    world.bodies.push(body);

    // Two seconds of frames at 60 fps, physics at a fixed 240 Hz. The
    // clock turns each frame into whole physics steps; with more engines
    // they would all be listed in the same `advance` call.
    let mut lockstep = Lockstep::new(FixedClock::new(Seconds::from_hz(240.0)));
    for _frame in 0..120 {
        lockstep.advance(Seconds::from_hz(60.0), &mut [&mut world]);
    }

    let book_state = &Simulation::state(&world).bodies[0];
    let resting_height = book_state.position.y - table_top;

    // ── 4. One rendered frame ───────────────────────────────────────────
    let mut scene = render::Scene::new();
    scene.ev100 = 4.0;
    scene.ambient_lux = 12.0;
    scene.lights.push(render::LightSource::Point {
        position: Vec3::new(0.0, 2.2, 0.0),
        lumens: 800.0,
        range: 10.0,
        color: [1.0, 0.9, 0.75],
    });
    let room_id = scene.add_mesh(Mesh::from_trimesh(&room));
    let table_id = scene.add_mesh(Mesh::from_trimesh(&table));
    let book_id = scene.add_mesh(Mesh::from_trimesh(&book));
    let rug_id = scene.add_mesh(Mesh::from_trimesh(&rug));

    scene.add_node(room_id, Mat4::IDENTITY, look(oak));
    scene.add_node(
        rug_id,
        Mat4::translation(Vec3::new(0.0, 0.005, 0.0)),
        look(wool),
    );
    scene.add_node(
        table_id,
        Mat4::translation(Vec3::new(0.0, TABLE.y * 0.5, 0.0)),
        look(oak),
    );
    // Physics → renderer: a position and a rotation become a matrix.
    let placed = Transform {
        position: book_state.position,
        rotation: book_state.orientation,
        scale: Vec3::new(1.0, 1.0, 1.0),
    };
    scene.add_node(book_id, placed.to_mat4(), look(paper));
    render::Look::realistic().apply_to_scene(&mut scene);

    let camera = OrbitCamera {
        target: Vec3::new(0.0, table_top, 0.0),
        distance: 2.5,
        ..OrbitCamera::default()
    };
    let mut buf = FrameBuf::new();
    let mut commands = CommandBuffer::new();
    encode_frame(&scene, &camera, 640, 360, &mut buf, &mut commands);

    Ok(Outcome {
        book_mass,
        grip,
        seconds: world.time(),
        resting_height,
        draw_words: commands.words().len(),
        meshes: scene.meshes.len(),
    })
}

/// A physically based renderer material in the catalog material's colour and
/// roughness. The catalog stores albedo as linear RGB in `0..=1`, which is
/// what the renderer wants.
fn look(m: &Material) -> render::Material {
    let (rgb, roughness) = m
        .look
        .as_ref()
        .map(|l| (l.albedo.value, l.roughness.value as f32))
        .unwrap_or(([0.5, 0.5, 0.5], 0.7));
    let metallic = if m
        .look
        .as_ref()
        .is_some_and(|l| l.optical_constants.is_some())
    {
        1.0
    } else {
        0.0
    };
    render::Material::pbr(
        [rgb[0] as f32, rgb[1] as f32, rgb[2] as f32],
        roughness,
        metallic,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The whole example, checked by hand: the book's mass is paper's
    /// density times its 24 × 4 × 17 cm volume (1.518 kg), its grip is the
    /// catalog's paper-on-oak friction (0.50), and after about two seconds
    /// (within one 1/240 s physics step) it lies
    /// flat on the table with its centre half its 4 cm thickness (2 cm) above
    /// the top. A frame of four meshes is encoded for the renderer.
    #[test]
    fn the_book_falls_and_comes_to_rest_on_the_table() {
        let o = run().expect("every material and shape in the example is valid");
        assert!((o.book_mass - 1.518).abs() < 0.001, "mass {}", o.book_mass);
        assert!((o.grip - 0.50).abs() < 0.005, "grip {}", o.grip);
        // 120 frames of 1/60 s add up to a hair under 2 s in floating point,
        // so the clock may hold the last 1/240 s physics step for the next
        // frame: it never runs a step it hasn't fully earned.
        assert!(
            (o.seconds - 2.0).abs() <= 1.0 / 240.0 + 1e-9,
            "time {}",
            o.seconds
        );
        assert!(
            (o.resting_height - BOOK.y * 0.5).abs() < 0.001,
            "the book rests {} m above the table",
            o.resting_height
        );
        assert_eq!(o.meshes, 4);
        assert!(o.draw_words > 0);
    }

    /// The renderer is given each material's catalog colour and roughness, so
    /// oak and paper look different, and both use PBR shading.
    #[test]
    fn look_takes_each_materials_catalog_colour() {
        let oak = materials::find("oak").expect("oak is in the catalog");
        let paper = materials::find("paper").expect("paper is in the catalog");
        assert_ne!(look(oak), look(paper));
        let oak_look = oak.look.as_ref().expect("oak has a look");
        let albedo = oak_look.albedo.value;
        let want = [albedo[0] as f32, albedo[1] as f32, albedo[2] as f32];
        assert_eq!(
            look(oak),
            render::Material::pbr(want, oak_look.roughness.value as f32, 0.0)
        );
    }
}
