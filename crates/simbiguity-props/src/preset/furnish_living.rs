//! Furnishing layouts for domestic living-space room archetypes:
//! [`RoomKind::Study`](super::RoomKind::Study),
//! [`RoomKind::Bedroom`](super::RoomKind::Bedroom),
//! [`RoomKind::SittingRoom`](super::RoomKind::SittingRoom), and
//! [`RoomKind::StairwellHall`](super::RoomKind::StairwellHall).

use alloc::vec::Vec;

use simbiguity_math::Vec3;

#[cfg(feature = "rooms-render")]
use crate::clutter;
#[cfg(feature = "rooms-render")]
use crate::dimensions::CHEST_HEIGHT;
#[cfg(feature = "rooms-physics")]
use crate::dimensions::TABLE_HEIGHT;
use crate::dress::PlacementSurface;
#[cfg(feature = "rooms-physics")]
use crate::{fixtures, Imperfection};
use crate::{furniture, Prop};

use super::util::{add_frame, add_prop, add_radiator, add_rug, add_shelf_tiers, add_table_top};
use super::RoomPreset;

fn room_extents(preset: &RoomPreset) -> (f64, f64, f64, f64) {
    let (hx, hz) = (preset.size.x * 0.5, preset.size.z * 0.5);
    (
        preset.offset.x - hx,
        preset.offset.x + hx,
        preset.offset.z - hz,
        preset.offset.y,
    )
}

#[cfg(feature = "rooms-physics")]
#[inline(never)]
pub(super) fn furnish_study(
    preset: &RoomPreset,
    out: &mut Prop,
    surfaces: &mut Vec<PlacementSurface>,
) -> usize {
    let (min_x, max_x, min_z, y0) = room_extents(preset);
    let s = preset.seed;
    let mut count = add_shelf_tiers(
        preset,
        out,
        surfaces,
        [1.16, 0.32, 2.04],
        Vec3::new(max_x - 0.78, y0, min_z + 0.20),
        0.0,
        4,
        0.48,
        s + 31,
    );
    let imp = Imperfection::from_seed(s + 37, 0.14, 0.03, 0.0);
    count += usize::from(add_prop(
        preset,
        out,
        furniture::chair(s + 39),
        Vec3::new(
            min_x + 0.62 + imp.offset_xz[0],
            y0,
            min_z + 0.72 + imp.offset_xz[1],
        ),
        0.55 + imp.yaw,
    ));
    count += add_radiator(
        preset,
        out,
        8,
        0.64,
        Vec3::new(max_x - 0.10, y0, preset.offset.z - 0.65),
        -core::f64::consts::FRAC_PI_2,
        s + 41,
    );
    count += add_rug(preset, out, 2.4, 1.5, Vec3::new(0.0, y0, 0.05), s + 43);
    for (w, h, x, seed_off) in [(0.76, 0.54, -0.35, 45), (0.62, 0.48, 0.55, 47)] {
        count += add_frame(
            preset,
            out,
            w,
            h,
            Vec3::new(x, y0 + 1.72, min_z + 0.02),
            s + seed_off,
        );
    }
    count
}

#[cfg(feature = "rooms-render")]
#[inline(never)]
pub(super) fn furnish_bedroom(
    preset: &RoomPreset,
    out: &mut Prop,
    surfaces: &mut Vec<PlacementSurface>,
) -> usize {
    let (min_x, max_x, min_z, y0) = room_extents(preset);
    let s = preset.seed;
    let mut count = 0usize;
    let cx = min_x + 0.72;
    let cz = min_z + 0.32;
    if let Ok(chest) = furniture::chest_of_drawers(s + 131) {
        if add_prop(preset, out, chest.to_prop(), Vec3::new(cx, y0, cz), 0.0) {
            count += 1;
            surfaces.push(PlacementSurface::mantel(
                Vec3::new(cx, y0 + CHEST_HEIGHT, cz),
                0.80,
                0.36,
                0.0,
            ));
        }
    }
    let mut ch = furniture::chair(s + 137);
    for part in &mut ch.parts {
        if part.material == "linen" {
            part.material = "velvet";
            part.tint = [0.429, 0.037, 0.045];
        }
    }
    count += usize::from(add_prop(
        preset,
        out,
        ch,
        Vec3::new(max_x - 0.88, y0, min_z + 0.92),
        -0.45,
    ));
    if let Ok(bd) = furniture::bed(1.35, 1.90, s + 139) {
        count += usize::from(add_prop(
            preset,
            out,
            bd,
            Vec3::new(max_x - 1.00, y0, preset.offset.z + 0.85),
            -core::f64::consts::FRAC_PI_2,
        ));
    }
    if let Ok(mut rug) = clutter::rug(1.70, 1.15, s + 141) {
        for part in &mut rug.parts {
            part.tint = [0.040, 0.047, 0.305];
        }
        count += usize::from(add_prop(preset, out, rug, Vec3::new(0.0, y0, -0.42), 0.0));
    }
    count += add_radiator(
        preset,
        out,
        8,
        0.62,
        Vec3::new(max_x - 0.10, y0, preset.offset.z - 0.35),
        -core::f64::consts::FRAC_PI_2,
        s + 143,
    );
    for (w, h, px, py, seed_off) in [
        (0.62, 0.48, max_x - 0.72, 1.56, 149),
        (0.56, 0.44, min_x + 0.72, 1.62, 151),
    ] {
        count += add_frame(
            preset,
            out,
            w,
            h,
            Vec3::new(px, y0 + py, min_z + 0.02),
            s + seed_off,
        );
    }
    count
}

#[cfg(feature = "rooms-render")]
#[inline(never)]
pub(super) fn furnish_sitting_room(
    preset: &RoomPreset,
    out: &mut Prop,
    surfaces: &mut Vec<PlacementSurface>,
) -> usize {
    let (min_x, max_x, min_z, y0) = room_extents(preset);
    let s = preset.seed;
    let mut count = add_rug(preset, out, 1.85, 1.35, Vec3::new(0.35, y0, -0.35), s + 161);
    if let Ok(sofa) = furniture::sofa_frame(1.42, 0.72, s + 163) {
        count += usize::from(add_prop(
            preset,
            out,
            sofa,
            Vec3::new(0.25, y0, min_z + 0.44),
            0.0,
        ));
    }
    count += add_table_top(
        preset,
        out,
        surfaces,
        [0.86, 0.48, 0.46],
        Vec3::new(0.38, y0, -0.58),
        0.0,
        s + 167,
    );
    count += add_shelf_tiers(
        preset,
        out,
        surfaces,
        [1.06, 0.30, 1.88],
        Vec3::new(min_x + 0.75, y0, min_z + 0.20),
        0.0,
        3,
        0.44,
        s + 173,
    );
    count += add_radiator(
        preset,
        out,
        6,
        0.58,
        Vec3::new(max_x - 0.10, y0, 0.32),
        -core::f64::consts::FRAC_PI_2,
        s + 179,
    );
    count += add_frame(
        preset,
        out,
        0.74,
        0.52,
        Vec3::new(0.45, y0 + 1.62, min_z + 0.02),
        s + 181,
    );
    count
}

#[cfg(feature = "rooms-physics")]
#[inline(never)]
pub(super) fn furnish_stairwell_hall(
    preset: &RoomPreset,
    out: &mut Prop,
    surfaces: &mut Vec<PlacementSurface>,
) -> usize {
    let (min_x, max_x, min_z, y0) = room_extents(preset);
    let s = preset.seed;
    let tx = min_x + 0.55;
    let tz = min_z + 0.65;
    let mut count = add_table_top(
        preset,
        out,
        surfaces,
        [1.08, 0.52, TABLE_HEIGHT],
        Vec3::new(tx, y0, tz),
        core::f64::consts::FRAC_PI_2,
        s + 191,
    );
    count += usize::from(add_prop(
        preset,
        out,
        fixtures::desk_lamp(false, s + 193),
        Vec3::new(tx, y0 + TABLE_HEIGHT, tz - 0.25),
        0.4,
    ));
    count += usize::from(add_prop(
        preset,
        out,
        furniture::chair(s + 197),
        Vec3::new(min_x + 0.62, y0, min_z + 1.75),
        core::f64::consts::FRAC_PI_2 + 0.18,
    ));
    count += add_radiator(
        preset,
        out,
        8,
        0.66,
        Vec3::new(max_x - 0.10, y0, min_z + 1.55),
        -core::f64::consts::FRAC_PI_2,
        s + 199,
    );
    for (i, (px, py)) in [(0.35, 1.85), (1.35, 2.25), (2.35, 2.65)]
        .into_iter()
        .enumerate()
    {
        count += add_frame(
            preset,
            out,
            0.62,
            0.48,
            Vec3::new(px, y0 + py, min_z + 0.02),
            s + 211 + i as u64 * 11,
        );
    }
    count += add_rug(preset, out, 2.6, 1.15, Vec3::new(0.6, y0, 2.55), s + 223);
    count
}
