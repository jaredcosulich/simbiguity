//! Converts a plain-number [`AcousticLayout`] into an acoustic [`Scene`].

use alloc::vec::Vec;
use simbiguity_geometry::{material_id, AcousticLayout, OUTSIDE_ROOM};

use crate::acoustics::{Room, Surface};
use crate::error::AudioError;
use crate::materials;
use crate::scene::Scene;
use crate::spatial::{Portal, PortalId, RoomId};

#[inline(never)]
pub(crate) fn build_scene(
    layout: &AcousticLayout,
) -> Result<(Scene, Vec<Option<PortalId>>), AudioError> {
    let mut scene = Scene::new();
    for (r_idx, r) in layout.rooms.iter().enumerate() {
        let [dx, dy, dz] = r.size();
        let volume = dx * dy * dz;
        let floor_total = dx * dz;
        let ceil_area = dx * dz;
        let walls_total = 2.0 * (dx + dz) * dy;

        let floor_id = material_id(r.floor).ok_or(AudioError::Material("floor material"))?;
        let walls_id = material_id(r.walls).ok_or(AudioError::Material("wall material"))?;
        let ceil_id = material_id(r.ceiling).ok_or(AudioError::Material("ceiling material"))?;

        let mut surfaces: Vec<Surface> = Vec::new();

        let mut patch_area_sum = 0.0;
        for p in &layout.patches {
            if usize::from(p.room) != r_idx {
                continue;
            }
            let a = p.area();
            let pid = material_id(p.material).ok_or(AudioError::Material("patch material"))?;
            if a > 0.0 && materials::absorption(pid).is_ok() {
                patch_area_sum += a;
                surfaces.push(Surface::of(pid, a)?);
            }
        }
        let bare_floor = (floor_total - patch_area_sum).max(0.0);
        if bare_floor > 0.0 {
            surfaces.push(Surface::of(floor_id, bare_floor)?);
        }

        surfaces.push(Surface::of(ceil_id, ceil_area)?);

        let mut portal_area_sum = 0.0;
        for portal in &layout.portals {
            let touches =
                usize::from(portal.rooms[0]) == r_idx || usize::from(portal.rooms[1]) == r_idx;
            if !touches {
                continue;
            }
            let a = portal.width * portal.height;
            let lid = material_id(portal.leaf).ok_or(AudioError::Material("portal leaf"))?;
            if a > 0.0 && materials::absorption(lid).is_ok() {
                portal_area_sum += a;
                surfaces.push(Surface::of(lid, a)?);
            }
        }
        let bare_walls = (walls_total - portal_area_sum).max(0.0);
        if bare_walls > 0.0 {
            surfaces.push(Surface::of(walls_id, bare_walls)?);
        }

        for abs in &layout.absorbers {
            if usize::from(abs.room) != r_idx || abs.area <= 0.0 {
                continue;
            }
            let aid = material_id(abs.material).ok_or(AudioError::Material("absorber material"))?;
            if materials::absorption(aid).is_ok() {
                surfaces.push(Surface::of(aid, abs.area)?);
            }
        }

        let room = Room::new(volume, surfaces)?;
        scene.add_room(room, [r.min[0], r.min[2]], [r.max[0], r.max[2]]);
    }

    let mut portal_map = Vec::with_capacity(layout.portals.len());
    for portal in &layout.portals {
        if portal.rooms[0] == OUTSIDE_ROOM || portal.rooms[1] == OUTSIDE_ROOM {
            portal_map.push(None);
            continue;
        }
        let a = usize::from(portal.rooms[0]);
        let b = usize::from(portal.rooms[1]);
        let ra = &layout.rooms[a];
        let rb = &layout.rooms[b];
        let ox = (ra.max[0].min(rb.max[0]) - ra.min[0].max(rb.min[0])).max(0.0);
        let oz = (ra.max[2].min(rb.max[2]) - ra.min[2].max(rb.min[2])).max(0.0);
        let h = (ra.max[1].min(rb.max[1]) - ra.min[1].max(rb.min[1])).max(0.0);
        let opening_area = portal.width * portal.height;
        let shared_wall = (ox.max(oz) * h).max(opening_area);
        let wall_mat = material_id(ra.walls)
            .filter(|id| materials::transmission_loss(id).is_ok())
            .unwrap_or("brick");
        let leaf_mat = material_id(portal.leaf)
            .filter(|id| materials::transmission_loss(id).is_ok())
            .unwrap_or("oak");
        let mut p = Portal::new(
            [RoomId(a), RoomId(b)],
            [portal.centre[0], portal.centre[2]],
            wall_mat,
            shared_wall,
            leaf_mat,
            opening_area,
        )?;
        p.set_open(portal.open)?;
        let scene_idx = scene.add_portal(p)?;
        portal_map.push(Some(scene_idx));
    }

    Ok((scene, portal_map))
}
