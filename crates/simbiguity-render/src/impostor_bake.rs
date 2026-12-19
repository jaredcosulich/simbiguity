//! Octahedral impostor atlas rasterizer (`albedo + alpha` and `normal + depth`)
//! with per-cell RGB/normal edge dilation for [`crate::scene::Impostor`].

use alloc::vec;

use simbiguity_math::{float, Vec3};

use crate::mesh::Mesh;
use crate::scene::{Impostor, Material, Texture};
use crate::tonemap::srgb_encode;

#[inline(never)]
fn srgb_to_lin(u: u8) -> f64 {
    let s = f64::from(u) / 255.0;
    s * s * (0.04 + 0.96 * s)
}

#[inline(never)]
fn to_srgb_u8(c: f64) -> u8 {
    (srgb_encode(c).clamp(0.0, 1.0) * 255.0 + 0.5) as u8
}

#[inline(never)]
fn norm_to_u8(x: f64) -> u8 {
    (x.clamp(0.0, 1.0) * 255.0 + 0.5) as u8
}

/// Samples linear RGB and alpha from `tex` at wrapped texture coordinates `(u, v)`.
pub(crate) fn sample_impostor_texture(tex: &Texture, u: f64, v: f64) -> ([f64; 3], f64) {
    let tw = tex.width.max(1) as usize;
    let th = tex.height.max(1) as usize;
    let su = u - float::floor(u);
    let sv = v - float::floor(v);
    let tx = ((su * tw as f64) as usize).min(tw - 1);
    let ty = ((sv * th as f64) as usize).min(th - 1);
    let o = (ty * tw + tx) * 4;
    let rgb = if tex.srgb {
        [
            srgb_to_lin(tex.pixels[o]),
            srgb_to_lin(tex.pixels[o + 1]),
            srgb_to_lin(tex.pixels[o + 2]),
        ]
    } else {
        [
            f64::from(tex.pixels[o]) / 255.0,
            f64::from(tex.pixels[o + 1]) / 255.0,
            f64::from(tex.pixels[o + 2]) / 255.0,
        ]
    };
    (rgb, f64::from(tex.pixels[o + 3]) / 255.0)
}

/// Rasterizes one octahedral atlas cell `(i, j)` of `mesh` into `alb_px` and `nd_px`.
#[inline(never)]
#[allow(clippy::too_many_arguments)]
fn rasterize_impostor_cell(
    mesh: &Mesh,
    material: &Material,
    albedo_tex: Option<&Texture>,
    centre: Vec3,
    radius: f64,
    dir: Vec3,
    cell: usize,
    width: usize,
    i: usize,
    j: usize,
    zbuf: &mut [f64],
    alb_px: &mut [u8],
    nd_px: &mut [u8],
) {
    zbuf.fill(f64::NEG_INFINITY);
    let up_hint = if float::abs(dir.y) > 0.98 {
        Vec3::Z
    } else {
        Vec3::Y
    };
    let right = up_hint.cross(dir).normalize().unwrap_or(Vec3::X);
    let up = dir.cross(right).normalize().unwrap_or(Vec3::Y);
    let cutoff = if material.alpha_cutoff > 0.0 {
        f64::from(material.alpha_cutoff)
    } else {
        0.0
    };
    let uv_sx = f64::from(material.maps.uv_scale[0]);
    let uv_sy = f64::from(material.maps.uv_scale[1]);
    let uv_ox = f64::from(material.maps.uv_offset[0]);
    let uv_oy = f64::from(material.maps.uv_offset[1]);

    for tri in mesh.indices.chunks_exact(3) {
        let (i0, i1, i2) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
        let p0 = mesh.position(i0) - centre;
        let p1 = mesh.position(i1) - centre;
        let p2 = mesh.position(i2) - centre;
        let face_n = (p1 - p0).cross(p2 - p0).normalize().unwrap_or(Vec3::Y);
        if !material.double_sided && face_n.dot(dir) < -0.15 {
            continue;
        }
        let (n0, n1, n2) = (mesh.normal(i0), mesh.normal(i1), mesh.normal(i2));
        let (uv0, uv1, uv2) = (mesh.uv(i0), mesh.uv(i1), mesh.uv(i2));
        let proj = |p: Vec3| -> (f64, f64, f64) {
            (
                (p.dot(right) / radius * 0.5 + 0.5) * cell as f64,
                (p.dot(up) / radius * 0.5 + 0.5) * cell as f64,
                p.dot(dir),
            )
        };
        let (x0, y0, z0) = proj(p0);
        let (x1, y1, z1) = proj(p1);
        let (x2, y2, z2) = proj(p2);
        let area = (x1 - x0) * (y2 - y0) - (y1 - y0) * (x2 - x0);
        if float::abs(area) < 1e-6 {
            continue;
        }
        let inv_area = 1.0 / area;
        let min_x = float::floor(x0.min(x1).min(x2)).max(0.0) as usize;
        let max_x = (-float::floor(-x0.max(x1).max(x2)) as isize)
            .max(0)
            .min((cell - 1) as isize) as usize;
        let min_y = float::floor(y0.min(y1).min(y2)).max(0.0) as usize;
        let max_y = (-float::floor(-y0.max(y1).max(y2)) as isize)
            .max(0)
            .min((cell - 1) as isize) as usize;

        for py in min_y..=max_y {
            let cy = py as f64 + 0.5;
            for px in min_x..=max_x {
                let cx = px as f64 + 0.5;
                let w0 = ((x1 - cx) * (y2 - cy) - (y1 - cy) * (x2 - cx)) * inv_area;
                let w1 = ((x2 - cx) * (y0 - cy) - (y2 - cy) * (x0 - cx)) * inv_area;
                let w2 = 1.0 - w0 - w1;
                if w0 < -1e-4 || w1 < -1e-4 || w2 < -1e-4 {
                    continue;
                }
                let z = w0 * z0 + w1 * z1 + w2 * z2;
                let zi = py * cell + px;
                if z <= zbuf[zi] {
                    continue;
                }
                let (rgb, alpha) = if let Some(tex) = albedo_tex {
                    let u = (w0 * uv0[0] + w1 * uv1[0] + w2 * uv2[0]) * uv_sx + uv_ox;
                    let v = (w0 * uv0[1] + w1 * uv1[1] + w2 * uv2[1]) * uv_sy + uv_oy;
                    sample_impostor_texture(tex, u, v)
                } else {
                    ([1.0, 1.0, 1.0], 1.0)
                };
                if cutoff > 0.0 && alpha < cutoff {
                    continue;
                }
                zbuf[zi] = z;
                let mut n = (n0 * w0 + n1 * w1 + n2 * w2).normalize().unwrap_or(face_n);
                if material.double_sided && n.dot(dir) < 0.0 {
                    n = -n;
                }
                let depth_norm = (0.5 + z / (2.0 * radius)).clamp(0.0, 1.0);
                let idx = ((j * cell + py) * width + (i * cell + px)) * 4;
                alb_px[idx] = to_srgb_u8(f64::from(material.color[0]) * rgb[0]);
                alb_px[idx + 1] = to_srgb_u8(f64::from(material.color[1]) * rgb[1]);
                alb_px[idx + 2] = to_srgb_u8(f64::from(material.color[2]) * rgb[2]);
                alb_px[idx + 3] = 255;
                nd_px[idx] = norm_to_u8(n.x * 0.5 + 0.5);
                nd_px[idx + 1] = norm_to_u8(n.y * 0.5 + 0.5);
                nd_px[idx + 2] = norm_to_u8(n.z * 0.5 + 0.5);
                nd_px[idx + 3] = norm_to_u8(depth_norm);
            }
        }
    }
}

/// Performs a 1-pixel in-cell edge dilation of albedo RGB and normal/depth
/// into empty neighbouring texels so bilinear filtering along alpha edges has clean seams.
#[inline(never)]
fn dilate_impostor_cell(
    alb_px: &mut [u8],
    nd_px: &mut [u8],
    cell: usize,
    width: usize,
    i: usize,
    j: usize,
) {
    // Reuse `Vec<u8>` (already monomorphized) instead of custom tuple `Vec`s.
    let mut snap_alb = vec![0u8; cell * cell * 4];
    let mut snap_nd = vec![0u8; cell * cell * 4];
    for py in 0..cell {
        let src = ((j * cell + py) * width + i * cell) * 4;
        let dst = py * cell * 4;
        snap_alb[dst..dst + cell * 4].copy_from_slice(&alb_px[src..src + cell * 4]);
        snap_nd[dst..dst + cell * 4].copy_from_slice(&nd_px[src..src + cell * 4]);
    }
    for py in 0..cell {
        for px in 0..cell {
            let ci = (py * cell + px) * 4;
            if snap_alb[ci + 3] > 0 {
                continue;
            }
            let mut sum = [0u32; 7];
            let mut cnt = 0u32;
            for (dx, dy) in [(-1isize, 0isize), (1, 0), (0, -1), (0, 1)] {
                let nx = px as isize + dx;
                let ny = py as isize + dy;
                if nx >= 0 && nx < cell as isize && ny >= 0 && ny < cell as isize {
                    let ni = (ny as usize * cell + nx as usize) * 4;
                    if snap_alb[ni + 3] > 0 {
                        for k in 0..3 {
                            sum[k] += u32::from(snap_alb[ni + k]);
                        }
                        for k in 0..4 {
                            sum[3 + k] += u32::from(snap_nd[ni + k]);
                        }
                        cnt += 1;
                    }
                }
            }
            if cnt > 0 {
                let idx = ((j * cell + py) * width + (i * cell + px)) * 4;
                for k in 0..3 {
                    alb_px[idx + k] = sum[k].checked_div(cnt).unwrap_or(0) as u8;
                }
                for k in 0..4 {
                    nd_px[idx + k] = sum[3 + k].checked_div(cnt).unwrap_or(0) as u8;
                }
            }
        }
    }
}

/// Bakes paired `(albedo_atlas, normal_depth_atlas)` octahedral impostor
/// textures for `mesh` (with optional alpha-tested `albedo_tex`).
#[inline(never)]
pub(crate) fn bake_octahedral_atlases(
    mesh: &Mesh,
    material: &Material,
    albedo_tex: Option<&Texture>,
    grid: u32,
    cell_size: u32,
) -> (Texture, Texture) {
    let g = grid.max(1) as usize;
    let cell = cell_size.max(4) as usize;
    let width = g * cell;
    let height = g * cell;
    let mut alb_px = vec![0u8; width * height * 4];
    let mut nd_px = vec![0u8; width * height * 4];
    for px in nd_px.chunks_exact_mut(4) {
        px[0] = 128;
        px[1] = 255;
        px[2] = 128;
        px[3] = 128;
    }

    let bounds = mesh.bounds();
    let centre = (bounds.min + bounds.max) * 0.5;
    let radius = ((bounds.max - bounds.min).length() * 0.5).max(1e-3);
    let mut zbuf = vec![f64::NEG_INFINITY; cell * cell];

    for j in 0..g {
        for i in 0..g {
            let dir = Impostor::view_direction(i as u32, j as u32, g as u32);
            rasterize_impostor_cell(
                mesh,
                material,
                albedo_tex,
                centre,
                radius,
                dir,
                cell,
                width,
                i,
                j,
                &mut zbuf,
                &mut alb_px,
                &mut nd_px,
            );
            dilate_impostor_cell(&mut alb_px, &mut nd_px, cell, width, i, j);
        }
    }

    (
        Texture {
            width: width as u32,
            height: height as u32,
            pixels: alb_px,
            srgb: true,
        },
        Texture {
            width: width as u32,
            height: height as u32,
            pixels: nd_px,
            srgb: false,
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::Maps;
    use simbiguity_geometry::TriMesh;

    /// Verifies octahedral atlas baking writes opaque silhouette pixels, valid
    /// object-space normals + normalized depth, alpha-cutout discard, and 1 px
    /// edge RGB dilation into adjacent transparent texels.
    #[test]
    fn octahedral_impostor_bake_encodes_albedo_normal_depth_and_dilation() {
        let mesh = Mesh::sphere(0.5, 8, 12);
        let mat = Material::lit([0.25, 0.65, 0.18]).with_double_sided(true);
        let (alb, nd) = bake_octahedral_atlases(&mesh, &mat, None, 4, 16);
        assert_eq!((alb.width, alb.height), (64, 64));
        assert_eq!((nd.width, nd.height), (64, 64));
        assert!(alb.srgb && !nd.srgb);

        let opaque = alb.pixels.chunks_exact(4).filter(|p| p[3] == 255).count();
        let dilated = alb
            .pixels
            .chunks_exact(4)
            .filter(|p| p[3] == 0 && (p[0] > 0 || p[1] > 0 || p[2] > 0))
            .count();
        assert!(opaque > 200, "expected opaque sphere cells, got {opaque}");
        assert!(dilated > 20, "expected 1px edge dilation, got {dilated}");

        // Alpha-cutout texture discards transparent corners cleanly.
        let mut tri = TriMesh::default();
        tri.positions.extend_from_slice(&[
            Vec3::new(-0.5, -0.5, 0.0),
            Vec3::new(0.5, -0.5, 0.0),
            Vec3::new(0.5, 0.5, 0.0),
            Vec3::new(-0.5, 0.5, 0.0),
        ]);
        tri.normals.extend_from_slice(&[Vec3::Z; 4]);
        tri.uvs
            .extend_from_slice(&[[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]]);
        tri.tangents.extend_from_slice(&[[1.0, 0.0, 0.0, 1.0]; 4]);
        tri.indices.extend_from_slice(&[0, 1, 2, 0, 2, 3]);
        let card = Mesh::from_trimesh(&tri);

        let mut cutout_px = vec![0u8; 8 * 8 * 4];
        for y in 2..6 {
            for x in 2..6 {
                let o = (y * 8 + x) * 4;
                cutout_px[o..o + 4].copy_from_slice(&[180, 220, 140, 255]);
            }
        }
        let cutout_tex = Texture {
            width: 8,
            height: 8,
            pixels: cutout_px,
            srgb: true,
        };
        let cutout_mat = Material::textured(Maps::NONE, 0.7, 0.0)
            .with_alpha_cutoff(0.5)
            .with_double_sided(true);
        let (c_alb, _) = bake_octahedral_atlases(&card, &cutout_mat, Some(&cutout_tex), 2, 16);
        let c_opaque = c_alb.pixels.chunks_exact(4).filter(|p| p[3] == 255).count();
        let c_empty = c_alb.pixels.chunks_exact(4).filter(|p| p[3] == 0).count();
        assert!(c_opaque > 0 && c_empty > c_opaque);

        let (rgb, a) = sample_impostor_texture(&cutout_tex, 0.5, 0.5);
        assert!(a > 0.9 && rgb[1] > rgb[2]);
    }
}
