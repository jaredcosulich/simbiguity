//! A room seen from inside: floor, four walls and a ceiling, with
//! rectangular holes for doors and windows.
//!
//! The room is a box `width × height × depth`, its floor at `y = 0` and
//! centred on the origin in `x` and `z`. Because you stand inside it, every
//! face points **inward**, toward you; the signed volume of a closed room
//! comes out negative (see [`TriMesh::signed_volume`]).
//!
//! A wall with openings is cut into a grid along every edge of every
//! opening, and each grid cell that is not inside an opening becomes a
//! quad. That needs no general polygon triangulation and gives exactly the
//! wall area minus the openings.

use alloc::vec::Vec;

use simbiguity_math::Vec3;

use crate::error::GeometryError;
use crate::trimesh::TriMesh;

/// Which wall of the room, named by the axis it sits on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wall {
    /// The wall at `x = −width/2`.
    MinusX,
    /// The wall at `x = +width/2`.
    PlusX,
    /// The wall at `z = −depth/2` (straight ahead, since −Z is forward).
    MinusZ,
    /// The wall at `z = +depth/2` (behind you).
    PlusZ,
}

/// A rectangular hole in a wall: a doorway or a window.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Opening {
    /// The wall it is cut into.
    pub wall: Wall,
    /// Where its middle is along the wall, from the wall's centre, in
    /// metres: along +X for the ±Z walls, along +Z for the ±X walls.
    pub centre: f64,
    /// Height of its bottom edge above the floor (0 for a door, the sill
    /// height for a window).
    pub bottom: f64,
    /// Width in metres.
    pub width: f64,
    /// Height in metres.
    pub height: f64,
}

/// What each part of a room is made of (`simbiguity-materials` ids).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RoomMaterials<'a> {
    /// The floor, e.g. `"oak"`.
    pub floor: &'a str,
    /// All four walls, e.g. `"lime-plaster"`.
    pub walls: &'a str,
    /// The ceiling.
    pub ceiling: &'a str,
}

impl Wall {
    /// `(a point on the wall's centre line at floor level, the direction
    /// "along" runs, the inward normal, the wall's length)` for a room of
    /// `width × depth`.
    fn frame(self, width: f64, depth: f64) -> (Vec3, Vec3, Vec3, f64) {
        let (hx, hz) = (width * 0.5, depth * 0.5);
        match self {
            Wall::MinusX => (Vec3::new(-hx, 0.0, 0.0), Vec3::Z, Vec3::X, depth),
            Wall::PlusX => (Vec3::new(hx, 0.0, 0.0), Vec3::Z, -Vec3::X, depth),
            Wall::MinusZ => (Vec3::new(0.0, 0.0, -hz), Vec3::X, Vec3::Z, width),
            Wall::PlusZ => (Vec3::new(0.0, 0.0, hz), Vec3::X, -Vec3::Z, width),
        }
    }
}

impl TriMesh {
    /// Like [`TriMesh::room_shell`], but returns the raw ordered quad pairs
    /// (floor, ceiling, then wall quads in exact `a, b, c / a, c, d` order)
    /// without chart-reordering lightmap UV unwrapping.
    pub fn room_shell_unpacked(
        size: Vec3,
        openings: &[Opening],
        materials: RoomMaterials<'_>,
    ) -> Result<TriMesh, GeometryError> {
        check_room_size(size)?;
        check_openings(openings, size)?;

        let mut m = TriMesh::default();
        let floor = m.slot_for(materials.floor);
        let walls = m.slot_for(materials.walls);
        let ceiling = m.slot_for(materials.ceiling);
        m.floor_and_ceiling(size, floor, ceiling);
        for wall in [Wall::MinusZ, Wall::PlusX, Wall::PlusZ, Wall::MinusX] {
            let holes: Vec<&Opening> = openings.iter().filter(|o| o.wall == wall).collect();
            m.wall(wall, size, &holes, walls);
        }
        Ok(m)
    }

    /// The inside surface of a `size.x × size.y × size.z` room (width,
    /// height, depth), with `openings` cut out of its walls. Faces point
    /// inward. UVs are in metres (one texture repeat per metre).
    ///
    /// An opening that pokes outside its wall, has no area, or overlaps
    /// another opening on the same wall is a [`GeometryError::BadOpening`].
    pub fn room_shell(
        size: Vec3,
        openings: &[Opening],
        materials: RoomMaterials<'_>,
    ) -> Result<TriMesh, GeometryError> {
        let m = Self::room_shell_unpacked(size, openings, materials)?;
        #[cfg(feature = "lightmap-uv")]
        let m = crate::lightmap_uv::unwrap_lightmap_uvs(
            &m,
            crate::lightmap_uv::LightmapAtlasConfig::default(),
        )
        .0;
        Ok(m)
    }

    /// The floor (facing up) and ceiling (facing down) of a room of `size`,
    /// with `u` along +X.
    fn floor_and_ceiling(&mut self, size: Vec3, floor: u16, ceiling: u16) {
        let (hx, h, hz) = (size.x * 0.5, size.y, size.z * 0.5);
        self.rect(
            [
                Vec3::new(-hx, 0.0, hz),
                Vec3::new(hx, 0.0, hz),
                Vec3::new(hx, 0.0, -hz),
                Vec3::new(-hx, 0.0, -hz),
            ],
            Vec3::Y,
            Vec3::X,
            floor,
        );
        self.rect(
            [
                Vec3::new(-hx, h, -hz),
                Vec3::new(hx, h, -hz),
                Vec3::new(hx, h, hz),
                Vec3::new(-hx, h, hz),
            ],
            -Vec3::Y,
            Vec3::X,
            ceiling,
        );
    }

    /// One wall of a room of `size`, with `holes` (openings in this wall)
    /// left out: the wall is cut into a grid along every opening edge and
    /// every cell not inside an opening becomes a quad.
    fn wall(&mut self, wall: Wall, size: Vec3, holes: &[&Opening], slot: u16) {
        let (origin, along, n, len) = wall.frame(size.x, size.z);
        let (ss, ys) = grid_lines(len, size.y, holes);
        // u runs along Y × n, so u × up = n: counter-clockwise from inside.
        let t = Vec3::Y.cross(n);
        for sw in ss.windows(2) {
            for yw in ys.windows(2) {
                let (sm, ym) = (0.5 * (sw[0] + sw[1]), 0.5 * (yw[0] + yw[1]));
                if inside_any(holes, sm, ym) {
                    continue;
                }
                let at = |s: f64, y: f64| origin + along * s + Vec3::Y * y;
                // Order the two along-wall edges so u grows from a to b.
                let (s0, s1) = if along.dot(t) > 0.0 {
                    (sw[0], sw[1])
                } else {
                    (sw[1], sw[0])
                };
                self.rect(
                    [at(s0, yw[0]), at(s1, yw[0]), at(s1, yw[1]), at(s0, yw[1])],
                    n,
                    t,
                    slot,
                );
            }
        }
    }

    /// One flat quad `a b c d` (counter-clockwise seen from `n`), with UVs
    /// in metres along `t` and `n × t`, in material slot `slot`.
    fn rect(&mut self, corners: [Vec3; 4], n: Vec3, t: Vec3, slot: u16) {
        let bt = n.cross(t);
        let base = self.vertex_count() as u32;
        for p in corners {
            self.push(p, n, [p.dot(t), p.dot(bt)], t, 1.0);
        }
        self.quad(base, base + 1, base + 2, base + 3);
        let k = self.materials.len();
        self.materials[k - 2..].fill(slot);
    }
}

fn sort_dedup(v: &mut Vec<f64>) {
    for i in 1..v.len() {
        let mut j = i;
        while j > 0 && v[j - 1].total_cmp(&v[j]).is_gt() {
            v.swap(j - 1, j);
            j -= 1;
        }
    }
    v.dedup_by(|a, b| (*a - *b).abs() < 1e-12);
}

/// Where a wall is cut: the along-wall positions `s` and heights `y` of
/// its own edges and of every hole's edges, sorted with duplicates merged.
/// Consecutive pairs bound the grid cells.
fn grid_lines(len: f64, height: f64, holes: &[&Opening]) -> (Vec<f64>, Vec<f64>) {
    let mut ss = Vec::from([-len * 0.5, len * 0.5]);
    let mut ys = Vec::from([0.0, height]);
    for o in holes {
        ss.extend_from_slice(&[o.centre - o.width * 0.5, o.centre + o.width * 0.5]);
        ys.extend_from_slice(&[o.bottom, o.bottom + o.height]);
    }
    sort_dedup(&mut ss);
    sort_dedup(&mut ys);
    (ss, ys)
}

/// `true` when the point `s` along the wall, `y` above the floor, is
/// strictly inside one of `holes` (a grid cell's centre never lies on an
/// edge, so strict is exact).
fn inside_any(holes: &[&Opening], s: f64, y: f64) -> bool {
    holes
        .iter()
        .any(|o| (s - o.centre).abs() < o.width * 0.5 && y > o.bottom && y < o.bottom + o.height)
}

/// Refuses a room whose width, height or depth is not a positive, finite
/// number of metres.
fn check_room_size(size: Vec3) -> Result<(), GeometryError> {
    for (v, what) in [
        (size.x, "room width"),
        (size.y, "room height"),
        (size.z, "room depth"),
    ] {
        if !(v.is_finite() && v > 0.0) {
            return Err(GeometryError::InvalidSize(what));
        }
    }
    Ok(())
}

/// `true` when `o` has a positive size and lies wholly within its wall of
/// a room of `size` (with `1e-12` m of slack for rounding).
fn opening_fits(o: &Opening, size: Vec3) -> bool {
    let (_, _, _, len) = o.wall.frame(size.x, size.z);
    o.width > 0.0
        && o.height > 0.0
        && o.bottom >= 0.0
        && o.bottom + o.height <= size.y + 1e-12
        && o.centre.abs() + o.width * 0.5 <= len * 0.5 + 1e-12
}

/// `true` when two openings in the same wall share some area (merely
/// touching edges is allowed).
fn openings_overlap(p: &Opening, o: &Opening) -> bool {
    p.wall == o.wall
        && (p.centre - o.centre).abs() < 0.5 * (p.width + o.width)
        && p.bottom < o.bottom + o.height
        && o.bottom < p.bottom + p.height
}

/// The first opening (in list order) that does not fit its wall or
/// overlaps an earlier one is a [`GeometryError::BadOpening`].
fn check_openings(openings: &[Opening], size: Vec3) -> Result<(), GeometryError> {
    for (k, o) in openings.iter().enumerate() {
        let overlaps = openings[..k].iter().any(|p| openings_overlap(p, o));
        if !opening_fits(o, size) || overlaps {
            return Err(GeometryError::BadOpening { opening: k });
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bvh::face_normal;

    const MATERIALS: RoomMaterials<'static> = RoomMaterials {
        floor: "oak",
        walls: "lime-plaster",
        ceiling: "plaster",
    };

    /// The textbook room: 5 m wide, 2.5 m high, 4 m deep.
    fn size() -> Vec3 {
        Vec3::new(5.0, 2.5, 4.0)
    }

    fn door() -> Opening {
        Opening {
            wall: Wall::MinusZ,
            centre: 0.0,
            bottom: 0.0,
            width: 0.9,
            height: 2.1,
        }
    }

    fn area_of(m: &TriMesh, id: &str) -> f64 {
        let slot = m.palette.iter().position(|p| p == id).unwrap() as u16;
        m.area_per_material()
            .into_iter()
            .find(|&(s, _)| s == slot)
            .map_or(0.0, |(_, a)| a)
    }

    /// A 5 × 4 × 2.5 m room has 85 m² of surface: floor and ceiling 20 m²
    /// each, and walls 2·(5 + 4)·2.5 = 45 m², each under its own material.
    /// (Acceptance value: what Sabine's formula needs.)
    #[test]
    fn room_shell_area_per_material() {
        let m = TriMesh::room_shell(size(), &[], MATERIALS).unwrap();
        assert!((m.area() - 85.0).abs() < 1e-9);
        assert!((area_of(&m, "oak") - 20.0).abs() < 1e-9);
        assert!((area_of(&m, "lime-plaster") - 45.0).abs() < 1e-9);
        assert!((area_of(&m, "plaster") - 20.0).abs() < 1e-9);
        let unpacked = TriMesh::room_shell_unpacked(size(), &[door()], MATERIALS).unwrap();
        let packed = TriMesh::room_shell(size(), &[door()], MATERIALS).unwrap();
        assert_eq!(unpacked.triangle_count(), packed.triangle_count());
        assert!((unpacked.area() - packed.area()).abs() < 1e-9);
    }

    /// Seen from inside, every face points inward: each triangle's normal
    /// (from its winding, and its stored vertex normal) points toward the
    /// room's centre, with or without a door. Closed (no openings), the
    /// signed volume is minus the 5 × 4 × 2.5 = 50 m³ of air inside.
    #[test]
    fn room_shell_faces_inward() {
        let centre = Vec3::new(0.0, 1.25, 0.0);
        for openings in [&[][..], &[door()][..]] {
            let m = TriMesh::room_shell(size(), openings, MATERIALS).unwrap();
            for i in 0..m.triangle_count() {
                let [a, b, c] = m.triangle(i);
                let n = face_normal(a, b, c);
                assert!((centre - a).dot(n) > 0.0, "triangle {i} faces out");
                let k = m.indices[i * 3] as usize;
                assert!(m.normals[k].dot(n) > 0.99, "triangle {i}");
            }
        }
        let closed = TriMesh::room_shell(size(), &[], MATERIALS).unwrap();
        assert!((closed.signed_volume() + 50.0).abs() < 1e-9);
    }

    /// The floor sits at y = 0 and the room is centred in x and z.
    #[test]
    fn floor_at_zero_centred_in_x_and_z() {
        let b = TriMesh::room_shell(size(), &[], MATERIALS)
            .unwrap()
            .bounds();
        assert_eq!(b.min, Vec3::new(-2.5, 0.0, -2.0));
        assert_eq!(b.max, Vec3::new(2.5, 2.5, 2.0));
    }

    /// A 0.9 × 2.1 m door and a 1.2 × 1 m window take 1.89 + 1.2 m² out
    /// of the walls, and nothing out of the floor or ceiling.
    #[test]
    fn openings_remove_their_area_from_the_walls() {
        let window = Opening {
            wall: Wall::PlusX,
            centre: 0.5,
            bottom: 0.9,
            width: 1.2,
            height: 1.0,
        };
        let m = TriMesh::room_shell(size(), &[door(), window], MATERIALS).unwrap();
        assert!((area_of(&m, "lime-plaster") - (45.0 - 1.89 - 1.2)).abs() < 1e-9);
        assert!((area_of(&m, "oak") - 20.0).abs() < 1e-9);
        assert_eq!(m.validate(), Ok(()));
    }

    /// Wall UVs are in metres: across the 4 m side walls `u` spans 4.
    #[test]
    fn wall_uvs_are_in_metres() {
        let mut m = TriMesh::default();
        m.wall(Wall::PlusX, size(), &[], 0);
        let us: Vec<f64> = m.uvs.iter().map(|uv| uv[0]).collect();
        let span = us.iter().cloned().fold(f64::MIN, f64::max)
            - us.iter().cloned().fold(f64::MAX, f64::min);
        assert!((span - 4.0).abs() < 1e-12);
    }

    /// A room 0 m wide (or infinitely high) cannot be built, and says which
    /// size is wrong.
    #[test]
    fn room_size_must_be_positive_and_finite() {
        let flat = Vec3::new(0.0, 2.5, 4.0);
        assert_eq!(
            TriMesh::room_shell(flat, &[], MATERIALS),
            Err(GeometryError::InvalidSize("room width"))
        );
        assert_eq!(
            check_room_size(Vec3::new(5.0, f64::INFINITY, 4.0)),
            Err(GeometryError::InvalidSize("room height"))
        );
        assert_eq!(check_room_size(size()), Ok(()));
    }

    /// An opening must have area and stay inside its wall: too tall, off
    /// the end of the wall, or 0 m wide are all refused.
    #[test]
    fn opening_must_fit_its_wall() {
        assert!(opening_fits(&door(), size()));
        let too_tall = Opening {
            height: 3.0,
            ..door()
        };
        let off_the_end = Opening {
            centre: 2.3,
            ..door()
        };
        let no_width = Opening {
            width: 0.0,
            ..door()
        };
        for o in [too_tall, off_the_end, no_width] {
            assert!(!opening_fits(&o, size()), "{o:?}");
        }
        // Up to the very corner (5 m wall: centre 2.05 + half 0.45 = 2.5).
        assert!(opening_fits(
            &Opening {
                centre: 2.05,
                ..door()
            },
            size()
        ));
    }

    /// Two openings overlap only if they share area on the same wall;
    /// side by side (touching) or on different walls is fine.
    #[test]
    fn openings_overlap_only_when_sharing_area() {
        let beside = Opening {
            centre: 0.9,
            ..door()
        };
        let half_over = Opening {
            centre: 0.45,
            ..door()
        };
        let other_wall = Opening {
            wall: Wall::PlusZ,
            ..door()
        };
        assert!(!openings_overlap(&door(), &beside));
        assert!(openings_overlap(&door(), &half_over));
        assert!(!openings_overlap(&door(), &other_wall));
    }

    /// The bad opening is named by its position in the list, so a level
    /// author knows which one to fix.
    #[test]
    fn bad_opening_is_named_by_number() {
        let overlap = Opening {
            centre: 0.3,
            ..door()
        };
        assert_eq!(
            TriMesh::room_shell(size(), &[door(), overlap], MATERIALS),
            Err(GeometryError::BadOpening { opening: 1 })
        );
    }

    /// A wall with one door is cut along the door's two sides and top: the
    /// cut positions are sorted with the wall's own ends, duplicates (the
    /// door's bottom on the floor) merged.
    #[test]
    fn grid_lines_cut_along_every_edge() {
        let d = door();
        let (ss, ys) = grid_lines(5.0, 2.5, &[&d]);
        assert_eq!(ss, [-2.5, -0.45, 0.45, 2.5]);
        assert_eq!(ys, [0.0, 2.1, 2.5]);
    }

    /// A point is inside a hole only strictly within it.
    #[test]
    fn inside_any_is_strict() {
        let d = door();
        assert!(inside_any(&[&d], 0.0, 1.0));
        assert!(!inside_any(&[&d], 0.0, 2.3));
        assert!(!inside_any(&[&d], 0.45, 1.0));
        assert!(!inside_any(&[], 0.0, 1.0));
    }
}
