//! # One room mesh shared by the renderer and physics
//!
//! Demonstrates the central contract of `simbiguity-geometry`: build a single
//! [`TriMesh`] room shell once, hand it to `simbiguity-render` to draw and
//! pick, and hand the exact same mesh to `simbiguity-physics` as a
//! [`MeshCollider`] with no duplicate geometry or separate ground plane.
//!
//! 1. **One room mesh.** A 5 × 2.5 × 4 m room (`oak` floor, `lime-plaster`
//!    walls, `plaster` ceiling) with a 0.9 × 2.1 m doorway cut into the `−Z`
//!    wall, constructed once with [`TriMesh::room_shell`].
//! 2. **Drawn by the renderer.** Narrowed to GPU buffers via
//!    [`Mesh::from_trimesh`], lit under [`Look::realistic`], encoded into a
//!    draw-command buffer with [`encode_frame`], and picked via [`Scene::pick`].
//! 3. **Collided with by physics.** Wrapped directly in [`MeshCollider::new`]
//!    and placed in `World::statics` with `world.ground = None`:
//!    - A dropped box lands and comes to rest on the room mesh's own floor.
//!    - A ball launched at the solid `+X` wall bounces back inside the room.
//!    - A ball launched through the `−Z` doorway passes straight outside.
//!    - A [`CharacterController`] stands on the room floor, stops at the solid
//!      `+X` wall, and walks out through the `−Z` doorway.
//!    - [`MeshCollider::ray_cast`] measures the exact distances to the solid
//!      wall, floor and ceiling, and sees straight through the doorway.
//!
//! Run it with:
//!
//! ```text
//! cargo run -p simbiguity --example shared_room_mesh
//! ```

use simbiguity::geometry::{Aabb, Opening, Ray, RoomMaterials, TriMesh, Wall};
use simbiguity::materials::Finish;
use simbiguity::physics::{
    CharacterController, CharacterInput, CharacterSettings, MeshCollider, RigidBody, Shape,
    StaticBody, World,
};
use simbiguity::prelude::*;
use simbiguity::render::{self, encode_frame, CommandBuffer, FrameBuf, Mesh, OrbitCamera};

/// Room interior dimensions: 5 m wide, 2.5 m high, 4 m deep (SI, +Y up).
const ROOM_SIZE: Vec3 = Vec3::new(5.0, 2.5, 4.0);

/// Doorway cut into the `−Z` wall: 0.9 m wide, 2.1 m tall, centred on `x = 0`.
const DOORWAY: Opening = Opening {
    wall: Wall::MinusZ,
    centre: 0.0,
    bottom: 0.0,
    width: 0.9,
    height: 2.1,
};

/// Half-extents of the test box dropped onto the room floor (metres).
const DROP_BOX_HALF: Vec3 = Vec3::new(0.15, 0.05, 0.10);

/// Radius of the test spheres launched at the wall and doorway (metres).
const BALL_RADIUS: f64 = 0.10;

/// Pick tag assigned to the room node inside the renderer scene.
const ROOM_PICK_TAG: u32 = 1;

/// Combined error type across the geometry and physics crates used here.
#[derive(Debug)]
enum DemoError {
    /// Building the room shell failed validation.
    Geometry(GeometryError),
    /// Constructing the collider, rigid bodies or walker failed.
    Physics(PhysicsError),
}

impl std::fmt::Display for DemoError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DemoError::Geometry(e) => write!(f, "geometry: {e:?}"),
            DemoError::Physics(e) => write!(f, "physics: {e:?}"),
        }
    }
}

impl From<GeometryError> for DemoError {
    fn from(e: GeometryError) -> Self {
        DemoError::Geometry(e)
    }
}

impl From<PhysicsError> for DemoError {
    fn from(e: PhysicsError) -> Self {
        DemoError::Physics(e)
    }
}

/// Measurements taken from the renderer consuming the shared room mesh.
#[derive(Debug)]
struct RenderSummary {
    /// Vertex count of the GPU draw mesh built via `Mesh::from_trimesh`.
    vertices: usize,
    /// Triangle count of the GPU draw mesh.
    triangles: usize,
    /// Axis-aligned bounding box computed by the renderer.
    bounds: Aabb,
    /// Encoded draw-command words emitted by `encode_frame`.
    draw_words: usize,
    /// Pick tag returned by `Scene::pick` for a ray inside the room.
    pick_tag: Option<u32>,
}

/// Measurements from rigid bodies colliding with the room mesh (no `Ground`).
#[derive(Debug)]
struct RigidRoomSummary {
    /// Final height of the dropped box's centre above `y = 0` (metres).
    dropped_box_y: f64,
    /// Final `x` coordinate of the sphere thrown at the solid `+X` wall (metres).
    wall_ball_x: f64,
    /// Maximum `x` coordinate reached by the sphere thrown at the solid `+X` wall (metres).
    wall_ball_max_x: f64,
    /// Final `z` coordinate of the sphere thrown through the `−Z` doorway (metres).
    doorway_ball_z: f64,
}

/// Measurements from a first-person capsule walking inside the same collider.
#[derive(Debug)]
struct WalkerRoomSummary {
    /// Whether the walker stayed grounded on the room mesh's floor.
    grounded_on_floor: bool,
    /// Walker sole height while standing on the room floor (metres).
    floor_y: f64,
    /// Final `x` coordinate after walking into the solid `+X` wall (metres).
    wall_stop_x: f64,
    /// Final `z` coordinate after walking through the `−Z` doorway (metres).
    doorway_exit_z: f64,
}

/// Ray-cast distances from the room centre against the shared `MeshCollider`.
#[derive(Debug)]
struct RayProbeSummary {
    /// Distance to the solid `+X` wall (metres; expected `2.5`).
    plus_x_wall: Option<f64>,
    /// Distance down to the floor (metres; expected `1.25`).
    floor: Option<f64>,
    /// Distance up to the ceiling (metres; expected `1.25`).
    ceiling: Option<f64>,
    /// Ray straight through the `−Z` doorway (expected `None`).
    doorway: Option<f64>,
}

/// Full outcome of running the single-room-mesh scenario end to end.
#[derive(Debug)]
struct Outcome {
    /// Vertex count of the source `TriMesh`.
    source_vertices: usize,
    /// Triangle count of the source `TriMesh`.
    source_triangles: usize,
    /// Total surface area of the room shell minus its doorway (m²).
    surface_area_m2: f64,
    /// Bounding box of the source `TriMesh`.
    source_bounds: Aabb,
    /// Triangle count of the physics `MeshCollider`.
    collider_triangles: usize,
    /// Bounding box of the physics `MeshCollider`.
    collider_bounds: Aabb,
    /// Renderer summary.
    render: RenderSummary,
    /// Rigid-body simulation summary.
    rigid: RigidRoomSummary,
    /// Character-controller simulation summary.
    walker: WalkerRoomSummary,
    /// Ray-cast probe summary.
    rays: RayProbeSummary,
}

fn main() {
    match run() {
        Ok(o) => print!("{}", format_outcome(&o)),
        Err(e) => {
            eprintln!("shared_room_mesh failed: {e}");
            std::process::exit(1);
        }
    }
}

/// Formats an [`Outcome`] into a six-line human-readable report covering
/// geometry, renderer, collider, rigid bodies, walker, and ray probes.
fn format_outcome(o: &Outcome) -> String {
    format!(
        "shared room mesh: {} vertices, {} triangles, {:.2} m^2, bounds {:?}..{:?}\n\
         renderer: {} vertices, {} triangles, {} draw words, pick={:?}, bounds {:?}..{:?}\n\
         physics collider: {} triangles, bounds {:?}..{:?}\n\
         rigid bodies (no ground plane): dropped box y={:.3} m, wall ball x={:.3} m (max {:.3} m), doorway ball z={:.3} m\n\
         walker: grounded={} (y={:.4} m), stopped at +X wall x={:.3} m, walked through -Z doorway z={:.3} m\n\
         rays from centre: +X wall={:?} m, floor={:?} m, ceiling={:?} m, -Z doorway={:?}\n",
        o.source_vertices,
        o.source_triangles,
        o.surface_area_m2,
        o.source_bounds.min,
        o.source_bounds.max,
        o.render.vertices,
        o.render.triangles,
        o.render.draw_words,
        o.render.pick_tag,
        o.render.bounds.min,
        o.render.bounds.max,
        o.collider_triangles,
        o.collider_bounds.min,
        o.collider_bounds.max,
        o.rigid.dropped_box_y,
        o.rigid.wall_ball_x,
        o.rigid.wall_ball_max_x,
        o.rigid.doorway_ball_z,
        o.walker.grounded_on_floor,
        o.walker.floor_y,
        o.walker.wall_stop_x,
        o.walker.doorway_exit_z,
        o.rays.plus_x_wall,
        o.rays.floor,
        o.rays.ceiling,
        o.rays.doorway
    )
}

/// Builds the single shared room mesh once: a 5 × 2.5 × 4 m room shell with
/// a doorway cut into the `−Z` wall.
fn build_room_mesh() -> Result<TriMesh, GeometryError> {
    TriMesh::room_shell(
        ROOM_SIZE,
        &[DOORWAY],
        RoomMaterials {
            floor: "oak",
            walls: "lime-plaster",
            ceiling: "plaster",
        },
    )
}

/// Builds a realistic-lit renderer scene containing the room mesh tagged with
/// [`ROOM_PICK_TAG`].
fn build_render_scene(draw_mesh: Mesh) -> render::Scene {
    let mut scene = render::Scene::new();
    scene.ev100 = 4.0;
    scene.ambient_lux = 12.0;
    scene.lights.push(render::LightSource::Point {
        position: Vec3::new(0.0, 2.2, 0.0),
        lumens: 800.0,
        range: 10.0,
        color: [1.0, 0.92, 0.80],
    });
    let mesh_id = scene.add_mesh(draw_mesh);
    let material = render::catalog_material("lime-plaster", Finish::Raw, 0.0, 0);
    let node_id = scene.add_node(mesh_id, Mat4::IDENTITY, material);
    scene.node_mut(node_id).pick = Some(ROOM_PICK_TAG);
    render::Look::realistic().apply_to_scene(&mut scene);
    scene
}

/// Hands the shared `TriMesh` to `simbiguity-render`, encodes one 640×360
/// frame under `Look::realistic`, and picks the room node with a shared `Ray`.
fn render_room(room: &TriMesh) -> RenderSummary {
    let draw_mesh = Mesh::from_trimesh(room);
    let vertices = draw_mesh.vertex_count();
    let triangles = draw_mesh.triangle_count();
    let bounds = draw_mesh.bounds();
    let scene = build_render_scene(draw_mesh);

    let camera = OrbitCamera {
        target: Vec3::new(0.0, 1.0, -2.0),
        distance: 2.2,
        ..OrbitCamera::default()
    };
    let mut buf = FrameBuf::new();
    let mut commands = CommandBuffer::new();
    encode_frame(&scene, &camera, 640, 360, &mut buf, &mut commands);

    let pick_ray = Ray::new(Vec3::new(0.0, 1.25, 0.0), Vec3::X);
    let pick_tag = scene.pick(&pick_ray).map(|hit| hit.tag);

    RenderSummary {
        vertices,
        triangles,
        bounds,
        draw_words: commands.words().len(),
        pick_tag,
    }
}

/// Builds a rigid-body `World` whose only static obstacle is the shared room
/// `MeshCollider` (`world.ground = None`), populated with a dropped box, a
/// sphere launched at the solid `+X` wall, and a sphere launched through the
/// `−Z` doorway.
fn build_rigid_world(collider: &MeshCollider) -> Result<World, PhysicsError> {
    let mut world = World::new();
    world.ground = None;
    let room_static = StaticBody::new(collider.clone()).made_of("oak", Finish::Raw, 0.0)?;
    world.statics.push(room_static);

    // 0: Box dropped onto the room mesh's floor.
    let mut dropped_box = RigidBody::new(
        1.0,
        Shape::Box {
            half_extents: DROP_BOX_HALF,
        },
        Vec3::new(-0.8, 0.6, 0.5),
    )?;
    dropped_box.restitution = 0.05;
    world.bodies.push(dropped_box);

    // 1: Sphere launched horizontally at the solid +X wall (x = +2.5 m).
    let mut wall_ball = RigidBody::new(
        0.5,
        Shape::Sphere { r: BALL_RADIUS },
        Vec3::new(0.0, 0.8, 0.8),
    )?;
    wall_ball.linear_velocity = Vec3::new(6.0, 0.0, 0.0);
    wall_ball.restitution = 0.4;
    wall_ball.ccd = true;
    world.bodies.push(wall_ball);

    // 2: Sphere launched straight through the -Z doorway (z = -2.0 m).
    let mut doorway_ball = RigidBody::new(
        0.5,
        Shape::Sphere { r: BALL_RADIUS },
        Vec3::new(0.0, 0.8, 0.0),
    )?;
    doorway_ball.linear_velocity = Vec3::new(0.0, 0.0, -6.0);
    doorway_ball.ccd = true;
    world.bodies.push(doorway_ball);

    Ok(world)
}

/// Runs rigid-body dynamics inside the room mesh collider alone (`world.ground
/// = None`), proving the room's floor supports falling bodies, its solid `+X`
/// wall stops impacts, and its `−Z` doorway lets bodies exit.
fn simulate_rigid_bodies_in_room(
    collider: &MeshCollider,
) -> Result<RigidRoomSummary, PhysicsError> {
    let mut world = build_rigid_world(collider)?;
    let mut lockstep = Lockstep::new(FixedClock::new(Seconds::from_hz(240.0)));
    let mut wall_ball_max_x = f64::NEG_INFINITY;
    for _frame in 0..90 {
        lockstep.advance(Seconds::from_hz(60.0), &mut [&mut world]);
        wall_ball_max_x = wall_ball_max_x.max(world.bodies[1].position.x);
    }

    Ok(RigidRoomSummary {
        dropped_box_y: world.bodies[0].position.y,
        wall_ball_x: world.bodies[1].position.x,
        wall_ball_max_x,
        doorway_ball_z: world.bodies[2].position.z,
    })
}

/// Steps a [`CharacterController`] from `start` along `wish` for `steps`
/// fixed 60 Hz ticks against `colliders`.
fn walk_controller(
    start: Vec3,
    wish: Vec3,
    colliders: &[MeshCollider],
    steps: usize,
) -> Result<CharacterController, PhysicsError> {
    let mut controller = CharacterController::new(start, CharacterSettings::default())?;
    let input = CharacterInput { wish };
    let dt = 1.0 / 60.0;
    for _ in 0..steps {
        controller.step(&input, colliders, dt)?;
    }
    Ok(controller)
}

/// Steps a first-person `CharacterController` against the shared room mesh
/// collider: walks into the solid `+X` wall (stopped inside the room) and
/// walks straight through the `−Z` doorway (exits outside the room).
fn simulate_walker_in_room(collider: &MeshCollider) -> Result<WalkerRoomSummary, PhysicsError> {
    let colliders = core::slice::from_ref(collider);
    let toward_wall = walk_controller(Vec3::new(0.0, 0.0, 0.5), Vec3::X, colliders, 150)?;
    let toward_door = walk_controller(Vec3::new(0.0, 0.0, 0.0), -Vec3::Z, colliders, 150)?;

    Ok(WalkerRoomSummary {
        grounded_on_floor: toward_wall.grounded,
        floor_y: toward_wall.position.y,
        wall_stop_x: toward_wall.position.x,
        doorway_exit_z: toward_door.position.z,
    })
}

/// Casts rays from the room's geometric centre against the shared
/// `MeshCollider` to verify solid surfaces and the doorway opening.
fn probe_room_rays(collider: &MeshCollider) -> RayProbeSummary {
    let centre = Vec3::new(0.0, ROOM_SIZE.y * 0.5, 0.0);
    RayProbeSummary {
        plus_x_wall: collider
            .ray_cast(&Ray::new(centre, Vec3::X))
            .map(|h| h.distance),
        floor: collider
            .ray_cast(&Ray::new(centre, -Vec3::Y))
            .map(|h| h.distance),
        ceiling: collider
            .ray_cast(&Ray::new(centre, Vec3::Y))
            .map(|h| h.distance),
        doorway: collider
            .ray_cast(&Ray::new(centre, -Vec3::Z))
            .map(|h| h.distance),
    }
}

/// Runs the full scenario: one `TriMesh` room shell created once, rendered by
/// `simbiguity-render`, and used directly as a physics `MeshCollider`.
fn run() -> Result<Outcome, DemoError> {
    let room = build_room_mesh()?;
    let render = render_room(&room);
    let collider = MeshCollider::new(room.clone())?;
    let rigid = simulate_rigid_bodies_in_room(&collider)?;
    let walker = simulate_walker_in_room(&collider)?;
    let rays = probe_room_rays(&collider);

    Ok(Outcome {
        source_vertices: room.vertex_count(),
        source_triangles: room.triangle_count(),
        surface_area_m2: room.area(),
        source_bounds: room.bounds(),
        collider_triangles: collider.triangle_count(),
        collider_bounds: collider.bounds(),
        render,
        rigid,
        walker,
        rays,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bounds_approx_eq(a: Aabb, b: Aabb, tol: f64) -> bool {
        (a.min - b.min).length() <= tol && (a.max - b.max).length() <= tol
    }

    fn closed_room_mesh() -> TriMesh {
        TriMesh::room_shell(
            ROOM_SIZE,
            &[],
            RoomMaterials {
                floor: "oak",
                walls: "lime-plaster",
                ceiling: "plaster",
            },
        )
        .expect("closed room shell is valid")
    }

    /// The shared room shell has exact interior bounds, inward surface area
    /// minus the 0.9 × 2.1 m doorway opening, and non-empty geometry.
    #[test]
    fn build_room_mesh_builds_room_shell_with_expected_area_and_bounds() {
        let room = build_room_mesh().expect("room shell builds cleanly");
        assert!(room.vertex_count() > 0);
        assert!(room.triangle_count() > 0);

        let expected_bounds = Aabb {
            min: Vec3::new(-ROOM_SIZE.x * 0.5, 0.0, -ROOM_SIZE.z * 0.5),
            max: Vec3::new(ROOM_SIZE.x * 0.5, ROOM_SIZE.y, ROOM_SIZE.z * 0.5),
        };
        assert!(
            bounds_approx_eq(room.bounds(), expected_bounds, 1e-12),
            "unexpected room bounds: {:?}",
            room.bounds()
        );

        let full_area = 2.0
            * (ROOM_SIZE.x * ROOM_SIZE.z + ROOM_SIZE.x * ROOM_SIZE.y + ROOM_SIZE.z * ROOM_SIZE.y);
        let expected_area = full_area - DOORWAY.width * DOORWAY.height;
        assert!(
            (room.area() - expected_area).abs() < 1e-9,
            "room area {} m^2 != expected {} m^2",
            room.area(),
            expected_area
        );
    }

    /// `build_render_scene` mounts the room draw mesh with the configured
    /// lighting, pick tag, and picking hit from inside the room while a ray
    /// outside the room misses.
    #[test]
    fn build_render_scene_configures_lighting_and_room_pick_tag() {
        let room = build_room_mesh().expect("valid room");
        let scene = build_render_scene(Mesh::from_trimesh(&room));

        assert_eq!(scene.ev100, 4.0);
        assert_eq!(scene.ambient_lux, 12.0);
        assert_eq!(scene.lights.len(), 1);

        let hit_ray = Ray::new(Vec3::new(0.0, 1.25, 0.0), Vec3::X);
        let hit = scene.pick(&hit_ray).expect("ray inside room hits wall");
        assert_eq!(hit.tag, ROOM_PICK_TAG);

        let miss_ray = Ray::new(Vec3::new(10.0, 1.25, 0.0), Vec3::X);
        assert!(
            scene.pick(&miss_ray).is_none(),
            "ray outside room pointing away must miss"
        );
    }

    /// `render_room` preserves the source `TriMesh`'s vertex count, triangle
    /// count, and bounding box across `Mesh::from_trimesh`, emits draw words,
    /// and picks the room node.
    #[test]
    fn render_room_matches_source_mesh_counts_and_bounds() {
        let room = build_room_mesh().expect("valid room");
        let summary = render_room(&room);

        assert_eq!(summary.vertices, room.vertex_count());
        assert_eq!(summary.triangles, room.triangle_count());
        assert!(
            bounds_approx_eq(summary.bounds, room.bounds(), 1e-5),
            "render bounds {:?} != room bounds {:?}",
            summary.bounds,
            room.bounds()
        );
        assert!(summary.draw_words > 0);
        assert_eq!(summary.pick_tag, Some(ROOM_PICK_TAG));
    }

    /// `render_room` also handles a smaller closed room shell without openings,
    /// proving it does not hard-code the doorway room's counts or bounds.
    #[test]
    fn render_room_handles_smaller_closed_room_mesh() {
        let small = TriMesh::room_shell(
            Vec3::new(3.0, 2.2, 3.0),
            &[],
            RoomMaterials {
                floor: "oak",
                walls: "lime-plaster",
                ceiling: "plaster",
            },
        )
        .expect("small room is valid");
        let summary = render_room(&small);

        assert_eq!(summary.vertices, small.vertex_count());
        assert_eq!(summary.triangles, small.triangle_count());
        assert!(bounds_approx_eq(summary.bounds, small.bounds(), 1e-5));
        assert!(summary.draw_words > 0);
        assert_eq!(summary.pick_tag, Some(ROOM_PICK_TAG));
    }

    /// `build_rigid_world` disables `world.ground`, registers the shared room
    /// collider as the sole static body, and spawns the box, wall ball, and
    /// doorway ball with their expected initial velocities and CCD flags.
    #[test]
    fn build_rigid_world_disables_ground_and_populates_three_bodies() {
        let room = build_room_mesh().expect("valid room");
        let collider = MeshCollider::new(room).expect("valid collider");
        let world = build_rigid_world(&collider).expect("valid rigid world");

        assert!(world.ground.is_none(), "room floor must replace Ground");
        assert_eq!(world.statics.len(), 1);
        assert_eq!(world.bodies.len(), 3);
        assert_eq!(world.bodies[0].linear_velocity, Vec3::ZERO);
        assert!(world.bodies[1].linear_velocity.x > 0.0 && world.bodies[1].ccd);
        assert!(world.bodies[2].linear_velocity.z < 0.0 && world.bodies[2].ccd);
    }

    /// With `world.ground = None`, rigid bodies rest on the room mesh's own
    /// floor, bounce off its solid `+X` wall without tunnelling, and fly out
    /// through its `−Z` doorway.
    #[test]
    fn simulate_rigid_bodies_stops_at_floor_and_wall_but_exits_doorway() {
        let room = build_room_mesh().expect("valid room");
        let collider = MeshCollider::new(room).expect("valid collider");
        let rigid = simulate_rigid_bodies_in_room(&collider).expect("simulation succeeds");

        assert!(
            (rigid.dropped_box_y - DROP_BOX_HALF.y).abs() < 0.01,
            "dropped box should rest at y={} m, got {} m",
            DROP_BOX_HALF.y,
            rigid.dropped_box_y
        );
        let wall_limit = ROOM_SIZE.x * 0.5 - BALL_RADIUS;
        assert!(
            rigid.wall_ball_max_x <= wall_limit + 0.02,
            "wall ball penetrated +X wall: max_x={} m (limit {} m)",
            rigid.wall_ball_max_x,
            wall_limit
        );
        assert!(
            rigid.wall_ball_x < wall_limit,
            "wall ball should bounce back inside room, ended at x={} m",
            rigid.wall_ball_x
        );
        assert!(
            rigid.doorway_ball_z < -ROOM_SIZE.z * 0.5 - 1.0,
            "doorway ball should exit past -Z wall, ended at z={} m",
            rigid.doorway_ball_z
        );
    }

    /// Removing the doorway from the room mesh stops the `−Z` ball inside the
    /// room, proving the doorway cut in the shared mesh is what allowed exit.
    #[test]
    fn simulate_rigid_bodies_blocks_doorway_ball_in_closed_room() {
        let collider = MeshCollider::new(closed_room_mesh()).expect("valid closed collider");
        let rigid = simulate_rigid_bodies_in_room(&collider).expect("simulation succeeds");

        assert!(
            rigid.doorway_ball_z > -ROOM_SIZE.z * 0.5,
            "closed -Z wall must block ball inside room, got z={} m",
            rigid.doorway_ball_z
        );
    }

    /// `walk_controller` leaves the character untouched when `steps == 0` and
    /// advances along the wish direction while staying grounded for non-zero
    /// steps.
    #[test]
    fn walk_controller_respects_zero_and_positive_step_counts() {
        let room = build_room_mesh().expect("valid room");
        let collider = MeshCollider::new(room).expect("valid collider");
        let colliders = core::slice::from_ref(&collider);
        let start = Vec3::new(0.0, 0.0, 0.5);

        let idle = walk_controller(start, Vec3::X, colliders, 0).expect("0 steps succeeds");
        assert_eq!(idle.position, start);

        let moved = walk_controller(start, Vec3::X, colliders, 30).expect("30 steps succeeds");
        assert!(moved.grounded);
        assert!(moved.position.x > start.x);
        assert!(moved.position.y.abs() < 1e-3);
    }

    /// `walk_controller` propagates physics validation errors when given a
    /// non-finite starting position.
    #[test]
    fn walk_controller_rejects_nonfinite_start_position() {
        let room = build_room_mesh().expect("valid room");
        let collider = MeshCollider::new(room).expect("valid collider");
        let colliders = core::slice::from_ref(&collider);

        let err = walk_controller(Vec3::new(f64::NAN, 0.0, 0.0), Vec3::X, colliders, 1);
        assert!(err.is_err());
    }

    /// A first-person `CharacterController` stays grounded on the room floor,
    /// stops cleanly at the solid `+X` wall, and walks out through the `−Z`
    /// doorway.
    #[test]
    fn simulate_walker_in_room_stands_on_floor_stops_at_wall_and_exits_doorway() {
        let room = build_room_mesh().expect("valid room");
        let collider = MeshCollider::new(room).expect("valid collider");
        let walker = simulate_walker_in_room(&collider).expect("walker simulation succeeds");

        assert!(walker.grounded_on_floor);
        assert!(
            walker.floor_y.abs() < 1e-3,
            "walker floor height {} m != 0",
            walker.floor_y
        );
        assert!(
            walker.wall_stop_x <= ROOM_SIZE.x * 0.5 - 0.25 && walker.wall_stop_x > 1.5,
            "walker should stop at +X wall with capsule clearance, got x={} m",
            walker.wall_stop_x
        );
        assert!(
            walker.doorway_exit_z < -ROOM_SIZE.z * 0.5 - 0.5,
            "walker should exit through -Z doorway, got z={} m",
            walker.doorway_exit_z
        );
    }

    /// Ray casts from the room centre hit the solid `+X` wall at 2.5 m, floor
    /// and ceiling at 1.25 m, and pass unobstructed through the `−Z` doorway.
    #[test]
    fn probe_room_rays_measures_surfaces_and_passes_through_doorway() {
        let room = build_room_mesh().expect("valid room");
        let collider = MeshCollider::new(room).expect("valid collider");
        let rays = probe_room_rays(&collider);

        let plus_x = rays.plus_x_wall.expect("ray hits +X wall");
        let floor = rays.floor.expect("ray hits floor");
        let ceiling = rays.ceiling.expect("ray hits ceiling");

        assert!((plus_x - ROOM_SIZE.x * 0.5).abs() < 1e-9);
        assert!((floor - ROOM_SIZE.y * 0.5).abs() < 1e-9);
        assert!((ceiling - ROOM_SIZE.y * 0.5).abs() < 1e-9);
        assert!(
            rays.doorway.is_none(),
            "ray through -Z doorway should not hit"
        );
    }

    /// Against a closed room with no doorway, the `−Z` ray hits the wall at
    /// half the room depth (`2.0 m`).
    #[test]
    fn probe_room_rays_hits_minus_z_wall_when_doorway_is_absent() {
        let collider = MeshCollider::new(closed_room_mesh()).expect("valid closed collider");
        let rays = probe_room_rays(&collider);
        let wall_dist = rays.doorway.expect("closed -Z wall stops ray");
        assert!((wall_dist - ROOM_SIZE.z * 0.5).abs() < 1e-9);
    }

    /// End-to-end `run` proves geometry, renderer, and physics all consume the
    /// exact same room mesh with identical triangle counts and matching bounds.
    #[test]
    fn run_shares_one_room_mesh_across_geometry_renderer_and_physics() {
        let o = run().expect("end-to-end scenario succeeds");

        assert_eq!(o.source_vertices, o.render.vertices);
        assert_eq!(o.source_triangles, o.render.triangles);
        assert_eq!(o.source_triangles, o.collider_triangles);
        assert!(bounds_approx_eq(o.source_bounds, o.collider_bounds, 1e-12));
        assert!(bounds_approx_eq(o.source_bounds, o.render.bounds, 1e-5));
        assert!(o.render.draw_words > 0);
        assert_eq!(o.render.pick_tag, Some(ROOM_PICK_TAG));
        assert!((o.rigid.dropped_box_y - DROP_BOX_HALF.y).abs() < 0.01);
        assert!(o.rigid.doorway_ball_z < -ROOM_SIZE.z * 0.5 - 1.0);
        assert!(o.walker.grounded_on_floor);
        assert!(o.walker.doorway_exit_z < -ROOM_SIZE.z * 0.5 - 0.5);
        assert!(o.rays.doorway.is_none());
    }

    /// `format_outcome` produces all six summary lines with the shared
    /// triangle count and key measurements.
    #[test]
    fn format_outcome_includes_all_six_summary_lines() {
        let o = run().expect("scenario succeeds");
        let text = format_outcome(&o);
        let lines: Vec<&str> = text.lines().collect();

        assert_eq!(lines.len(), 6);
        assert!(lines[0].starts_with("shared room mesh:"));
        assert!(lines[1].starts_with("renderer:"));
        assert!(lines[2].starts_with("physics collider:"));
        assert!(lines[3].starts_with("rigid bodies (no ground plane):"));
        assert!(lines[4].starts_with("walker:"));
        assert!(lines[5].starts_with("rays from centre:"));
        assert!(text.contains(&format!("{} triangles", o.source_triangles)));
    }

    /// `DemoError` converts and formats both `GeometryError` and
    /// `PhysicsError` with their respective prefixes.
    #[test]
    fn demo_error_formats_geometry_and_physics_variants() {
        let geo_err: DemoError = TriMesh::room_shell(
            Vec3::ZERO,
            &[],
            RoomMaterials {
                floor: "oak",
                walls: "lime-plaster",
                ceiling: "plaster",
            },
        )
        .expect_err("zero-size room must fail")
        .into();
        assert!(geo_err.to_string().starts_with("geometry:"));

        let phys_err: DemoError = MeshCollider::new(TriMesh::cuboid(Vec3::ZERO))
            .expect_err("degenerate cuboid collider must fail")
            .into();
        assert!(phys_err.to_string().starts_with("physics:"));
    }
}
