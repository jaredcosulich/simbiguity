//! Furnishing layouts for utility and open-courtyard room archetypes:
//! [`RoomKind::Workshop`](super::RoomKind::Workshop),
//! [`RoomKind::Playroom`](super::RoomKind::Playroom),
//! [`RoomKind::Kitchen`](super::RoomKind::Kitchen), and
//! [`RoomKind::Courtyard`](super::RoomKind::Courtyard).

use alloc::vec::Vec;

use simbiguity_math::Vec3;

use crate::dimensions::TABLE_HEIGHT;
use crate::dress::PlacementSurface;
#[cfg(feature = "rooms-walk")]
use crate::room::{DoorSpec, WindowSpec};
#[cfg(feature = "rooms-walk")]
use crate::{clutter, fixtures, mouldings, room, Imperfection};
use crate::{furniture, Prop};

use super::util::add_prop;
#[cfg(feature = "rooms-physics")]
use super::util::{add_frame, add_radiator, add_rug, add_shelf_tiers, add_table_top};
use super::RoomPreset;

#[cfg(feature = "rooms-physics")]
#[inline(never)]
pub(super) fn furnish_workshop(
    preset: &RoomPreset,
    out: &mut Prop,
    surfaces: &mut Vec<PlacementSurface>,
) -> usize {
    let (hx, hz) = (preset.size.x * 0.5, preset.size.z * 0.5);
    let (min_x, max_x, min_z, y0) = (
        preset.offset.x - hx,
        preset.offset.x + hx,
        preset.offset.z - hz,
        preset.offset.y,
    );
    let s = preset.seed;
    let mut count = add_shelf_tiers(
        preset,
        out,
        surfaces,
        [1.20, 0.34, 2.04],
        Vec3::new(min_x + 0.22, y0, min_z + 1.15),
        core::f64::consts::FRAC_PI_2,
        3,
        0.48,
        s + 51,
    );
    count += add_table_top(
        preset,
        out,
        surfaces,
        [1.15, 0.68, TABLE_HEIGHT],
        Vec3::new(max_x - 0.65, y0, min_z + 0.85),
        -core::f64::consts::FRAC_PI_2,
        s + 53,
    );
    count += usize::from(add_prop(
        preset,
        out,
        furniture::chair(s + 59),
        Vec3::new(max_x - 1.15, y0, min_z + 0.85),
        core::f64::consts::FRAC_PI_2 - 0.18,
    ));
    count += add_radiator(
        preset,
        out,
        8,
        0.64,
        Vec3::new(max_x - 0.10, y0, preset.offset.z + 0.35),
        -core::f64::consts::FRAC_PI_2,
        s + 61,
    );
    for (px, seed_off) in [(min_x + 0.95, 67), (max_x - 0.95, 71)] {
        count += add_frame(
            preset,
            out,
            0.72,
            0.52,
            Vec3::new(px, y0 + 1.72, min_z + 0.02),
            s + seed_off,
        );
    }
    count
}

#[cfg(feature = "rooms-physics")]
#[inline(never)]
pub(super) fn furnish_playroom(
    preset: &RoomPreset,
    out: &mut Prop,
    surfaces: &mut Vec<PlacementSurface>,
) -> usize {
    let (hx, hz) = (preset.size.x * 0.5, preset.size.z * 0.5);
    let (min_x, max_x, min_z, y0) = (
        preset.offset.x - hx,
        preset.offset.x + hx,
        preset.offset.z - hz,
        preset.offset.y,
    );
    let s = preset.seed;
    let mut count = add_shelf_tiers(
        preset,
        out,
        surfaces,
        [1.18, 0.32, 1.85],
        Vec3::new(min_x + 1.15, y0, min_z + 0.20),
        0.0,
        3,
        0.44,
        s + 81,
    );
    let tx = max_x - 0.95;
    let tz = min_z + 0.55;
    count += add_table_top(
        preset,
        out,
        surfaces,
        [1.10, 0.64, TABLE_HEIGHT],
        Vec3::new(tx, y0, tz),
        0.0,
        s + 83,
    );
    count += usize::from(add_prop(
        preset,
        out,
        furniture::chair(s + 89),
        Vec3::new(tx - 0.15, y0, tz + 0.52),
        core::f64::consts::PI - 0.22,
    ));
    count += add_radiator(
        preset,
        out,
        8,
        0.64,
        Vec3::new(min_x + 0.10, y0, preset.offset.z - 0.45),
        core::f64::consts::FRAC_PI_2,
        s + 91,
    );
    count += add_frame(
        preset,
        out,
        0.76,
        0.54,
        Vec3::new(0.15, y0 + 1.70, min_z + 0.02),
        s + 97,
    );
    count += add_rug(preset, out, 1.9, 1.4, Vec3::new(0.0, y0, -1.55), s + 99);
    count
}

#[cfg(feature = "rooms-physics")]
#[inline(never)]
pub(super) fn furnish_kitchen(
    preset: &RoomPreset,
    out: &mut Prop,
    surfaces: &mut Vec<PlacementSurface>,
) -> usize {
    let (hx, hz) = (preset.size.x * 0.5, preset.size.z * 0.5);
    let (min_x, max_x, min_z, y0) = (
        preset.offset.x - hx,
        preset.offset.x + hx,
        preset.offset.z - hz,
        preset.offset.y,
    );
    let s = preset.seed;
    let mut count = add_shelf_tiers(
        preset,
        out,
        surfaces,
        [1.10, 0.30, 1.72],
        Vec3::new(min_x + 0.58, y0, min_z + 0.18),
        0.0,
        3,
        0.42,
        s + 101,
    );
    let tx = max_x - 1.00;
    let tz = min_z + 0.55;
    count += add_table_top(
        preset,
        out,
        surfaces,
        [1.22, 0.68, TABLE_HEIGHT],
        Vec3::new(tx, y0, tz),
        0.0,
        s + 103,
    );
    count += usize::from(add_prop(
        preset,
        out,
        furniture::chair(s + 107),
        Vec3::new(tx + 0.10, y0, tz + 0.55),
        core::f64::consts::PI + 0.16,
    ));
    count += add_radiator(
        preset,
        out,
        8,
        0.64,
        Vec3::new(min_x + 0.10, y0, preset.offset.z - 0.45),
        core::f64::consts::FRAC_PI_2,
        s + 109,
    );
    count += add_frame(
        preset,
        out,
        0.70,
        0.52,
        Vec3::new(0.20, y0 + 1.72, min_z + 0.02),
        s + 113,
    );
    count
}

#[cfg(feature = "rooms-walk")]
#[inline(never)]
pub(super) fn furnish_courtyard(
    preset: &RoomPreset,
    out: &mut Prop,
    surfaces: &mut Vec<PlacementSurface>,
) -> usize {
    let (hx, hz) = (preset.size.x * 0.5, preset.size.z * 0.5);
    let y0 = preset.offset.y;
    let s = preset.seed;
    let mut count = 0usize;
    let h = (hx.min(hz) - 0.105).max(1.0);
    let runs = [
        [Vec3::new(h, y0, -h), Vec3::new(-h, y0, -h)],
        [Vec3::new(-h, y0, -h), Vec3::new(-h, y0, h)],
        [Vec3::new(-h, y0, h), Vec3::new(h, y0, h)],
        [Vec3::new(h, y0, h), Vec3::new(h, y0, -h)],
    ];
    for (idx, run) in runs.iter().enumerate() {
        if let Ok(sk) = mouldings::skirting(run, preset.palette.trim, s + 301 + idx as u64) {
            if add_prop(preset, out, sk, Vec3::ZERO, 0.0) {
                count += 1;
            }
        }
        let top_run = [
            run[0] + Vec3::Y * preset.size.y,
            run[1] + Vec3::Y * preset.size.y,
        ];
        if let Ok(co) = mouldings::cornice(&top_run, preset.palette.trim, s + 321 + idx as u64) {
            if add_prop(preset, out, co, Vec3::ZERO, 0.0) {
                count += 1;
            }
        }
    }
    if let Ok(d) = room::door(DoorSpec::default(), s + 331) {
        if add_prop(preset, out, d, Vec3::new(2.8, y0, -h + 0.02), 0.0) {
            count += 1;
        }
    }
    let win_spec = WindowSpec {
        width: 1.45,
        height: 1.50,
        depth: 0.16,
        panes_x: 2,
        panes_y: 2,
        glazed: false,
        shutters: true,
    };
    for (idx, (pos, yaw)) in [
        (Vec3::new(-1.8, y0 + 1.65, -h + 0.02), 0.0),
        (Vec3::new(5.5, y0 + 1.65, -h + 0.02), 0.0),
        (
            Vec3::new(-h + 0.02, y0 + 1.65, 3.6),
            core::f64::consts::FRAC_PI_2,
        ),
        (
            Vec3::new(h - 0.02, y0 + 1.65, 4.6),
            -core::f64::consts::FRAC_PI_2,
        ),
    ]
    .into_iter()
    .enumerate()
    {
        if let Ok(w) = room::window(win_spec, s + 340 + idx as u64 * 7) {
            if add_prop(preset, out, w, pos, yaw) {
                count += 1;
            }
        }
    }
    let table_pos = Vec3::new(-5.8, y0, 5.6);
    if let Ok(rug) = clutter::rug(2.4, 1.8, s + 361) {
        if add_prop(preset, out, rug, table_pos, 0.0) {
            count += 1;
        }
    }
    if let Ok(tbl) = furniture::table(1.35, 0.72, TABLE_HEIGHT, s + 363) {
        if add_prop(preset, out, tbl, table_pos, 0.0) {
            count += 1;
            surfaces.push(PlacementSurface::table_top(
                table_pos + Vec3::Y * TABLE_HEIGHT,
                1.25,
                0.62,
                0.0,
            ));
        }
    }
    for (idx, (dx, yaw)) in [(-0.35, 0.15), (0.35, -0.20)].into_iter().enumerate() {
        let cs = s + 370 + idx as u64 * 17;
        let imp = Imperfection::from_seed(cs, 0.12, 0.02, 0.0);
        if add_prop(
            preset,
            out,
            furniture::chair(cs),
            table_pos + Vec3::new(dx + imp.offset_xz[0], 0.0, -0.68 + imp.offset_xz[1]),
            yaw + imp.yaw,
        ) {
            count += 1;
        }
    }
    if let Ok(sh) = furniture::shelf(1.20, 0.32, 2.04, 4, true, s + 381) {
        let sh_pos = Vec3::new(-h + 0.22, y0, 5.6);
        if add_prop(preset, out, sh, sh_pos, core::f64::consts::FRAC_PI_2) {
            count += 1;
            for tier in 0..3 {
                surfaces.push(PlacementSurface::shelf_tier(
                    sh_pos + Vec3::new(0.02, 0.12 + tier as f64 * 0.48, 0.0),
                    1.06,
                    0.26,
                    core::f64::consts::FRAC_PI_2,
                ));
            }
        }
    }
    if let Ok(rad) = fixtures::radiator(8, 0.66, s + 391) {
        if add_prop(
            preset,
            out,
            rad,
            Vec3::new(-5.8, y0, h - 0.12),
            core::f64::consts::PI,
        ) {
            count += 1;
        }
    }
    count
}
