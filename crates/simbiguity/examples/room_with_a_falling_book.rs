//! # A room with a falling book
//!
//! The smallest "world" built from several simbiguity engines, written the
//! way an outside program (a game, a lesson) would write it:
//!
//! 1. **Load the geometry once.** One room, one table, one book and a rug,
//!    as shared [`TriMesh`]es. The renderer draws them and physics collides
//!    with the same table mesh; nobody keeps a second copy.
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
use simbiguity::physics::{rigid::RigidBody, Ground, MeshCollider, StaticBody, World};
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

/// The four meshes that make up the scene, constructed once and shared
/// between physics and the renderer.
struct RoomMeshes {
    room: TriMesh,
    table: TriMesh,
    book: TriMesh,
    rug: TriMesh,
}

/// Catalog materials referenced when building the rendered scene.
struct RoomPalette<'a> {
    oak: &'a Material,
    paper: &'a Material,
    wool: &'a Material,
}

fn run() -> Result<Outcome, WorldError> {
    run_with_drop(0.0)
}

fn run_with_drop(x_offset: f64) -> Result<Outcome, WorldError> {
    // ── 1. Geometry, loaded once ────────────────────────────────────────
    let meshes = build_meshes()?;

    // ── 2. Numbers from the material catalog ────────────────────────────
    let oak = materials::find("oak")?;
    let paper = materials::find("paper")?;
    let wool = materials::find("wool-carpet")?;

    // Mass = density × volume. The volume comes from the same mesh the
    // renderer draws, so the book can't be one size on screen and another
    // in the physics.
    let book_mass = materials::mass(paper, meshes.book.volume())?;
    let grip = paper_on_oak_friction(paper, oak);
    let table_top = TABLE.y;
    let table_position = Vec3::new(0.0, TABLE.y * 0.5, 0.0);

    // ── 3. Physics ──────────────────────────────────────────────────────
    let mut world = build_physics_world(&meshes.table, table_position, book_mass, grip, x_offset)?;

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
    // Physics → renderer: a position and a rotation become a transform.
    let book_pose = Transform {
        position: book_state.position,
        rotation: book_state.orientation,
        scale: Vec3::new(1.0, 1.0, 1.0),
    };
    let palette = RoomPalette { oak, paper, wool };
    let (draw_words, mesh_count) = render_frame(&meshes, table_position, book_pose, &palette);

    Ok(Outcome {
        book_mass,
        grip,
        seconds: world.time(),
        resting_height,
        draw_words,
        meshes: mesh_count,
    })
}

/// Build the room, table, book and rug meshes once so physics and the
/// renderer share the exact same geometry.
fn build_meshes() -> Result<RoomMeshes, GeometryError> {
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
    Ok(RoomMeshes {
        room,
        table,
        book,
        rug,
    })
}

/// Paper-on-oak friction from the material catalog, falling back to the
/// surface material's own friction or `0.5` if neither is listed.
fn paper_on_oak_friction(paper: &Material, oak: &Material) -> f64 {
    materials::friction_between(paper, oak)
        .or(oak.mechanics.friction.as_ref().map(|f| f.value))
        .unwrap_or(0.5)
}

/// Set up the physics world: a floor plane at `y = 0`, the table as a
/// static triangle-mesh collider built from the drawn `TriMesh`, and the
/// tilted book released `DROP_HEIGHT` above the table at `x_offset`.
fn build_physics_world(
    table: &TriMesh,
    table_position: Vec3,
    book_mass: f64,
    grip: f64,
    x_offset: f64,
) -> Result<World, PhysicsError> {
    let mut world = World::new();
    world.ground = Some(Ground {
        y: 0.0,
        restitution: BOOK_RESTITUTION,
        friction: grip,
    });
    let table_collider =
        MeshCollider::new(table.transformed(&Transform::from_position(table_position)))?;
    let mut table_body = StaticBody::new(table_collider);
    table_body.friction = grip;
    table_body.restitution = BOOK_RESTITUTION;
    world.statics.push(table_body);

    let start = Vec3::new(x_offset, TABLE.y + DROP_HEIGHT, 0.0);
    let mut body = RigidBody::new_box(book_mass, BOOK * 0.5, start)?;
    // Tip it a little so it lands on an edge and settles, like a real drop.
    body.orientation = Quat::from_axis_angle(Vec3::new(1.0, 0.0, 0.3), 0.25);
    world.bodies.push(body);
    Ok(world)
}

/// Assemble the rendered scene from shared meshes and plain transform
/// numbers, encode one 640×360 frame, and return `(draw_words, meshes)`.
fn render_frame(
    meshes: &RoomMeshes,
    table_position: Vec3,
    book_pose: Transform,
    palette: &RoomPalette<'_>,
) -> (usize, usize) {
    let mut scene = render::Scene::new();
    scene.ev100 = 4.0;
    scene.ambient_lux = 12.0;
    scene.lights.push(render::LightSource::Point {
        position: Vec3::new(0.0, 2.2, 0.0),
        lumens: 800.0,
        range: 10.0,
        color: [1.0, 0.9, 0.75],
    });
    let room_id = scene.add_mesh(Mesh::from_trimesh(&meshes.room));
    let table_id = scene.add_mesh(Mesh::from_trimesh(&meshes.table));
    let book_id = scene.add_mesh(Mesh::from_trimesh(&meshes.book));
    let rug_id = scene.add_mesh(Mesh::from_trimesh(&meshes.rug));

    scene.add_node(room_id, Mat4::IDENTITY, look(palette.oak));
    scene.add_node(
        rug_id,
        Mat4::translation(Vec3::new(0.0, 0.005, 0.0)),
        look(palette.wool),
    );
    scene.add_node(
        table_id,
        Mat4::translation(table_position),
        look(palette.oak),
    );
    scene.add_node(book_id, book_pose.to_mat4(), look(palette.paper));
    render::Look::realistic().apply_to_scene(&mut scene);

    let camera = OrbitCamera {
        target: Vec3::new(0.0, TABLE.y, 0.0),
        distance: 2.5,
        ..OrbitCamera::default()
    };
    let mut buf = FrameBuf::new();
    let mut commands = CommandBuffer::new();
    encode_frame(&scene, &camera, 640, 360, &mut buf, &mut commands);
    (commands.words().len(), scene.meshes.len())
}

/// A physically based renderer material in the catalog material's colour and
/// roughness. The catalog stores albedo as linear RGB in `0..=1`, which is
/// what the renderer wants.
fn look(m: &Material) -> render::Material {
    render::catalog_material(m.id, render::Finish::Raw, 0.0, 0)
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
            (o.resting_height - 0.02).abs() < 0.001,
            "the book rests {} m above the table (half its {} m thickness is 0.02 m)",
            o.resting_height,
            BOOK.y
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
        let got = look(oak);
        assert_eq!(got.color, want);
        assert_eq!(got.roughness, oak_look.roughness.value as f32);
        assert_eq!(got.metallic, 0.0);
        assert_eq!(got.shading, render::Shading::Pbr);
    }

    /// A book dropped clear of the table must land on the floor, not on an
    /// invisible plane at table height: this is what proves the table, and not
    /// a raised ground, is what the book collides with.
    #[test]
    fn a_book_dropped_beside_the_table_falls_to_the_floor() {
        let o = run_with_drop(TABLE.x).expect("valid world");
        let above_floor = o.resting_height + TABLE.y;
        assert!(
            (above_floor - 0.02).abs() < 0.001,
            "the book rests {above_floor} m above the floor (half its {} m thickness is 0.02 m)",
            BOOK.y
        );
    }

    /// Dropping the book clear of the negative-X side of the table also sends
    /// it to the floor, confirming the table collider is bounded on both sides.
    #[test]
    fn a_book_dropped_on_the_negative_side_beside_the_table_falls_to_the_floor() {
        let o = run_with_drop(-TABLE.x).expect("valid world");
        let above_floor = o.resting_height + TABLE.y;
        assert!(
            (above_floor - BOOK.y * 0.5).abs() < 0.001,
            "the book rests {above_floor} m above the floor"
        );
    }

    /// Dropping the book centred on the table's right edge (`x = TABLE.x / 2`)
    /// with its initial tilt tips it off the table so it falls and comes to
    /// rest on the floor.
    #[test]
    fn a_book_dropped_half_over_the_table_edge_tips_off_onto_the_floor() {
        let o = run_with_drop(TABLE.x * 0.5).expect("valid world");
        let above_floor = o.resting_height + TABLE.y;
        assert!(
            (above_floor - BOOK.y * 0.5).abs() < 0.001,
            "edge drop resting_height={} m, above_floor={} m",
            o.resting_height,
            above_floor
        );
    }

    /// `build_meshes` creates the four shared meshes (room, table, book, rug)
    /// with non-empty geometry and exact cuboid volumes matching the example's
    /// dimensions.
    #[test]
    fn build_meshes_returns_four_meshes_with_expected_volumes() {
        let meshes = build_meshes().expect("example geometry is valid");
        assert!(meshes.room.triangle_count() > 0);
        assert!(meshes.table.triangle_count() > 0);
        assert!(meshes.book.triangle_count() > 0);
        assert!(meshes.rug.triangle_count() > 0);

        let expected_table_vol = TABLE.x * TABLE.y * TABLE.z;
        let expected_book_vol = BOOK.x * BOOK.y * BOOK.z;
        let expected_rug_vol = 2.0 * 0.01 * 1.5;
        assert!(
            (meshes.table.volume() - expected_table_vol).abs() < 1e-9,
            "table volume {}",
            meshes.table.volume()
        );
        assert!(
            (meshes.book.volume() - expected_book_vol).abs() < 1e-9,
            "book volume {}",
            meshes.book.volume()
        );
        assert!(
            (meshes.rug.volume() - expected_rug_vol).abs() < 1e-9,
            "rug volume {}",
            meshes.rug.volume()
        );
    }

    /// `paper_on_oak_friction` returns the catalog's pair friction when both
    /// materials define friction, falls back to the surface material's own
    /// friction when the pair lookup returns `None`, and defaults to `0.5`
    /// when neither material has friction data.
    #[test]
    fn paper_on_oak_friction_resolves_pair_and_fallbacks() {
        let oak = materials::find("oak").expect("oak is in catalog");
        let paper = materials::find("paper").expect("paper is in catalog");
        let water = materials::find("water").expect("water is in catalog");

        let grip = paper_on_oak_friction(paper, oak);
        assert!((grip - 0.50).abs() < 0.005, "paper-on-oak grip {grip}");

        let expected_oak = oak
            .mechanics
            .friction
            .as_ref()
            .expect("oak has friction")
            .value;
        assert_eq!(paper_on_oak_friction(water, oak), expected_oak);
        assert_eq!(paper_on_oak_friction(paper, water), 0.5);
    }

    /// `build_physics_world` places the ground plane at floor level (`y = 0`),
    /// adds the table as a static mesh collider with matching friction and
    /// restitution, and spawns the book at the requested horizontal offset.
    #[test]
    fn build_physics_world_places_ground_at_floor_and_table_in_statics() {
        let meshes = build_meshes().expect("valid meshes");
        let table_pos = Vec3::new(0.0, TABLE.y * 0.5, 0.0);
        let x_offset = 0.35;
        let world =
            build_physics_world(&meshes.table, table_pos, 1.5, 0.42, x_offset).expect("valid");

        let ground = world.ground.expect("ground plane is enabled");
        assert_eq!(ground.y, 0.0);
        assert_eq!(ground.friction, 0.42);
        assert_eq!(ground.restitution, BOOK_RESTITUTION);

        assert_eq!(world.statics.len(), 1);
        assert_eq!(world.statics[0].friction, 0.42);
        assert_eq!(world.statics[0].restitution, BOOK_RESTITUTION);

        assert_eq!(world.bodies.len(), 1);
        assert_eq!(
            world.bodies[0].position,
            Vec3::new(x_offset, TABLE.y + DROP_HEIGHT, 0.0)
        );
    }

    /// `build_physics_world` rejects non-positive book masses instead of
    /// silently constructing an invalid rigid body.
    #[test]
    fn build_physics_world_rejects_nonpositive_book_mass() {
        let meshes = build_meshes().expect("valid meshes");
        let table_pos = Vec3::new(0.0, TABLE.y * 0.5, 0.0);
        assert!(build_physics_world(&meshes.table, table_pos, 0.0, 0.5, 0.0).is_err());
        assert!(build_physics_world(&meshes.table, table_pos, -1.0, 0.5, 0.0).is_err());
    }

    /// `build_physics_world` rejects a degenerate zero-area table mesh because
    /// `MeshCollider::new` refuses zero-area triangles.
    #[test]
    fn build_physics_world_rejects_degenerate_table_mesh() {
        let degenerate = TriMesh::cuboid(Vec3::ZERO);
        let table_pos = Vec3::new(0.0, TABLE.y * 0.5, 0.0);
        assert!(build_physics_world(&degenerate, table_pos, 1.5, 0.5, 0.0).is_err());
    }

    /// `render_frame` encodes all four scene meshes into a non-empty command
    /// stream for both table-top and floor-level book poses.
    #[test]
    fn render_frame_encodes_four_meshes_for_table_and_floor_poses() {
        let meshes = build_meshes().expect("valid meshes");
        let oak = materials::find("oak").expect("oak");
        let paper = materials::find("paper").expect("paper");
        let wool = materials::find("wool-carpet").expect("wool-carpet");
        let palette = RoomPalette { oak, paper, wool };
        let table_pos = Vec3::new(0.0, TABLE.y * 0.5, 0.0);

        let on_table = Transform {
            position: Vec3::new(0.0, TABLE.y + BOOK.y * 0.5, 0.0),
            rotation: Quat::IDENTITY,
            scale: Vec3::new(1.0, 1.0, 1.0),
        };
        let (words_table, count_table) = render_frame(&meshes, table_pos, on_table, &palette);
        assert_eq!(count_table, 4);
        assert!(words_table > 0);

        let on_floor = Transform {
            position: Vec3::new(TABLE.x, BOOK.y * 0.5, 0.0),
            rotation: Quat::from_axis_angle(Vec3::new(0.0, 1.0, 0.0), 0.5),
            scale: Vec3::new(1.0, 1.0, 1.0),
        };
        let (words_floor, count_floor) = render_frame(&meshes, table_pos, on_floor, &palette);
        assert_eq!(count_floor, 4);
        assert!(words_floor > 0);
    }
}
