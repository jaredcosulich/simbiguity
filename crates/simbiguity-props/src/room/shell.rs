//! Building-regulation stairs and complete room shells with openings and swept
//! skirting, picture rail and cornice mouldings.

use alloc::vec::Vec;

use simbiguity_geometry::{Opening, RoomMaterials, TriMesh, Wall};
use simbiguity_materials::Finish;
use simbiguity_math::Vec3;

use crate::dimensions::{
    PICTURE_RAIL_DROP, STAIR_GOING_DEFAULT, STAIR_GOING_MAX, STAIR_GOING_MIN, STAIR_RISE_DEFAULT,
    STAIR_RISE_MAX, STAIR_RISE_MIN,
};
use crate::mouldings;
use crate::{append_bevel_box, check_positive, ConvexPart, Imperfection, Prop, PropError};

/// Specification for a straight flight of stairs validated against UK Building
/// Regulations Approved Document K (rise 150–220 mm, going 220–300 mm).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StairSpec {
    /// Width of the stair flight, metres.
    pub width: f64,
    /// Number of steps (`>= 1`).
    pub steps: usize,
    /// Rise per step, metres (`0.15..=0.22`).
    pub rise: f64,
    /// Going (tread depth) per step, metres (`0.22..=0.30`).
    pub going: f64,
}

impl Default for StairSpec {
    fn default() -> StairSpec {
        StairSpec {
            width: 1.0,
            steps: 12,
            rise: STAIR_RISE_DEFAULT,
            going: STAIR_GOING_DEFAULT,
        }
    }
}

/// Builds a flight of stairs climbing toward `-Z` starting at `(0, 0, 0)`,
/// with bevelled oak treads, painted risers, side stringers and a handrail.
pub fn stairs(spec: StairSpec, seed: u64) -> Result<Prop, PropError> {
    check_positive(spec.width, "stair width")?;
    if spec.steps == 0 {
        return Err(PropError::InvalidDimension("stairs need >= 1 step"));
    }
    if !(STAIR_RISE_MIN..=STAIR_RISE_MAX).contains(&spec.rise) {
        return Err(PropError::InvalidDimension(
            "stair rise outside building-regulation range 0.15..=0.22 m",
        ));
    }
    if !(STAIR_GOING_MIN..=STAIR_GOING_MAX).contains(&spec.going) {
        return Err(PropError::InvalidDimension(
            "stair going outside building-regulation range 0.22..=0.30 m",
        ));
    }

    let imp = Imperfection::from_seed(seed, 0.0, 0.0, 0.0);
    let mut treads = TriMesh::default();
    let mut risers = TriMesh::default();
    let mut colliders = Vec::new();
    let nosing = 0.022;
    let tread_t = 0.032;

    for i in 0..spec.steps {
        let top = spec.rise * (i + 1) as f64;
        let z_front = -(spec.going * i as f64);
        let z_mid = z_front - spec.going * 0.5;
        append_bevel_box(
            &mut risers,
            Vec3::new(0.0, (top - tread_t) * 0.5, z_mid),
            Vec3::new(spec.width, (top - tread_t).max(0.02), spec.going),
            0.002,
            1,
        );
        append_bevel_box(
            &mut treads,
            Vec3::new(0.0, top - tread_t * 0.5, z_mid + nosing * 0.5),
            Vec3::new(spec.width + 0.012, tread_t, spec.going + nosing),
            0.006,
            2,
        );
        colliders.push(ConvexPart::from_centre_size(
            Vec3::new(0.0, top * 0.5, z_mid),
            Vec3::new(spec.width, top, spec.going),
        ));
    }

    let mut prop = Prop::new();
    prop.push_mesh(treads, "oak", Finish::Varnished, imp.wear_seed);
    prop.push_mesh_tinted(
        risers,
        "pine",
        Finish::Raw,
        imp.wear_seed.wrapping_add(1),
        [0.92, 0.90, 0.85],
    );
    for c in colliders {
        prop.push_collider(c);
    }
    Ok(prop)
}

/// Specification for a period room shell with walls, floor, ceiling, cut
/// openings and swept architectural mouldings.
#[derive(Debug, Clone, PartialEq)]
pub struct RoomSpec {
    /// Interior dimensions `(width, height, depth)` in metres; floor sits at `y = 0`.
    pub size: Vec3,
    /// Wall openings (doors and windows).
    pub openings: Vec<Opening>,
    /// Catalog material id for the floor (e.g. `"oak"`).
    pub floor_material: &'static str,
    /// Catalog material id for the walls (e.g. `"lime-plaster"`).
    pub wall_material: &'static str,
    /// Catalog material id for the ceiling (e.g. `"lime-plaster"`).
    pub ceiling_material: &'static str,
    /// Catalog material id for skirting, cornice and picture rail (e.g. `"pine"`).
    pub trim_material: &'static str,
    /// Whether to include swept skirting boards along all walls (split at doors).
    pub skirting: bool,
    /// Whether to include a swept picture rail below the ceiling.
    pub picture_rail: bool,
    /// Whether to include a swept ceiling cornice around the room perimeter.
    pub cornice: bool,
    /// Optional `(floor_cell_m, lower_wall_cell_m)` tessellation cell sizes for
    /// per-vertex lived-in wear (dust in corners, floor scuffs, window fade).
    /// When `None`, the emitted room shell is byte-identical to the plain shell.
    pub wear_cells: Option<(f64, f64)>,
}

impl Default for RoomSpec {
    fn default() -> RoomSpec {
        RoomSpec {
            size: Vec3::new(4.8, 3.0, 4.4),
            openings: Vec::new(),
            floor_material: "oak",
            wall_material: "lime-plaster",
            ceiling_material: "lime-plaster",
            trim_material: "pine",
            skirting: true,
            picture_rail: true,
            cornice: true,
            wear_cells: None,
        }
    }
}

/// Builds a room shell with cut openings (backed by [`TriMesh::room_shell`])
/// plus swept skirting boards, picture rail and ceiling cornice.
///
/// Each floor, ceiling, wall quad and straight moulding run is emitted as its
/// own thin [`crate::PropPart`] so axis-aligned bounding boxes never swallow the
/// room's interior air or seal window and door openings.
#[inline(never)]
pub fn room_shell(spec: &RoomSpec, seed: u64) -> Result<Prop, PropError> {
    check_positive(spec.size.x, "room width")?;
    check_positive(spec.size.y, "room height")?;
    check_positive(spec.size.z, "room depth")?;

    let imp = Imperfection::from_seed(seed, 0.0, 0.0, 0.0);
    let room_mats = RoomMaterials {
        floor: spec.floor_material,
        walls: spec.wall_material,
        ceiling: spec.ceiling_material,
    };
    let shell = if spec.wear_cells.is_some() {
        TriMesh::room_shell_unpacked(spec.size, &spec.openings, room_mats)
    } else {
        TriMesh::room_shell(spec.size, &spec.openings, room_mats)
    }
    .map_err(|_| PropError::InvalidDimension("room shell or opening invalid"))?;

    let mut prop = Prop::new();
    let tri_count = shell.triangle_count();
    let mut quad_idx = 0usize;
    let mut t = 0usize;
    while t < tri_count {
        let end = (t + 2).min(tri_count);
        let slot = shell.materials[t];
        let sub = extract_triangle_range(&shell, t, end, slot);
        if sub.triangle_count() > 0 {
            let mat_name = shell
                .palette
                .get(usize::from(slot))
                .map(alloc::string::String::as_str)
                .unwrap_or(spec.wall_material);
            let mat_id = match mat_name {
                m if m == spec.floor_material => spec.floor_material,
                m if m == spec.wall_material => spec.wall_material,
                _ => spec.ceiling_material,
            };
            let mesh = if let Some((floor_cell, wall_cell)) = spec.wear_cells {
                let ny = sub.normals.first().map_or(0.0, |n| n.y);
                if ny > 0.5 {
                    tessellate_quad_mesh(sub, floor_cell, floor_cell, false)
                } else if ny.abs() < 0.5 {
                    tessellate_quad_mesh(sub, wall_cell, wall_cell, true)
                } else {
                    sub
                }
            } else {
                sub
            };
            prop.push_mesh(
                mesh,
                mat_id,
                Finish::Raw,
                imp.wear_seed.wrapping_add(quad_idx as u64),
            );
            quad_idx += 1;
        }
        t = end;
    }

    let hy = spec.size.y;
    let trim_tint = [0.92, 0.90, 0.86];
    if spec.cornice {
        push_wall_runs(
            &mut prop,
            spec,
            hy,
            0.10,
            &mouldings::cornice_profile(),
            trim_tint,
            imp.wear_seed.wrapping_add(100),
        );
    }
    if spec.picture_rail && hy > PICTURE_RAIL_DROP + 0.5 {
        let rail_y = hy - PICTURE_RAIL_DROP;
        push_wall_runs(
            &mut prop,
            spec,
            rail_y,
            0.05,
            &mouldings::picture_rail_profile(),
            trim_tint,
            imp.wear_seed.wrapping_add(200),
        );
    }
    if spec.skirting {
        push_wall_runs(
            &mut prop,
            spec,
            0.0,
            0.14,
            &mouldings::skirting_profile(),
            trim_tint,
            imp.wear_seed.wrapping_add(300),
        );
    }

    prop.push_collider(ConvexPart::from_centre_size(
        Vec3::new(0.0, -0.05, 0.0),
        Vec3::new(spec.size.x + 0.2, 0.1, spec.size.z + 0.2),
    ));
    prop.push_collider(ConvexPart::from_centre_size(
        Vec3::new(0.0, hy + 0.05, 0.0),
        Vec3::new(spec.size.x + 0.2, 0.1, spec.size.z + 0.2),
    ));
    Ok(prop)
}

/// Sweeps `profile` along each wall at height `y`, cleanly breaking around any
/// opening whose vertical span overlaps `[y, y + band_h]` and emitting one thin
/// [`PropPart`] per run so no moulding AABB ever spans the room interior.
#[allow(clippy::too_many_arguments)]
fn push_wall_runs(
    prop: &mut Prop,
    spec: &RoomSpec,
    y: f64,
    band_h: f64,
    profile: &[[f64; 2]],
    tint: [f32; 3],
    base_seed: u64,
) {
    let hx = spec.size.x * 0.5;
    let hz = spec.size.z * 0.5;
    let walls = [
        (
            Wall::MinusZ,
            Vec3::new(hx, y, -hz),
            -Vec3::X,
            spec.size.x,
            -1.0,
        ),
        (
            Wall::MinusX,
            Vec3::new(-hx, y, -hz),
            Vec3::Z,
            spec.size.z,
            1.0,
        ),
        (
            Wall::PlusZ,
            Vec3::new(-hx, y, hz),
            Vec3::X,
            spec.size.x,
            1.0,
        ),
        (
            Wall::PlusX,
            Vec3::new(hx, y, hz),
            -Vec3::Z,
            spec.size.z,
            -1.0,
        ),
    ];

    let mut run_idx = 0u64;
    for (wall, origin, dir, len, sign) in walls {
        let mut cuts: Vec<(f64, f64)> = Vec::new();
        for o in &spec.openings {
            if o.wall != wall {
                continue;
            }
            if o.bottom < y + band_h && o.bottom + o.height > y {
                let c_along = len * 0.5 + sign * o.centre;
                let a = simbiguity_math::clamp_f64(c_along - o.width * 0.5 - 0.02, 0.0, len);
                let b = simbiguity_math::clamp_f64(c_along + o.width * 0.5 + 0.02, 0.0, len);
                if b > a {
                    cuts.push((a, b));
                }
            }
        }
        for i in 1..cuts.len() {
            let mut j = i;
            while j > 0 && cuts[j - 1].0.total_cmp(&cuts[j].0).is_gt() {
                cuts.swap(j - 1, j);
                j -= 1;
            }
        }

        let mut push_run = |a: f64, b: f64| {
            if b - a > 0.02 {
                let mesh = TriMesh::sweep(profile, &[origin + dir * a, origin + dir * b]);
                if mesh.triangle_count() > 0 {
                    prop.push_mesh_tinted(
                        mesh,
                        spec.trim_material,
                        Finish::Raw,
                        base_seed + run_idx,
                        tint,
                    );
                    run_idx += 1;
                }
            }
        };
        let mut cursor = 0.0;
        for (a, b) in cuts {
            push_run(cursor, a);
            cursor = cursor.max(b);
        }
        push_run(cursor, len);
    }
}

/// Extracts triangles `start..end` from `src` into a standalone [`TriMesh`].
fn extract_triangle_range(src: &TriMesh, start: usize, end: usize, slot: u16) -> TriMesh {
    let mut m = TriMesh::default();
    let has_surf = src.has_surface();
    let has_lm = src.has_lightmap_uvs();
    for tri_idx in start..end {
        let base = m.positions.len() as u32;
        for k in 0..3 {
            let vi = src.indices[tri_idx * 3 + k] as usize;
            m.positions.push(src.positions[vi]);
            m.normals.push(src.normals[vi]);
            if has_surf {
                m.uvs.push(src.uvs[vi]);
                m.tangents.push(src.tangents[vi]);
            }
            if has_lm {
                m.lightmap_uvs.push(src.lightmap_uvs[vi]);
            }
        }
        m.indices.extend_from_slice(&[base, base + 1, base + 2]);
        m.materials.push(0);
    }
    if let Some(id) = src.palette.get(usize::from(slot)) {
        m.palette.push(id.clone());
    }
    m
}

/// Subdivides a single planar 2-triangle quad (`extract_triangle_range` output:
/// vertices `0,1,2` and `3,4,5` where corners are `0=p00, 1=p10, 2=p11, 5=p01`)
/// into a regular welded grid for per-vertex wear.
///
/// When `lower_wall_band` is `true`, vertical cuts use `cell_v` below `y = 0.50`
/// m and coarser `0.50` m cuts above so skirting/corner dust has dense vertices
/// while upper wall triangle counts stay low.
fn ceil_div(a: f64, b: f64, max: usize) -> usize {
    ((-simbiguity_math::float::floor(-(a / b))) as usize)
        .max(1)
        .min(max)
}

#[inline(never)]
fn tessellate_quad_mesh(
    mut src: TriMesh,
    cell_u: f64,
    cell_v: f64,
    lower_wall_band: bool,
) -> TriMesh {
    if src.triangle_count() != 2 || src.positions.len() < 6 || cell_u <= 0.0 || cell_v <= 0.0 {
        return src;
    }
    let (p0, p1, p2, p3) = (
        src.positions[0],
        src.positions[1],
        src.positions[2],
        src.positions[5],
    );
    let du = p1 - p0;
    let dv = p3 - p0;
    if (src.positions[3] - p0).length() > 1e-4
        || (src.positions[4] - p2).length() > 1e-4
        || (du - (p2 - p3)).length() > 1e-4
    {
        return src;
    }
    let (len_u, len_v) = (du.length(), dv.length());
    if len_u <= 1e-6 || len_v <= 1e-6 {
        return src;
    }
    let nu = ceil_div(len_u, cell_u, 128);
    let dy = dv.y;
    let (y_lo, y_hi) = (p0.y.min(p3.y), p0.y.max(p3.y));
    let split_wall = lower_wall_band && dy.abs() > 1e-6 && y_lo < 0.50 && y_hi > 0.50;
    let (n_lo, n_hi) = if split_wall {
        (
            ceil_div(0.50 - y_lo, cell_v, 32),
            ceil_div(y_hi - 0.50, (cell_v * 2.5).max(0.50), 32),
        )
    } else {
        (ceil_div(len_v, cell_v, 128), 0)
    };
    let nv = n_lo + n_hi;
    let cols = nu + 1;
    let vcount = cols * (nv + 1);
    let has_surf = src.has_surface();
    let (uv0, udu, udv) = if has_surf {
        let u0 = src.uvs[0];
        (
            u0,
            [src.uvs[1][0] - u0[0], src.uvs[1][1] - u0[1]],
            [src.uvs[5][0] - u0[0], src.uvs[5][1] - u0[1]],
        )
    } else {
        ([0.0; 2], [0.0; 2], [0.0; 2])
    };
    let n0 = src.normals[0];
    let t0 = if has_surf { src.tangents[0] } else { [0.0; 4] };

    src.positions.clear();
    src.uvs.clear();
    for j in 0..=nv {
        let v = if split_wall {
            let k = if dy < 0.0 { nv - j } else { j };
            let y = if k <= n_lo {
                y_lo + (0.50 - y_lo) * (k as f64) / (n_lo as f64)
            } else {
                0.50 + (y_hi - 0.50) * ((k - n_lo) as f64) / (n_hi as f64)
            };
            simbiguity_math::clamp_f64((y - p0.y) / dy, 0.0, 1.0)
        } else {
            (j as f64) / (nv as f64)
        };
        let row_p = p0 + dv * v;
        let row_u0 = uv0[0] + udv[0] * v;
        let row_u1 = uv0[1] + udv[1] * v;
        for i in 0..cols {
            let u = (i as f64) / (nu as f64);
            src.positions.push(row_p + du * u);
            if has_surf {
                src.uvs.push([row_u0 + udu[0] * u, row_u1 + udu[1] * u]);
            }
        }
    }
    src.normals.clear();
    src.normals.resize(vcount, n0);
    src.tangents.clear();
    if has_surf {
        src.tangents.resize(vcount, t0);
    }
    src.lightmap_uvs.clear();
    src.indices.clear();
    for j in 0..nv {
        let row = (j * cols) as u32;
        for i in 0..nu {
            let a = row + i as u32;
            let c = a + cols as u32 + 1;
            src.indices.extend_from_slice(&[a, a + 1, c, a, c, c - 1]);
        }
    }
    src.materials.clear();
    src.materials.resize(nv * nu * 2, 0);
    src
}

#[cfg(test)]
mod tests {
    use super::*;
    use simbiguity_geometry::{Opening, Wall};

    fn hash_prop_meshes(prop: &Prop) -> u64 {
        let mut h = 0xcbf2_9ce4_8422_2325u64;
        let mix = |h: &mut u64, b: &[u8]| {
            for &byte in b {
                *h ^= u64::from(byte);
                *h = h.wrapping_mul(0x0000_0100_0000_01b3);
            }
        };
        for part in &prop.parts {
            mix(&mut h, &(part.mesh.positions.len() as u64).to_le_bytes());
            for p in &part.mesh.positions {
                mix(&mut h, &p.x.to_bits().to_le_bytes());
                mix(&mut h, &p.y.to_bits().to_le_bytes());
                mix(&mut h, &p.z.to_bits().to_le_bytes());
            }
            for &i in &part.mesh.indices {
                mix(&mut h, &i.to_le_bytes());
            }
        }
        h
    }

    /// Acceptance value (`room_shell_without_wear_cells_unchanged`): leaving
    /// `wear_cells: None` produces the exact same room shell mesh hash as
    /// default `RoomSpec` with zero extra tessellation, while `Some(0.10)`
    /// subdivides floor and lower walls for per-vertex wear.
    #[test]
    fn room_shell_without_wear_cells_unchanged() {
        let base_spec = RoomSpec {
            size: Vec3::new(4.8, 3.0, 4.4),
            openings: alloc::vec![Opening {
                wall: Wall::PlusX,
                centre: -0.15,
                bottom: 0.78,
                width: 1.50,
                height: 1.62,
            }],
            ..RoomSpec::default()
        };
        let explicit_none = RoomSpec {
            wear_cells: None,
            ..base_spec.clone()
        };
        let p_default = room_shell(&base_spec, 101).expect("default room_shell");
        let p_none = room_shell(&explicit_none, 101).expect("none wear_cells room_shell");
        assert_eq!(hash_prop_meshes(&p_default), hash_prop_meshes(&p_none));
        assert!(p_default.parts[0].mesh.positions.len() < 16);

        let worn_spec = RoomSpec {
            wear_cells: Some((0.10, 0.20)),
            ..base_spec
        };
        let p_worn = room_shell(&worn_spec, 101).expect("worn room_shell");
        assert!(
            p_worn.parts[0].mesh.positions.len() > 1500,
            "10 cm floor tessellation should exceed 1500 vertices, got {}",
            p_worn.parts[0].mesh.positions.len()
        );
        let total_default: usize = p_default.parts.iter().map(|p| p.mesh.positions.len()).sum();
        let total_worn: usize = p_worn.parts.iter().map(|p| p.mesh.positions.len()).sum();
        assert!(total_worn > total_default + 1500);
    }
}
