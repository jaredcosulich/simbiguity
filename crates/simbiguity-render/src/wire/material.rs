//! PBR [`Material`] wire codec.

use crate::scene::{Maps, Material, Shading, Subsurface};

use super::codec::{BufReader, BufWriter};
use super::WireError;

#[inline(never)]
pub(crate) fn write_material(enc: &mut BufWriter<'_>, m: &Material) {
    for c in m.color {
        enc.f32(c);
    }
    enc.f32(m.alpha);
    enc.f32(m.emissive);
    enc.u8(match m.shading {
        Shading::Unlit => 0,
        Shading::Lit => 1,
        Shading::Glow => 2,
        Shading::Pbr => 3,
    });
    enc.f32(m.roughness);
    enc.f32(m.metallic);

    enc.opt_tex(m.maps.albedo);
    enc.opt_tex(m.maps.metal_rough);
    enc.opt_tex(m.maps.normal);
    enc.opt_tex(m.maps.height);
    enc.f32(m.maps.uv_scale[0]);
    enc.f32(m.maps.uv_scale[1]);
    enc.f32(m.maps.uv_offset[0]);
    enc.f32(m.maps.uv_offset[1]);
    enc.f32(m.maps.normal_strength);
    enc.f32(m.maps.parallax_scale);
    enc.bool(m.maps.triplanar);
    enc.f32(m.maps.triplanar_scale);
    enc.bool(m.maps.packed_surface);
    enc.f32(m.maps.detail_scale);
    enc.f32(m.maps.detail_strength);
    enc.f32(m.maps.macro_variation);
    enc.u8(m.maps.stochastic);
    enc.bool(m.maps.terrain_splat);

    enc.f32(m.transmission);
    enc.f32(m.ior);
    for c in m.attenuation_color {
        enc.f32(c);
    }
    enc.f32(m.attenuation_distance);
    enc.f32(m.dispersion);
    enc.f32(m.clearcoat);
    enc.f32(m.clearcoat_roughness);
    for c in m.sheen_color {
        enc.f32(c);
    }
    enc.f32(m.sheen_roughness);
    enc.f32(m.anisotropy);
    enc.f32(m.anisotropy_rotation);
    enc.bool(m.multiscatter);
    enc.opt_tex(m.fresnel_lut);
    enc.f32(m.film_thickness_nm);
    enc.f32(m.film_max_thickness_nm);
    enc.f32(m.film_variation_nm);
    enc.opt_tex(m.film_thickness_map);
    enc.f32(m.film_ior);
    for c in m.subsurface.mfp {
        enc.f32(c);
    }
    enc.f32(m.subsurface.scale);
    for c in m.subsurface.single_scatter_albedo {
        enc.f32(c);
    }
    enc.f32(m.subsurface.g);
    enc.f32(m.thickness);
    enc.f32(m.transmission_diffuse);
    for c in m.snow {
        enc.f32(c);
    }
    enc.f32(m.alpha_cutoff);
    enc.bool(m.double_sided);
}

fn read_maps(dec: &mut BufReader<'_>) -> Result<Maps, WireError> {
    Ok(Maps {
        albedo: dec.opt_tex()?,
        metal_rough: dec.opt_tex()?,
        normal: dec.opt_tex()?,
        height: dec.opt_tex()?,
        uv_scale: [dec.f32()?, dec.f32()?],
        uv_offset: [dec.f32()?, dec.f32()?],
        normal_strength: dec.f32()?,
        parallax_scale: dec.f32()?,
        triplanar: dec.bool()?,
        triplanar_scale: dec.f32()?,
        packed_surface: dec.bool()?,
        detail_scale: dec.f32()?,
        detail_strength: dec.f32()?,
        macro_variation: dec.f32()?,
        stochastic: dec.u8()?,
        terrain_splat: dec.bool()?,
    })
}

pub(crate) fn read_material(dec: &mut BufReader<'_>) -> Result<Material, WireError> {
    let color = [dec.f32()?, dec.f32()?, dec.f32()?];
    let alpha = dec.f32()?;
    let emissive = dec.f32()?;
    let sh_tag = dec.u8()?;
    let shading = match sh_tag {
        0 => Shading::Unlit,
        1 => Shading::Lit,
        2 => Shading::Glow,
        3 => Shading::Pbr,
        _ => {
            return Err(WireError::BadTag {
                tag: sh_tag,
                at: dec.pos.saturating_sub(1),
            })
        }
    };
    let mut mat = Material::lit(color);
    mat.alpha = alpha;
    mat.emissive = emissive;
    mat.shading = shading;
    mat.roughness = dec.f32()?;
    mat.metallic = dec.f32()?;
    mat.maps = read_maps(dec)?;
    mat.transmission = dec.f32()?;
    mat.ior = dec.f32()?;
    mat.attenuation_color = [dec.f32()?, dec.f32()?, dec.f32()?];
    mat.attenuation_distance = dec.f32()?;
    mat.dispersion = dec.f32()?;
    mat.clearcoat = dec.f32()?;
    mat.clearcoat_roughness = dec.f32()?;
    mat.sheen_color = [dec.f32()?, dec.f32()?, dec.f32()?];
    mat.sheen_roughness = dec.f32()?;
    mat.anisotropy = dec.f32()?;
    mat.anisotropy_rotation = dec.f32()?;
    mat.multiscatter = dec.bool()?;
    mat.fresnel_lut = dec.opt_tex()?;
    mat.film_thickness_nm = dec.f32()?;
    mat.film_max_thickness_nm = dec.f32()?;
    mat.film_variation_nm = dec.f32()?;
    mat.film_thickness_map = dec.opt_tex()?;
    mat.film_ior = dec.f32()?;
    mat.subsurface = Subsurface {
        mfp: [dec.f32()?, dec.f32()?, dec.f32()?],
        scale: dec.f32()?,
        single_scatter_albedo: [dec.f32()?, dec.f32()?, dec.f32()?],
        g: dec.f32()?,
    };
    mat.thickness = dec.f32()?;
    mat.transmission_diffuse = dec.f32()?;
    mat.snow = [dec.f32()?, dec.f32()?, dec.f32()?, dec.f32()?];
    mat.alpha_cutoff = dec.f32()?;
    mat.double_sided = dec.bool()?;
    Ok(mat)
}
