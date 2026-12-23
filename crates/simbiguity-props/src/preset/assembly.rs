//! Validation, shell assembly, wall-opening placement and surface clutter
//! dressing for [`RoomPreset`].

use alloc::vec::Vec;

#[cfg(any(feature = "rooms-render", feature = "rooms-physics"))]
use simbiguity_geometry::Transform;

use crate::dress::{dress_room, PlacementSurface, RoomDressingSpec};
#[cfg(any(feature = "rooms-render", feature = "rooms-physics"))]
use crate::room;
#[cfg(feature = "rooms-physics")]
use crate::room::DoorSpec;
#[cfg(any(feature = "rooms-render", feature = "rooms-physics"))]
use crate::room::{room_shell, RoomSpec, WindowSpec};
use crate::{check_material, check_positive, Prop, PropError};

use super::util::{build_compact_clutter, try_push_prop};
#[cfg(any(feature = "rooms-render", feature = "rooms-physics"))]
use super::util::{opening_transform, strictly_overlaps};
#[cfg(any(feature = "rooms-render", feature = "rooms-physics"))]
use super::RoomKind;
use super::RoomPreset;

impl RoomPreset {
    #[inline(never)]
    pub(super) fn validate(&self) -> Result<(), PropError> {
        for (v, label) in [
            (self.size.x, "room preset width"),
            (self.size.y, "room preset height"),
            (self.size.z, "room preset depth"),
        ] {
            check_positive(v, label)?;
        }
        for id in [
            self.palette.floor,
            self.palette.walls,
            self.palette.ceiling,
            self.palette.trim,
        ] {
            check_material(id)?;
        }
        Ok(())
    }

    #[cfg(any(feature = "rooms-render", feature = "rooms-physics"))]
    #[inline(never)]
    pub(super) fn build_shell_into(
        &self,
        out: &mut Prop,
        offset_tf: &Transform,
    ) -> Result<usize, PropError> {
        let spec = RoomSpec {
            size: self.size,
            openings: self.openings.clone(),
            floor_material: self.palette.floor,
            wall_material: self.palette.walls,
            ceiling_material: self.palette.ceiling,
            trim_material: self.palette.trim,
            skirting: true,
            picture_rail: self.kind != RoomKind::Courtyard,
            cornice: true,
            wear_cells: None,
        };
        let shell = room_shell(&spec, self.seed)?;
        let hy = self.size.y;
        let hz = self.size.z * 0.5;
        for mut part in shell.parts {
            let b = part.mesh.bounds();
            let is_floor = b.max.y <= 0.005 && b.min.y >= -0.005;
            let is_ceiling = b.min.y >= hy - 0.005;
            let is_front = b.min.z >= hz - 0.12;
            if (is_floor && !self.include_floor)
                || (is_ceiling && !self.include_ceiling)
                || (is_front && !self.include_front_wall)
            {
                continue;
            }
            if part.material == self.palette.walls && (b.max.y - b.min.y) > 0.25 {
                part.tint = self.palette.wall_tint;
            } else if part.material == self.palette.trim && !is_floor && !is_ceiling {
                part.tint = self.palette.trim_tint;
            }
            let pb = simbiguity_geometry::Aabb {
                min: b.min + offset_tf.position,
                max: b.max + offset_tf.position,
            };
            if !self
                .keep_out
                .iter()
                .any(|v| strictly_overlaps(&pb, v, 1e-4))
            {
                out.push_part(part.transformed(offset_tf));
            }
        }
        for c in &shell.colliders {
            out.push_collider(c.transformed(offset_tf));
        }
        Ok(1)
    }

    #[inline(never)]
    pub(super) fn dress_surfaces(&self, out: &mut Prop, surfaces: Vec<PlacementSurface>) -> usize {
        let mut count = 0usize;
        let dressing = dress_room(&RoomDressingSpec {
            room_use: self.kind.room_use(),
            density: self.dressing_density,
            seed: self.seed.wrapping_add(503),
            surfaces,
            keep_out: self.keep_out.clone(),
            allow_scanned: false,
            lit_candles: false,
        });
        for item in &dressing.items {
            if let Some(item_prop) = build_compact_clutter(item) {
                if try_push_prop(out, item_prop, &self.keep_out) {
                    count += 1;
                }
            }
        }
        count
    }

    #[cfg(any(feature = "rooms-render", feature = "rooms-physics"))]
    #[inline(never)]
    pub(super) fn place_openings(&self, out: &mut Prop, offset_tf: &Transform) -> usize {
        let mut count = 0usize;
        let hx = self.size.x * 0.5;
        let hz = self.size.z * 0.5;
        for (i, o) in self.openings.iter().enumerate() {
            let is_door = o.bottom <= 0.05 && o.height >= 1.9;
            let s = self.seed.wrapping_add(19 + i as u64 * 13);
            let local_tf = opening_transform(o, hx, hz, is_door);
            let world_tf = Transform {
                position: offset_tf.position + local_tf.position,
                rotation: local_tf.rotation,
                ..Transform::IDENTITY
            };
            #[cfg(feature = "rooms-physics")]
            let built = if is_door {
                room::door(
                    DoorSpec {
                        leaf_width: (o.width - 0.06).max(0.65),
                        leaf_height: (o.height - 0.03).max(1.85),
                        ..DoorSpec::default()
                    },
                    s,
                )
            } else {
                room::window(
                    WindowSpec {
                        width: o.width,
                        height: o.height,
                        depth: 0.16,
                        panes_x: 2,
                        panes_y: 2,
                        glazed: false,
                        shutters: self.kind != RoomKind::SittingRoom,
                    },
                    s,
                )
            };
            #[cfg(not(feature = "rooms-physics"))]
            let built = {
                let _ = is_door;
                room::window(
                    WindowSpec {
                        width: o.width,
                        height: o.height,
                        depth: 0.16,
                        panes_x: 2,
                        panes_y: 2,
                        glazed: false,
                        shutters: self.kind != RoomKind::SittingRoom,
                    },
                    s,
                )
            };
            if let Ok(p) = built {
                if try_push_prop(out, p.transformed(&world_tf), &self.keep_out) {
                    count += 1;
                }
            }
        }
        count
    }
}
