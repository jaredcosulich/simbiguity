//! Procedural room furnishings, rule-based deterministic room dressing,
//! coarse distance LOD chains, scanned CC0 prop slots and portal doorway
//! assembly for [`crate::house_scene`].

mod compact;
mod fixtures;
mod rooms;
mod scanned;

use std::vec;
use std::vec::Vec;

use simbiguity_geometry::Aabb as GeoAabb;
use simbiguity_math::{Mat4, Vec3};
use simbiguity_props::dress::{
    dress_room, PlacedItemKind, PlacementSurface, RoomDressingSpec, RoomUse,
};
use simbiguity_render::{Aabb, CellId, LightSource, Material, NodeId};

pub(crate) use self::fixtures::RoomFixtures;
use self::fixtures::{
    BOOK_ROW_NARROW_W, BOOK_ROW_WIDE_W, PICTURE_BASE_H, PICTURE_BASE_W, P_BOOK_ROW_NARROW,
    P_BOOK_ROW_WIDE, P_BOOK_STACK_2, P_BOOK_STACK_3, P_BOOK_STACK_4, P_BOTTLE, P_CANDLESTICK,
    P_CUP, P_FB_ALARM_CLOCK, P_FB_BRASS_LANTERN, P_FB_BRASS_VASE, P_FB_CERAMIC_VASE, P_PICTURE,
    P_POCKET_WATCH, P_RUG, P_SKIRTING, P_WRITING_BOX,
};
use self::rooms::{place_room_furniture, RoomLayoutCtx};
pub(crate) use self::scanned::install_scanned_model;
use crate::house_scene::{
    room, room_centre, Builder, Door, ScannedSlot, COLUMNS, CROSS_DOORS, DOOR_HEIGHT, DOOR_WIDTH,
    HEIGHT, LAMP_RANGE, ROOM, ROWS, WALL,
};

struct RoomDoors {
    north: bool,
    south: bool,
    west: bool,
    east: bool,
}

#[allow(clippy::too_many_arguments)]
#[inline(never)]
fn place_skirting(
    b: &mut Builder,
    fixtures: &RoomFixtures,
    here: CellId,
    ctr: Vec3,
    doors: &RoomDoors,
    sz_north: f64,
    sz_south: f64,
    sx_west: f64,
    sx_east: f64,
    lod_nodes: &mut Vec<NodeId>,
) {
    let walls = [
        (!doors.north, Vec3::new(ctr.x, 0.0, sz_north), 0.0),
        (
            !doors.south,
            Vec3::new(ctr.x, 0.0, sz_south),
            core::f64::consts::PI,
        ),
        (
            !doors.west,
            Vec3::new(sx_west, 0.0, ctr.z),
            -core::f64::consts::FRAC_PI_2,
        ),
        (
            !doors.east,
            Vec3::new(sx_east, 0.0, ctr.z),
            core::f64::consts::FRAC_PI_2,
        ),
    ];
    for (present, pos, yaw) in walls {
        if present {
            fixtures.place_pos_yaw(P_SKIRTING, b, pos, yaw, here, lod_nodes);
        }
    }
}

#[inline(never)]
fn build_corridor_keep_out(bb: Aabb, ctr: Vec3, doors: &RoomDoors) -> Vec<GeoAabb> {
    let mut keep_out = vec![GeoAabb {
        min: Vec3::new(bb.min.x, 0.0, ctr.z - 0.56),
        max: Vec3::new(bb.max.x, HEIGHT, ctr.z + 0.56),
    }];
    for &(present, z0, z1) in &[
        (doors.south, bb.min.z, ctr.z),
        (doors.north, ctr.z, bb.max.z),
    ] {
        if present {
            keep_out.push(GeoAabb {
                min: Vec3::new(ctr.x - 0.58, 0.0, z0),
                max: Vec3::new(ctr.x + 0.58, HEIGHT, z1),
            });
        }
    }
    keep_out
}

#[allow(clippy::too_many_arguments)]
#[inline(never)]
fn register_wall_art_surfaces(
    surfaces: &mut Vec<PlacementSurface>,
    room_use: RoomUse,
    r: usize,
    ctr: Vec3,
    doors: &RoomDoors,
    sz_north: f64,
    sz_south: f64,
    sx_west: f64,
    sx_east: f64,
) {
    let pi = core::f64::consts::PI;
    let half_pi = core::f64::consts::FRAC_PI_2;
    let is_lib = matches!(room_use, RoomUse::Library);
    let art_x = if matches!(
        room_use,
        RoomUse::Study | RoomUse::Parlour | RoomUse::Studio
    ) && r == 0
    {
        ctr.x + 0.55
    } else {
        ctr.x
    };
    let walls = [
        (
            !doors.north && !(is_lib && r == 0),
            Vec3::new(art_x, 0.0, sz_north),
            1.65,
            pi,
        ),
        (
            !doors.south && !(is_lib && r == 1),
            Vec3::new(ctr.x, 0.0, sz_south),
            1.65,
            0.0,
        ),
        (!doors.west, Vec3::new(sx_west, 0.0, ctr.z), 1.9, half_pi),
        (!doors.east, Vec3::new(sx_east, 0.0, ctr.z), 1.9, -half_pi),
    ];
    for (ok, pos, w, yaw) in walls {
        if ok {
            surfaces.push(PlacementSurface::wall_segment(pos, w, HEIGHT, yaw));
        }
    }
}

#[inline(never)]
fn instantiate_dressing_items(
    b: &mut Builder,
    fixtures: &RoomFixtures,
    here: CellId,
    items: &[simbiguity_props::dress::PlacedClutter],
    lod_nodes: &mut Vec<NodeId>,
    scanned_slots: &mut Vec<ScannedSlot>,
) {
    for item in items {
        let base_tf = item.transform.to_mat4();
        match item.kind {
            PlacedItemKind::BookRow { width, .. } => {
                let (idx, base_w) = if width >= 0.58 {
                    (P_BOOK_ROW_WIDE, BOOK_ROW_WIDE_W)
                } else {
                    (P_BOOK_ROW_NARROW, BOOK_ROW_NARROW_W)
                };
                let sx = simbiguity_math::float::clamp_f64(width / base_w, 0.45, 1.35);
                fixtures.place(
                    idx,
                    b,
                    &(base_tf * Mat4::scale(Vec3::new(sx, 1.0, 1.0))),
                    here,
                    lod_nodes,
                );
            }
            PlacedItemKind::BookStack { count } => {
                let idx = match count {
                    0..=2 => P_BOOK_STACK_2,
                    3 => P_BOOK_STACK_3,
                    _ => P_BOOK_STACK_4,
                };
                fixtures.place(idx, b, &base_tf, here, lod_nodes);
            }
            PlacedItemKind::Cup
            | PlacedItemKind::Bottle
            | PlacedItemKind::Candlestick { .. }
            | PlacedItemKind::WritingBox
            | PlacedItemKind::PocketWatch
            | PlacedItemKind::Rug { .. } => {
                let idx = match item.kind {
                    PlacedItemKind::Cup => P_CUP,
                    PlacedItemKind::Bottle => P_BOTTLE,
                    PlacedItemKind::Candlestick { .. } => P_CANDLESTICK,
                    PlacedItemKind::WritingBox => P_WRITING_BOX,
                    PlacedItemKind::PocketWatch => P_POCKET_WATCH,
                    _ => P_RUG,
                };
                fixtures.place(idx, b, &base_tf, here, lod_nodes);
            }
            PlacedItemKind::PictureFrame { width, height } => {
                let sx = simbiguity_math::float::clamp_f64(width / PICTURE_BASE_W, 0.7, 1.45);
                let sy = simbiguity_math::float::clamp_f64(height / PICTURE_BASE_H, 0.7, 1.45);
                fixtures.place(
                    P_PICTURE,
                    b,
                    &(base_tf * Mat4::scale(Vec3::new(sx, sy, 1.0))),
                    here,
                    lod_nodes,
                );
            }
            PlacedItemKind::ScannedAsset { id, .. } => {
                let idx = match id {
                    "ceramic_vase" => P_FB_CERAMIC_VASE,
                    "brass_vase" => P_FB_BRASS_VASE,
                    "alarm_clock" => P_FB_ALARM_CLOCK,
                    "brass_lantern" => P_FB_BRASS_LANTERN,
                    _ => P_FB_CERAMIC_VASE,
                };
                let fallback_nodes = fixtures.place(idx, b, &base_tf, here, lod_nodes);
                scanned_slots.push(ScannedSlot {
                    id,
                    room: here,
                    transform: base_tf,
                    fallback_nodes,
                    seed: item.seed,
                });
            }
        }
    }
}

#[inline(never)]
fn place_ceiling_pendant(
    b: &mut Builder,
    fixtures: &RoomFixtures,
    pendant_spectrum: &simbiguity_render::Spectrum,
    here: CellId,
    ctr: Vec3,
) {
    let lamp = Vec3::new(ctr.x, HEIGHT - 0.42, ctr.z);
    let n =
        b.s.add_node(fixtures.bulb, Mat4::translation(lamp), fixtures.bulb_mat);
    b.level.place(here, n);
    let shade_node =
        b.s.add_node(fixtures.shade, Mat4::translation(lamp), fixtures.shade_mat);
    b.level.place(here, shade_node);
    b.slab(
        lamp + Vec3::new(-0.005, 0.0, -0.005),
        Vec3::new(lamp.x + 0.005, HEIGHT, lamp.z + 0.005),
        &Material::unlit([0.1, 0.1, 0.1]).with_emissive(0.01),
        &[here],
    );
    let light_idx = b.s.lights.len();
    b.s.lights.push(
        LightSource::sphere(lamp, 0.06, fixtures.pendant_lumens, LAMP_RANGE, [1.0; 3])
            .with_ies(fixtures.shade_ies, -Vec3::Y),
    );
    b.s.set_light_spectrum(light_idx, pendant_spectrum);
}

/// Appends corridor walking-traffic centre-line polylines `[x, z]` into `out`.
fn push_corridor_traffic_paths(keep_out: &[GeoAabb], out: &mut Vec<Vec<[f64; 2]>>) {
    for box_a in keep_out {
        let sx = box_a.max.x - box_a.min.x;
        let sz = box_a.max.z - box_a.min.z;
        let cx = 0.5 * (box_a.min.x + box_a.max.x);
        let cz = 0.5 * (box_a.min.z + box_a.max.z);
        out.push(if sx >= sz {
            vec![[box_a.min.x, cz], [box_a.max.x, cz]]
        } else {
            vec![[cx, box_a.min.z], [cx, box_a.max.z]]
        });
    }
}

/// Furnishes one house room according to its [`RoomUse`] with varied major
/// furniture, deterministic rule-based clutter via [`dress_room`], distance LOD
/// chains, scanned CC0 slots, and the shaded ceiling pendant.
#[allow(clippy::too_many_arguments)]
#[inline(never)]
pub(crate) fn furnish_room(
    b: &mut Builder,
    fixtures: &RoomFixtures,
    pendant_spectrum: &simbiguity_render::Spectrum,
    c: usize,
    r: usize,
    here: CellId,
    bb: Aabb,
    ctr: Vec3,
    room_seed: u64,
    lod_nodes: &mut Vec<NodeId>,
    scanned_slots: &mut Vec<ScannedSlot>,
    all_traffic: &mut Vec<Vec<[f64; 2]>>,
) {
    let inset = WALL * 0.5 + 0.002;
    let sz_north = bb.max.z - inset;
    let sz_south = bb.min.z + inset;
    let sx_west = bb.min.x + inset;
    let sx_east = bb.max.x - inset;

    let doors = RoomDoors {
        north: r == 1 && CROSS_DOORS.contains(&c),
        south: r == 0 && CROSS_DOORS.contains(&c),
        west: c > 0,
        east: c + 1 < COLUMNS,
    };

    place_skirting(
        b, fixtures, here, ctr, &doors, sz_north, sz_south, sx_west, sx_east, lod_nodes,
    );

    let room_use = RoomUse::from_index(here.0);
    let ctx = RoomLayoutCtx {
        here,
        ctr,
        room_seed,
        primary_sign: if r == 0 { 1.0 } else { -1.0 },
        wall_z_primary: if r == 0 { sz_north } else { sz_south },
        wall_z_secondary: if r == 0 { sz_south } else { sz_north },
        primary_inward_yaw: if r == 0 { core::f64::consts::PI } else { 0.0 },
        secondary_inward_yaw: if r == 0 { 0.0 } else { core::f64::consts::PI },
        secondary_has_door: if r == 0 { doors.south } else { doors.north },
    };

    let mut surfaces = Vec::new();
    let keep_out = build_corridor_keep_out(bb, ctr, &doors);
    push_corridor_traffic_paths(&keep_out, all_traffic);

    place_room_furniture(
        b,
        fixtures,
        room_use,
        &ctx,
        &mut surfaces,
        lod_nodes,
        scanned_slots,
    );
    register_wall_art_surfaces(
        &mut surfaces,
        room_use,
        r,
        ctr,
        &doors,
        sz_north,
        sz_south,
        sx_west,
        sx_east,
    );

    let dressing = dress_room(&RoomDressingSpec {
        room_use,
        density: 0.78,
        seed: room_seed,
        surfaces,
        keep_out,
        allow_scanned: true,
        lit_candles: false,
    });
    instantiate_dressing_items(b, fixtures, here, &dressing.items, lod_nodes, scanned_slots);
    place_ceiling_pendant(b, fixtures, pendant_spectrum, here, ctr);
}

/// Adds the eleven doorway portals, leaves and map markers in canonical order
/// (along each row, then across the cross doors).
#[inline(never)]
pub(crate) fn build_house_doors(b: &mut Builder, leaf_mat: &Material) -> Vec<Door> {
    let mut doors = Vec::new();
    let mut add_door =
        |b: &mut Builder, a: CellId, bb: CellId, poly: Vec<Vec3>, lo: Vec3, hi: Vec3| {
            let portal = b.level.add_portal(a, bb, poly);
            let leaf = b.bevel_slab(lo, hi, leaf_mat, &[a, bb]);
            b.s.node_mut(leaf).visible = false;
            let marker = b.slab(
                lo - Vec3::new(0.06, 0.0, 0.06),
                Vec3::new(hi.x + 0.06, 0.05, hi.z + 0.06),
                &Material::unlit([1.0, 0.85, 0.2]),
                &[],
            );
            b.s.node_mut(marker).visible = false;
            doors.push(Door {
                portal,
                leaf,
                marker,
            });
        };

    for r in 0..ROWS {
        for c in 0..COLUMNS - 1 {
            let x = (c + 1) as f64 * ROOM;
            let z = room_centre(c, r).z;
            let (z0, z1) = (z - DOOR_WIDTH * 0.5, z + DOOR_WIDTH * 0.5);
            let poly = vec![
                Vec3::new(x, 0.0, z0),
                Vec3::new(x, 0.0, z1),
                Vec3::new(x, DOOR_HEIGHT, z1),
                Vec3::new(x, DOOR_HEIGHT, z0),
            ];
            let h = WALL * 0.3;
            add_door(
                b,
                room(c, r),
                room(c + 1, r),
                poly,
                Vec3::new(x - h, 0.0, z0),
                Vec3::new(x + h, DOOR_HEIGHT, z1),
            );
        }
    }
    for c in CROSS_DOORS {
        let z = -ROOM;
        let x = room_centre(c, 0).x;
        let (x0, x1) = (x - DOOR_WIDTH * 0.5, x + DOOR_WIDTH * 0.5);
        let poly = vec![
            Vec3::new(x0, 0.0, z),
            Vec3::new(x1, 0.0, z),
            Vec3::new(x1, DOOR_HEIGHT, z),
            Vec3::new(x0, DOOR_HEIGHT, z),
        ];
        let h = WALL * 0.3;
        add_door(
            b,
            room(c, 0),
            room(c, 1),
            poly,
            Vec3::new(x0, 0.0, z - h),
            Vec3::new(x1, DOOR_HEIGHT, z + h),
        );
    }
    doors
}
