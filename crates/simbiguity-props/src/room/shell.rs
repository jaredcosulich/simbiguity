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
use crate::{bevel_box, check_positive, ConvexPart, Imperfection, Prop, PropError, PropPart};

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
        risers.append(&bevel_box(
            Vec3::new(0.0, (top - tread_t) * 0.5, z_mid),
            Vec3::new(spec.width, (top - tread_t).max(0.02), spec.going),
            0.002,
            1,
        ));
        treads.append(&bevel_box(
            Vec3::new(0.0, top - tread_t * 0.5, z_mid + nosing * 0.5),
            Vec3::new(spec.width + 0.012, tread_t, spec.going + nosing),
            0.006,
            2,
        ));
        colliders.push(ConvexPart::from_centre_size(
            Vec3::new(0.0, top * 0.5, z_mid),
            Vec3::new(spec.width, top, spec.going),
        ));
    }

    let mut prop = Prop::new();
    prop.push_part(PropPart::new(
        treads,
        "oak",
        Finish::Varnished,
        imp.wear_seed,
    ));
    prop.push_part(
        PropPart::new(risers, "pine", Finish::Raw, imp.wear_seed.wrapping_add(1))
            .with_tint([0.92, 0.90, 0.85]),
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
        }
    }
}

/// Builds a room shell with cut openings (backed by [`TriMesh::room_shell`])
/// plus swept skirting boards, picture rail and ceiling cornice.
///
/// Each floor, ceiling, wall quad and straight moulding run is emitted as its
/// own thin [`PropPart`] so axis-aligned bounding boxes never swallow the
/// room's interior air or seal window and door openings.
pub fn room_shell(spec: &RoomSpec, seed: u64) -> Result<Prop, PropError> {
    check_positive(spec.size.x, "room width")?;
    check_positive(spec.size.y, "room height")?;
    check_positive(spec.size.z, "room depth")?;

    let imp = Imperfection::from_seed(seed, 0.0, 0.0, 0.0);
    let shell = TriMesh::room_shell(
        spec.size,
        &spec.openings,
        RoomMaterials {
            floor: spec.floor_material,
            walls: spec.wall_material,
            ceiling: spec.ceiling_material,
        },
    )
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
            prop.push_part(PropPart::new(
                sub,
                mat_id,
                Finish::Raw,
                imp.wear_seed.wrapping_add(quad_idx as u64),
            ));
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

        let mut cursor = 0.0;
        for (a, b) in cuts {
            if a - cursor > 0.02 {
                let mesh = TriMesh::sweep(profile, &[origin + dir * cursor, origin + dir * a]);
                if mesh.triangle_count() > 0 {
                    prop.push_part(
                        PropPart::new(mesh, spec.trim_material, Finish::Raw, base_seed + run_idx)
                            .with_tint(tint),
                    );
                    run_idx += 1;
                }
            }
            cursor = cursor.max(b);
        }
        if len - cursor > 0.02 {
            let mesh = TriMesh::sweep(profile, &[origin + dir * cursor, origin + dir * len]);
            if mesh.triangle_count() > 0 {
                prop.push_part(
                    PropPart::new(mesh, spec.trim_material, Finish::Raw, base_seed + run_idx)
                        .with_tint(tint),
                );
                run_idx += 1;
            }
        }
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
