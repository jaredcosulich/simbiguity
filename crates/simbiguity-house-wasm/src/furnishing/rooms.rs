//! Room-use-specific furniture placement helpers for [`crate::furnishing`].

use std::vec::Vec;

use simbiguity_geometry::Transform;
use simbiguity_math::{Mat4, Quat, Vec3};
use simbiguity_props::dimensions::{CHEST_DEPTH, CHEST_HEIGHT, CHEST_WIDTH, TABLE_HEIGHT};
use simbiguity_props::dress::{PlacementSurface, RoomUse};
use simbiguity_props::Imperfection;
use simbiguity_render::{CellId, NodeId};

use crate::furnishing::fixtures::{
    RoomFixtures, P_BED, P_CHAIR_0, P_CHEST, P_COFFEE_TABLE, P_CONSOLE_TABLE, P_EASEL, P_RUG,
    P_RUNNER_RUG, P_SHELF, P_SOFA, P_TABLE, SHELF_D, SHELF_H, SHELF_W,
};
use crate::house_scene::{Builder, ScannedSlot};

/// Orientation and wall-inset coordinates for furnishing one room cell.
pub(crate) struct RoomLayoutCtx {
    pub(crate) here: CellId,
    pub(crate) ctr: Vec3,
    pub(crate) room_seed: u64,
    pub(crate) primary_sign: f64,
    pub(crate) wall_z_primary: f64,
    pub(crate) wall_z_secondary: f64,
    pub(crate) primary_inward_yaw: f64,
    pub(crate) secondary_inward_yaw: f64,
    pub(crate) secondary_has_door: bool,
}

#[inline(never)]
fn yaw_tf(position: Vec3, yaw: f64) -> Mat4 {
    Transform {
        position,
        rotation: Quat::from_axis_angle(Vec3::Y, yaw),
        ..Transform::IDENTITY
    }
    .to_mat4()
}

/// Pushes the four interior shelf tiers and crown top of a bookcase placed at
/// `base` with orientation `yaw` (front opening along local `+Z`).
#[inline(never)]
fn push_shelf_surfaces(surfaces: &mut Vec<PlacementSurface>, base: Vec3, yaw: f64) {
    let usable_bottom = 0.085;
    let span = (SHELF_H - 0.042 - 0.026) - usable_bottom;
    for level in 0..4 {
        let shelf_top = if level == 0 {
            usable_bottom
        } else {
            usable_bottom + span * (level as f64) / 5.0 + 0.013
        };
        surfaces.push(PlacementSurface::shelf_tier(
            Vec3::new(base.x, shelf_top, base.z),
            SHELF_W - 0.07,
            SHELF_D - 0.05,
            yaw,
        ));
    }
    surfaces.push(PlacementSurface::mantel(
        Vec3::new(base.x, SHELF_H, base.z),
        SHELF_W - 0.06,
        SHELF_D - 0.04,
        yaw,
    ));
}

/// Mutable placement sink passed through every per-room furnishing helper.
struct RoomSink<'a> {
    b: &'a mut Builder,
    fixtures: &'a RoomFixtures,
    surfaces: &'a mut Vec<PlacementSurface>,
    lod_nodes: &'a mut Vec<NodeId>,
    scanned_slots: &'a mut Vec<ScannedSlot>,
}

impl<'a> RoomSink<'a> {
    #[inline(never)]
    fn place_chair(
        &mut self,
        ctx: &RoomLayoutCtx,
        pos: Vec3,
        yaw: f64,
        chair_i: usize,
        use_scanned: bool,
    ) {
        let chair_seed = ctx.room_seed.wrapping_add(17 + chair_i as u64 * 13);
        let imp = Imperfection::from_seed(chair_seed, 0.14, 0.02, 0.0);
        let tf = yaw_tf(
            pos + Vec3::new(imp.offset_xz[0], 0.0, imp.offset_xz[1]),
            yaw + imp.yaw,
        );
        let variant = P_CHAIR_0 + (ctx.here.0 + chair_i) % 3;
        let nodes = self
            .fixtures
            .place(variant, self.b, &tf, ctx.here, self.lod_nodes);
        if use_scanned {
            self.scanned_slots.push(ScannedSlot {
                id: "scanned_chair",
                room: ctx.here,
                transform: tf,
                fallback_nodes: nodes,
                seed: chair_seed,
            });
        }
    }

    #[inline(never)]
    fn place_table_with_rug(&mut self, ctx: &RoomLayoutCtx, pos: Vec3) {
        self.fixtures
            .place_pos_yaw(P_RUG, self.b, pos, 0.0, ctx.here, self.lod_nodes);
        self.fixtures
            .place_pos_yaw(P_TABLE, self.b, pos, 0.0, ctx.here, self.lod_nodes);
        self.surfaces.push(PlacementSurface::table_top(
            pos + Vec3::new(0.0, TABLE_HEIGHT, 0.0),
            1.20,
            0.70,
            0.0,
        ));
    }

    #[inline(never)]
    fn place_shelf(&mut self, ctx: &RoomLayoutCtx, x: f64) {
        let shelf_pos = Vec3::new(
            x,
            0.0,
            ctx.wall_z_primary - ctx.primary_sign * (SHELF_D * 0.5 + 0.02),
        );
        self.fixtures.place_pos_yaw(
            P_SHELF,
            self.b,
            shelf_pos,
            ctx.primary_inward_yaw,
            ctx.here,
            self.lod_nodes,
        );
        push_shelf_surfaces(self.surfaces, shelf_pos, ctx.primary_inward_yaw);
    }

    #[inline(never)]
    fn place_chest(&mut self, ctx: &RoomLayoutCtx, x: f64, z: f64, yaw: f64) {
        let chest_pos = Vec3::new(x, 0.0, z);
        self.fixtures
            .place_pos_yaw(P_CHEST, self.b, chest_pos, yaw, ctx.here, self.lod_nodes);
        self.surfaces.push(PlacementSurface::mantel(
            chest_pos + Vec3::new(0.0, CHEST_HEIGHT, 0.0),
            CHEST_WIDTH - 0.04,
            CHEST_DEPTH - 0.06,
            yaw,
        ));
    }

    #[inline(never)]
    fn place_console(&mut self, ctx: &RoomLayoutCtx, x: f64, z: f64, yaw: f64) -> Vec3 {
        let console_pos = Vec3::new(x, 0.0, z);
        self.fixtures.place_pos_yaw(
            P_CONSOLE_TABLE,
            self.b,
            console_pos,
            yaw,
            ctx.here,
            self.lod_nodes,
        );
        self.surfaces.push(PlacementSurface::table_top(
            console_pos + Vec3::new(0.0, TABLE_HEIGHT, 0.0),
            1.08,
            0.38,
            yaw,
        ));
        console_pos
    }
}

/// Places room-use-specific major furniture and registers supporting clutter
/// surfaces for [`simbiguity_props::dress::dress_room`].
#[inline(never)]
pub(crate) fn place_room_furniture(
    b: &mut Builder,
    fixtures: &RoomFixtures,
    room_use: RoomUse,
    ctx: &RoomLayoutCtx,
    surfaces: &mut Vec<PlacementSurface>,
    lod_nodes: &mut Vec<NodeId>,
    scanned_slots: &mut Vec<ScannedSlot>,
) {
    let mut sink = RoomSink {
        b,
        fixtures,
        surfaces,
        lod_nodes,
        scanned_slots,
    };
    match room_use {
        RoomUse::Study => furnish_study(&mut sink, ctx),
        RoomUse::Dining => furnish_dining(&mut sink, ctx),
        RoomUse::Parlour => furnish_parlour(&mut sink, ctx),
        RoomUse::Library => furnish_library(&mut sink, ctx),
        RoomUse::Studio => furnish_studio(&mut sink, ctx),
        RoomUse::Bedroom => furnish_bedroom(&mut sink, ctx),
        RoomUse::Hallway => furnish_hallway(&mut sink, ctx),
    }
}

fn furnish_study(s: &mut RoomSink<'_>, ctx: &RoomLayoutCtx) {
    let tbl_pos = Vec3::new(ctx.ctr.x + 0.58, 0.0, ctx.ctr.z + ctx.primary_sign * 0.90);
    s.place_table_with_rug(ctx, tbl_pos);
    s.place_chair(
        ctx,
        tbl_pos + Vec3::new(-0.88, 0.0, 0.0),
        core::f64::consts::FRAC_PI_2,
        0,
        false,
    );
    s.place_chair(
        ctx,
        tbl_pos + Vec3::new(0.88, 0.0, 0.0),
        -core::f64::consts::FRAC_PI_2,
        1,
        true,
    );
    s.place_shelf(ctx, ctx.ctr.x - 1.28);
    let cz = ctx.wall_z_secondary + ctx.primary_sign * (CHEST_DEPTH * 0.5 + 0.02);
    s.place_chest(ctx, ctx.ctr.x + 1.24, cz, ctx.secondary_inward_yaw);
}

fn furnish_dining(s: &mut RoomSink<'_>, ctx: &RoomLayoutCtx) {
    let tbl_pos = Vec3::new(ctx.ctr.x + 0.55, 0.0, ctx.ctr.z + ctx.primary_sign * 0.90);
    s.place_table_with_rug(ctx, tbl_pos);
    s.place_chair(
        ctx,
        tbl_pos + Vec3::new(-0.88, 0.0, 0.0),
        core::f64::consts::FRAC_PI_2,
        0,
        true,
    );
    s.place_chair(
        ctx,
        tbl_pos + Vec3::new(0.88, 0.0, 0.0),
        -core::f64::consts::FRAC_PI_2,
        1,
        true,
    );
    let chest_x = if ctx.secondary_has_door {
        ctx.ctr.x - 1.18
    } else {
        ctx.ctr.x + 0.80
    };
    let cz = ctx.wall_z_secondary + ctx.primary_sign * (CHEST_DEPTH * 0.5 + 0.02);
    s.place_chest(ctx, chest_x, cz, ctx.secondary_inward_yaw);
    let console_x = if ctx.secondary_has_door {
        ctx.ctr.x + 1.16
    } else {
        ctx.ctr.x - 0.85
    };
    s.place_console(
        ctx,
        console_x,
        ctx.wall_z_secondary + ctx.primary_sign * 0.24,
        ctx.secondary_inward_yaw,
    );
}

fn furnish_parlour(s: &mut RoomSink<'_>, ctx: &RoomLayoutCtx) {
    let sofa_pos = Vec3::new(
        ctx.ctr.x + 0.55,
        0.0,
        ctx.wall_z_primary - ctx.primary_sign * 0.42,
    );
    s.fixtures.place_pos_yaw(
        P_SOFA,
        s.b,
        sofa_pos,
        ctx.primary_inward_yaw,
        ctx.here,
        s.lod_nodes,
    );

    let coffee_pos = Vec3::new(ctx.ctr.x + 0.55, 0.0, ctx.ctr.z + ctx.primary_sign * 0.86);
    s.fixtures
        .place_pos_yaw(P_RUG, s.b, coffee_pos, 0.0, ctx.here, s.lod_nodes);
    s.fixtures
        .place_pos_yaw(P_COFFEE_TABLE, s.b, coffee_pos, 0.0, ctx.here, s.lod_nodes);
    s.surfaces.push(PlacementSurface::table_top(
        coffee_pos + Vec3::new(0.0, 0.45, 0.0),
        0.86,
        0.52,
        0.0,
    ));
    s.place_chair(
        ctx,
        coffee_pos + Vec3::new(-0.88, 0.0, 0.10 * ctx.primary_sign),
        core::f64::consts::FRAC_PI_2 - 0.28 * ctx.primary_sign,
        0,
        true,
    );
    s.place_shelf(ctx, ctx.ctr.x - 1.18);
    let cz = ctx.wall_z_secondary + ctx.primary_sign * (CHEST_DEPTH * 0.5 + 0.02);
    s.place_chest(ctx, ctx.ctr.x + 1.18, cz, ctx.secondary_inward_yaw);
}

fn furnish_library(s: &mut RoomSink<'_>, ctx: &RoomLayoutCtx) {
    for sx in [-1.08, 1.08] {
        s.place_shelf(ctx, ctx.ctr.x + sx);
    }
    let tbl_pos = Vec3::new(
        ctx.ctr.x + if ctx.secondary_has_door { 1.15 } else { 0.0 },
        0.0,
        ctx.ctr.z - ctx.primary_sign * 1.10,
    );
    s.place_table_with_rug(ctx, tbl_pos);
    s.place_chair(
        ctx,
        tbl_pos + Vec3::new(-0.88, 0.0, 0.0),
        core::f64::consts::FRAC_PI_2,
        0,
        true,
    );
    if !ctx.secondary_has_door {
        s.place_chair(
            ctx,
            tbl_pos + Vec3::new(0.88, 0.0, 0.0),
            -core::f64::consts::FRAC_PI_2,
            1,
            false,
        );
    }
}

fn furnish_studio(s: &mut RoomSink<'_>, ctx: &RoomLayoutCtx) {
    let easel_pos = Vec3::new(
        ctx.ctr.x + 1.12,
        0.0,
        ctx.wall_z_secondary + ctx.primary_sign * 0.56,
    );
    s.fixtures.place_pos_yaw(
        P_EASEL,
        s.b,
        easel_pos,
        ctx.secondary_inward_yaw - 0.55 * ctx.primary_sign,
        ctx.here,
        s.lod_nodes,
    );

    let tbl_pos = Vec3::new(ctx.ctr.x + 0.45, 0.0, ctx.ctr.z + ctx.primary_sign * 1.10);
    s.place_table_with_rug(ctx, tbl_pos);
    s.place_chair(
        ctx,
        tbl_pos + Vec3::new(-0.88, 0.0, 0.0),
        core::f64::consts::FRAC_PI_2,
        0,
        true,
    );
    s.place_shelf(ctx, ctx.ctr.x - 1.18);
    let cz = ctx.wall_z_secondary + ctx.primary_sign * (CHEST_DEPTH * 0.5 + 0.02);
    s.place_chest(ctx, ctx.ctr.x - 1.18, cz, ctx.secondary_inward_yaw);
}

fn furnish_bedroom(s: &mut RoomSink<'_>, ctx: &RoomLayoutCtx) {
    let bed_pos = Vec3::new(
        ctx.ctr.x - 0.55,
        0.0,
        ctx.wall_z_primary - ctx.primary_sign * 0.72,
    );
    s.fixtures.place_pos_yaw(
        P_BED,
        s.b,
        bed_pos,
        core::f64::consts::FRAC_PI_2,
        ctx.here,
        s.lod_nodes,
    );
    s.fixtures.place_pos_yaw(
        P_RUG,
        s.b,
        Vec3::new(ctx.ctr.x + 0.55, 0.0, ctx.ctr.z + ctx.primary_sign * 0.90),
        0.0,
        ctx.here,
        s.lod_nodes,
    );
    let cz = ctx.wall_z_primary - ctx.primary_sign * (CHEST_DEPTH * 0.5 + 0.02);
    s.place_chest(ctx, ctx.ctr.x + 1.18, cz, ctx.primary_inward_yaw);
    let console_pos = s.place_console(
        ctx,
        ctx.ctr.x + 1.15,
        ctx.wall_z_secondary + ctx.primary_sign * 0.24,
        ctx.secondary_inward_yaw,
    );
    s.place_chair(
        ctx,
        console_pos + Vec3::new(0.0, 0.0, ctx.primary_sign * 0.52),
        ctx.primary_inward_yaw,
        0,
        true,
    );
}

fn furnish_hallway(s: &mut RoomSink<'_>, ctx: &RoomLayoutCtx) {
    s.fixtures
        .place_pos_yaw(P_RUNNER_RUG, s.b, ctx.ctr, 0.0, ctx.here, s.lod_nodes);
    s.place_console(
        ctx,
        ctx.ctr.x,
        ctx.wall_z_primary - ctx.primary_sign * 0.24,
        ctx.primary_inward_yaw,
    );
    let chest_x = if ctx.secondary_has_door {
        ctx.ctr.x + 1.18
    } else {
        ctx.ctr.x
    };
    let cz = ctx.wall_z_secondary + ctx.primary_sign * (CHEST_DEPTH * 0.5 + 0.02);
    s.place_chest(ctx, chest_x, cz, ctx.secondary_inward_yaw);
    s.place_chair(
        ctx,
        Vec3::new(
            ctx.ctr.x - 1.25,
            0.0,
            ctx.wall_z_primary - ctx.primary_sign * 0.42,
        ),
        ctx.primary_inward_yaw + 0.22 * ctx.primary_sign,
        0,
        true,
    );
}
