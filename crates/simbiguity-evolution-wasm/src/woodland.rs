//! 3D woodland trunk and ground geometry built from `simbiguity_plants`.
//!
//! Tree trunk skeletons come from `simbiguity_plants::Plant` (Birch and Oak),
//! chained into continuous polylines and meshed smoothly with
//! `simbiguity_render::Mesh::tube`.

use std::vec;
use std::vec::Vec;

use simbiguity_math::float::{cos, sin};
use simbiguity_math::Vec3;
use simbiguity_plants::{BranchSegment, Plant, SpeciesKind};
use simbiguity_render::Mesh;

/// Placement specification for one tree trunk in the woodland glade.
#[derive(Debug, Clone, Copy)]
pub(crate) struct TrunkPlacement {
    /// World-space base position on the woodland floor.
    pub position: Vec3,
    /// Horizontal yaw rotation in radians.
    pub yaw: f64,
    /// Uniform scale applied to the grown plant skeleton.
    pub scale: f64,
    /// Botanical species (`Birch` or `Oak`).
    pub species: SpeciesKind,
    /// Which texture band (`0..6`) this trunk uses (all `0/1` in single-population
    /// presets; `0..6` from city to countryside in `Cline` mode).
    pub band: usize,
    /// Deme index (used in `Cline` mode) or drift line group index.
    pub group: usize,
}

/// Returns the woodland trunk layout for standard glade vs spatial cline view.
pub(crate) fn woodland_placements(is_cline: bool) -> Vec<TrunkPlacement> {
    if is_cline {
        // Twelve trunks arranged left-to-right from soot-blackened city (left)
        // to clean lichen countryside (right), staggered slightly in depth.
        let mut out = Vec::with_capacity(12);
        for i in 0..12 {
            let t = i as f64 / 11.0;
            let x = -5.2 + 10.4 * t;
            let z = if i % 2 == 0 { -0.3 } else { -1.35 };
            let band = (i / 2).min(5);
            out.push(TrunkPlacement {
                position: Vec3::new(x, 0.0, z),
                yaw: (i as f64) * 0.73,
                scale: 1.0 + 0.08 * ((i % 3) as f64),
                species: if i % 2 == 0 {
                    SpeciesKind::Birch
                } else {
                    SpeciesKind::Oak
                },
                band,
                group: i * 2,
            });
        }
        out
    } else {
        vec![
            // Four hero foreground trunks facing the camera so bark texture & moths read crisply.
            TrunkPlacement {
                position: Vec3::new(-1.65, 0.0, 0.75),
                yaw: 0.25,
                scale: 1.12,
                species: SpeciesKind::Birch,
                band: 0,
                group: 0,
            },
            TrunkPlacement {
                position: Vec3::new(-0.42, 0.0, 0.25),
                yaw: 1.05,
                scale: 1.18,
                species: SpeciesKind::Oak,
                band: 1,
                group: 1,
            },
            TrunkPlacement {
                position: Vec3::new(0.78, 0.0, 0.65),
                yaw: 2.2,
                scale: 1.10,
                species: SpeciesKind::Birch,
                band: 0,
                group: 2,
            },
            TrunkPlacement {
                position: Vec3::new(1.88, 0.0, 0.05),
                yaw: 0.75,
                scale: 1.15,
                species: SpeciesKind::Oak,
                band: 1,
                group: 3,
            },
            // Midground & background grove for atmospheric woodland depth.
            TrunkPlacement {
                position: Vec3::new(-2.85, 0.0, -0.95),
                yaw: 1.85,
                scale: 1.22,
                species: SpeciesKind::Oak,
                band: 1,
                group: 4,
            },
            TrunkPlacement {
                position: Vec3::new(-1.05, 0.0, -1.55),
                yaw: 0.45,
                scale: 1.18,
                species: SpeciesKind::Birch,
                band: 0,
                group: 5,
            },
            TrunkPlacement {
                position: Vec3::new(0.40, 0.0, -1.85),
                yaw: 2.85,
                scale: 1.24,
                species: SpeciesKind::Oak,
                band: 1,
                group: 6,
            },
            TrunkPlacement {
                position: Vec3::new(2.55, 0.0, -1.35),
                yaw: 1.35,
                scale: 1.16,
                species: SpeciesKind::Birch,
                band: 0,
                group: 7,
            },
        ]
    }
}

/// Collects the main stem (`order == 0`) polyline from `branches`, scaled to
/// woodland canopy height (`>= 4.4 m`).
fn build_stem_polyline(branches: &[BranchSegment], height_scale: f64, seed: u64) -> Vec<Vec3> {
    let mut stem_segs: Vec<&BranchSegment> = branches.iter().filter(|s| s.order == 0).collect();
    stem_segs.sort_by(|a, b| a.start.y.total_cmp(&b.start.y));

    let mut stem_path: Vec<Vec3> = Vec::new();
    for seg in &stem_segs {
        let p0 = Vec3::new(
            seg.start.x * height_scale * 0.45,
            seg.start.y * height_scale,
            seg.start.z * height_scale * 0.45,
        );
        let p1 = Vec3::new(
            seg.end.x * height_scale * 0.45,
            seg.end.y * height_scale,
            seg.end.z * height_scale * 0.45,
        );
        if stem_path.is_empty() {
            stem_path.push(p0);
        }
        let last = *stem_path.last().unwrap_or(&p0);
        if (p1 - last).length() > 0.05 {
            stem_path.push(p1);
        }
    }

    let top_y = stem_path.last().map_or(0.0, |p| p.y);
    if top_y < 4.4 {
        let base_top = stem_path.last().copied().unwrap_or(Vec3::ZERO);
        let steps = 4;
        for s in 1..=steps {
            let f = s as f64 / steps as f64;
            stem_path.push(Vec3::new(
                base_top.x + 0.04 * sin(f * 3.1 + seed as f64),
                top_y + (4.6 - top_y) * f,
                base_top.z + 0.03 * cos(f * 2.5 + seed as f64),
            ));
        }
    }
    stem_path
}

/// Appends upper primary boughs (`order == 1` above `2.1 m`) as continuous tubes.
fn append_primary_boughs(
    branches: &[BranchSegment],
    height_scale: f64,
    bough_r: f64,
    mesh: &mut Mesh,
) {
    let mut visited = vec![false; branches.len()];
    for (idx, seg) in branches.iter().enumerate() {
        if visited[idx] || seg.order != 1 || seg.start.y * height_scale < 2.1 {
            continue;
        }
        let parent_is_stem = seg
            .parent
            .and_then(|pid| branches.iter().find(|b| b.id == pid))
            .is_some_and(|p| p.order == 0);
        if !parent_is_stem {
            continue;
        }
        let mut chain = Vec::new();
        visited[idx] = true;
        chain.push(Vec3::new(
            seg.start.x * height_scale * 0.55,
            seg.start.y * height_scale,
            seg.start.z * height_scale * 0.55,
        ));
        chain.push(Vec3::new(
            seg.end.x * height_scale * 0.55,
            seg.end.y * height_scale,
            seg.end.z * height_scale * 0.55,
        ));
        let mut cur_id = seg.id;
        for _ in 0..8 {
            if let Some((next_idx, next_seg)) = branches
                .iter()
                .enumerate()
                .find(|&(j, b)| !visited[j] && b.order == 1 && b.parent == Some(cur_id))
            {
                visited[next_idx] = true;
                chain.push(Vec3::new(
                    next_seg.end.x * height_scale * 0.55,
                    next_seg.end.y * height_scale,
                    next_seg.end.z * height_scale * 0.55,
                ));
                cur_id = next_seg.id;
            } else {
                break;
            }
        }
        if chain.len() >= 2 {
            mesh.append(&Mesh::tube(&chain, bough_r, 8));
        }
    }
}

/// Grows a deterministic `simbiguity_plants::Plant` skeleton for `species` and
/// chains its trunk and primary boughs into continuous, seam-free `Mesh::tube`
/// polylines, returning the combined bark mesh plus main trunk segments for
/// moth placement.
pub(crate) fn build_tree_mesh(species: SpeciesKind, seed: u64) -> (Mesh, Vec<BranchSegment>) {
    let mut mesh = Mesh::default();
    let mut trunk_segments = Vec::new();
    let trunk_radius = if species == SpeciesKind::Oak {
        0.27
    } else {
        0.21
    };

    if let Ok(mut plant) = Plant::new(species.species(), seed) {
        let years = if species == SpeciesKind::Oak { 16 } else { 12 };
        let _ = plant.grow_years(years, Vec3::Y, &[]);

        let branches = plant.branches();
        let raw_max_y = branches
            .iter()
            .filter(|s| s.order <= 1)
            .map(|s| s.end.y)
            .fold(1.0_f64, f64::max);
        let height_scale = (4.6 / raw_max_y).clamp(0.85, 2.4);

        let stem_path = build_stem_polyline(branches, height_scale, seed);
        if stem_path.len() >= 2 {
            mesh.append(&Mesh::tube(&stem_path, trunk_radius, 14));
            for pair in stem_path.windows(2) {
                if pair[0].y >= 0.35 && pair[1].y <= 3.55 {
                    trunk_segments.push(BranchSegment {
                        id: trunk_segments.len(),
                        parent: None,
                        start: pair[0],
                        end: pair[1],
                        radius: trunk_radius,
                        radius_start: trunk_radius,
                        order: 0,
                        age_grown: 0,
                        exposure: 1.0,
                    });
                }
            }
        }

        append_primary_boughs(branches, height_scale, trunk_radius * 0.34, &mut mesh);
    }

    if trunk_segments.is_empty() {
        trunk_segments.push(BranchSegment {
            id: 0,
            parent: None,
            start: Vec3::new(0.0, 0.4, 0.0),
            end: Vec3::new(0.0, 3.4, 0.0),
            radius: trunk_radius,
            radius_start: trunk_radius,
            order: 0,
            age_grown: 0,
            exposure: 1.0,
        });
    }

    (mesh, trunk_segments)
}

/// Builds a mossy woodland ground plane (`22 × 22 m`) with UVs and tangents.
pub(crate) fn build_ground_mesh() -> Mesh {
    let half = 11.0_f32;
    let vertices = vec![
        -half, 0.0, -half, 0.0, 1.0, 0.0, -half, 0.0, half, 0.0, 1.0, 0.0, half, 0.0, half, 0.0,
        1.0, 0.0, half, 0.0, -half, 0.0, 1.0, 0.0,
    ];
    let surface = vec![
        0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 5.0, 1.0, 0.0, 0.0, 1.0, 5.0, 5.0, 1.0, 0.0, 0.0, 1.0,
        5.0, 0.0, 1.0, 0.0, 0.0, 1.0,
    ];
    let indices = vec![0, 1, 2, 0, 2, 3];
    Mesh {
        vertices,
        indices,
        surface,
    }
}
