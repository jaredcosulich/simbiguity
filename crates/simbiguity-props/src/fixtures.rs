//! Architectural lighting and service fixtures: ceiling pendant, brass desk
//! lamp, wall light switch, twin power socket and ribbed cast-iron radiator.

use simbiguity_geometry::{Transform, TriMesh};
use simbiguity_materials::Finish;
use simbiguity_math::{Quat, Vec3};

use crate::{bevel_box, check_positive, ConvexPart, Imperfection, Prop, PropError, PropPart};

/// A ceiling pendant lamp hanging down from `y = 0` (ceiling rose) to
/// `y = -drop_length`, with a brass ceiling rose, down-rod, turned gallery,
/// linen drum shade and warm bulb.
///
/// When `lit` is `true`, the bulb and drum shade carry emissive values suitable
/// for evening lamplight scenes; when `false`, both are unlit solids.
pub fn pendant(drop_length: f64, lit: bool, seed: u64) -> Result<Prop, PropError> {
    check_positive(drop_length, "pendant drop length")?;
    if drop_length < 0.18 {
        return Err(PropError::InvalidDimension("pendant drop too short"));
    }

    let imp = Imperfection::from_seed(seed, 0.0, 0.0, 0.0);
    let shade_h = 0.22;
    let shade_r_top = 0.17;
    let shade_r_bot = 0.21;
    let shade_centre_y = -drop_length + shade_h * 0.5;

    let mut brass = TriMesh::default();
    // Turned ceiling rose sitting flush against y = 0.
    brass.append(&TriMesh::lathe(
        &[
            [0.0, -0.040],
            [0.018, -0.040],
            [0.024, -0.025],
            [0.062, -0.016],
            [0.068, 0.0],
            [0.0, 0.0],
        ],
        16,
    ));
    // Slender brass suspension rod touching the ceiling rose and lamp gallery.
    let rod_len = (drop_length - shade_h * 0.45).max(0.05);
    brass.append(
        &TriMesh::cylinder(0.007, rod_len, 10).transformed(&Transform::from_position(Vec3::new(
            0.0,
            -rod_len * 0.5,
            0.0,
        ))),
    );
    // Lamp gallery collar + spider arms connecting rod to shade rim.
    let gallery_y = shade_centre_y + shade_h * 0.24;
    brass.append(
        &TriMesh::lathe(
            &[
                [0.0, -0.028],
                [0.028, -0.028],
                [0.032, 0.0],
                [0.020, 0.028],
                [0.0, 0.028],
            ],
            14,
        )
        .transformed(&Transform::from_position(Vec3::new(0.0, gallery_y, 0.0))),
    );
    for k in 0..3 {
        let ang = core::f64::consts::TAU * (k as f64) / 3.0;
        let arm = bevel_box(
            Vec3::new(shade_r_top * 0.5, 0.0, 0.0),
            Vec3::new(shade_r_top, 0.006, 0.006),
            0.001,
            2,
        )
        .transformed(&Transform {
            position: Vec3::new(0.0, gallery_y + 0.02, 0.0),
            rotation: Quat::from_axis_angle(Vec3::Y, ang),
            ..Transform::IDENTITY
        });
        brass.append(&arm);
    }

    // Thick-walled lathed drum shade (both outer and inner walls so it is solid).
    let wall = 0.006;
    let y0 = shade_centre_y - shade_h * 0.5;
    let y1 = shade_centre_y + shade_h * 0.5;
    let shade = TriMesh::lathe(
        &[
            [shade_r_bot - wall, y0],
            [shade_r_bot, y0],
            [shade_r_top, y1],
            [shade_r_top - wall, y1],
            [shade_r_bot - wall, y0],
        ],
        24,
    );

    // Bulb tucked inside the shade.
    let bulb = TriMesh::sphere(0.038, 10, 14).transformed(&Transform::from_position(Vec3::new(
        0.0,
        shade_centre_y - 0.01,
        0.0,
    )));

    let mut prop = Prop::new();
    prop.push_part(PropPart::new(
        brass,
        "brass",
        Finish::Polished,
        imp.wear_seed,
    ));
    prop.push_part(
        PropPart::new(shade, "linen", Finish::Raw, imp.wear_seed.wrapping_add(3))
            .with_tint(if lit {
                [0.98, 0.88, 0.68]
            } else {
                [0.90, 0.86, 0.78]
            })
            .with_emissive(if lit { 3.5 } else { 0.0 }),
    );
    prop.push_part(
        PropPart::new(
            bulb,
            "frosted-glass",
            Finish::Raw,
            imp.wear_seed.wrapping_add(5),
        )
        .with_tint([1.0, 0.90, 0.70])
        .with_emissive(if lit { 18.0 } else { 0.0 }),
    );
    prop.push_collider(ConvexPart::from_centre_size(
        Vec3::new(0.0, shade_centre_y, 0.0),
        Vec3::new(shade_r_bot * 2.0, shade_h, shade_r_bot * 2.0),
    ));
    Ok(prop)
}

/// Desk lamp shade material.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeskLampShade {
    /// Linen shade
    Linen,
    /// Green cased glass shade
    GreenCasedGlass,
}

/// Specification for [`desk_lamp_with`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DeskLampSpec {
    /// Shade material and profile.
    pub shade: DeskLampShade,
    /// Whether the bulb and shade are illuminated.
    pub lit: bool,
}

impl Default for DeskLampSpec {
    fn default() -> DeskLampSpec {
        DeskLampSpec {
            shade: DeskLampShade::Linen,
            lit: false,
        }
    }
}

/// A turned brass desk lamp resting on `y = 0` (height ~0.46 m) with weighted
/// foot, turned column, linen shade and warm bulb.
pub fn desk_lamp(lit: bool, seed: u64) -> Prop {
    desk_lamp_with(
        DeskLampSpec {
            shade: DeskLampShade::Linen,
            lit,
        },
        seed,
    )
}

/// A turned brass desk lamp resting on `y = 0` (height ~0.46 m) built from
/// `spec`, choosing either the classic linen drum shade or a period green
/// cased-glass banker's reading shade.
pub fn desk_lamp_with(spec: DeskLampSpec, seed: u64) -> Prop {
    let lit = spec.lit;
    let imp = Imperfection::from_seed(seed, 0.05, 0.008, 0.0);

    // Turned brass base + stem + finial up to y = 0.465.
    let brass = TriMesh::lathe(
        &[
            [0.0, 0.0],
            [0.088, 0.0],
            [0.088, 0.012],
            [0.072, 0.026],
            [0.044, 0.046],
            [0.022, 0.068],
            [0.014, 0.095],
            [0.012, 0.240],
            [0.024, 0.260],
            [0.016, 0.285],
            [0.012, 0.445],
            [0.018, 0.455],
            [0.0, 0.468],
        ],
        18,
    );

    let (shade, shade_mat, shade_finish, shade_tint, shade_emissive) = match spec.shade {
        DeskLampShade::Linen => (
            // Lathed thick linen shade around y = 0.26..0.44 (byte-identical to original desk_lamp).
            TriMesh::lathe(
                &[
                    [0.125, 0.265],
                    [0.132, 0.265],
                    [0.086, 0.440],
                    [0.080, 0.440],
                    [0.125, 0.265],
                ],
                22,
            ),
            "linen",
            Finish::Raw,
            if lit {
                [1.0, 0.87, 0.64]
            } else {
                [0.90, 0.86, 0.78]
            },
            if lit { 4.2 } else { 0.0 },
        ),
        DeskLampShade::GreenCasedGlass => (
            // Period flared emerald cased-glass reading shade with rolled lower rim.
            TriMesh::lathe(
                &[
                    [0.132, 0.268],
                    [0.140, 0.272],
                    [0.128, 0.340],
                    [0.092, 0.415],
                    [0.044, 0.438],
                    [0.038, 0.436],
                    [0.085, 0.410],
                    [0.120, 0.338],
                    [0.132, 0.268],
                ],
                22,
            ),
            "glass",
            Finish::Polished,
            if lit {
                [0.24, 0.78, 0.34]
            } else {
                [0.07, 0.34, 0.14]
            },
            if lit { 3.6 } else { 0.0 },
        ),
    };

    let bulb = TriMesh::sphere(0.028, 8, 12)
        .transformed(&Transform::from_position(Vec3::new(0.0, 0.34, 0.0)));

    let mut prop = Prop::new();
    prop.push_part(PropPart::new(
        brass,
        "brass",
        Finish::Polished,
        imp.wear_seed,
    ));
    prop.push_part(
        PropPart::new(
            shade,
            shade_mat,
            shade_finish,
            imp.wear_seed.wrapping_add(2),
        )
        .with_tint(shade_tint)
        .with_emissive(shade_emissive),
    );
    prop.push_part(
        PropPart::new(
            bulb,
            "frosted-glass",
            Finish::Raw,
            imp.wear_seed.wrapping_add(4),
        )
        .with_tint([1.0, 0.90, 0.68])
        .with_emissive(if lit { 16.0 } else { 0.0 }),
    );
    prop.push_collider(ConvexPart::from_centre_size(
        Vec3::new(0.0, 0.23, 0.0),
        Vec3::new(0.26, 0.46, 0.26),
    ));
    prop
}

/// A wall light switch plate (86 × 86 mm) mounted flush against `z = 0` and
/// projecting into `+Z`, with a bevelled brass faceplate and toggle rocker.
pub fn light_switch(seed: u64) -> Prop {
    let imp = Imperfection::from_seed(seed, 0.0, 0.0, 0.0);
    let mut brass = bevel_box(
        Vec3::new(0.0, 0.0, 0.0045),
        Vec3::new(0.086, 0.086, 0.009),
        0.002,
        2,
    );
    // Small brass toggle collar & tilted toggle lever.
    brass.append(
        &TriMesh::bevelled_cylinder(0.009, 0.006, 0.001, 10, 2).transformed(&Transform {
            position: Vec3::new(0.0, 0.0, 0.010),
            rotation: Quat::from_axis_angle(Vec3::X, core::f64::consts::FRAC_PI_2),
            ..Transform::IDENTITY
        }),
    );
    brass.append(
        &bevel_box(
            Vec3::new(0.0, 0.003, 0.018),
            Vec3::new(0.008, 0.018, 0.014),
            0.0015,
            2,
        )
        .transformed(&Transform {
            position: Vec3::ZERO,
            rotation: Quat::from_axis_angle(Vec3::X, -0.22),
            ..Transform::IDENTITY
        }),
    );

    let mut prop = Prop::new();
    prop.push_part(PropPart::new(
        brass,
        "brass",
        Finish::Polished,
        imp.wear_seed,
    ));
    prop.push_collider(ConvexPart::from_centre_size(
        Vec3::new(0.0, 0.0, 0.010),
        Vec3::new(0.086, 0.086, 0.020),
    ));
    prop
}

/// A twin wall power socket (146 × 86 mm) mounted flush against `z = 0` and
/// projecting into `+Z`, with a bevelled brass plate and porcelain socket inserts.
pub fn power_socket(seed: u64) -> Prop {
    let imp = Imperfection::from_seed(seed, 0.0, 0.0, 0.0);
    let plate = bevel_box(
        Vec3::new(0.0, 0.0, 0.0045),
        Vec3::new(0.146, 0.086, 0.009),
        0.002,
        2,
    );
    let mut inserts = TriMesh::default();
    for sx in [-0.036, 0.036] {
        // Three rectangular pin apertures represented by dark slate/iron recess pads.
        inserts.append(&bevel_box(
            Vec3::new(sx, 0.012, 0.0095),
            Vec3::new(0.006, 0.010, 0.003),
            0.0005,
            1,
        ));
        inserts.append(&bevel_box(
            Vec3::new(sx - 0.012, -0.008, 0.0095),
            Vec3::new(0.009, 0.006, 0.003),
            0.0005,
            1,
        ));
        inserts.append(&bevel_box(
            Vec3::new(sx + 0.012, -0.008, 0.0095),
            Vec3::new(0.009, 0.006, 0.003),
            0.0005,
            1,
        ));
    }

    let mut prop = Prop::new();
    prop.push_part(PropPart::new(
        plate,
        "brass",
        Finish::Polished,
        imp.wear_seed,
    ));
    prop.push_part(PropPart::new(
        inserts,
        "cast-iron",
        Finish::Raw,
        imp.wear_seed.wrapping_add(1),
    ));
    prop.push_collider(ConvexPart::from_centre_size(
        Vec3::new(0.0, 0.0, 0.006),
        Vec3::new(0.146, 0.086, 0.012),
    ));
    prop
}

/// A period cast-iron column radiator resting on `y = 0` with `sections` ribbed
/// fins (centred in X), top/bottom manifold bosses, end feet and a turned brass
/// control valve on the `+X` end.
pub fn radiator(sections: usize, height: f64, seed: u64) -> Result<Prop, PropError> {
    check_positive(height, "radiator height")?;
    if sections < 3 || height < 0.35 || height > 1.2 {
        return Err(PropError::InvalidDimension(
            "radiator needs >= 3 sections and height in 0.35..1.2 m",
        ));
    }

    let imp = Imperfection::from_seed(seed, 0.0, 0.0, 0.0);
    let pitch = 0.062;
    let depth = 0.14;
    let foot_h = 0.075;
    let body_h = height - foot_h;
    let span = (sections as f64 - 1.0) * pitch;

    let mut iron = TriMesh::default();
    for i in 0..sections {
        let x = -span * 0.5 + (i as f64) * pitch;
        // Two front/back columns per section connected by top and bottom arches.
        for sz in [-depth * 0.28, depth * 0.28] {
            iron.append(&bevel_box(
                Vec3::new(x, foot_h + body_h * 0.5, sz),
                Vec3::new(0.036, body_h, 0.044),
                0.008,
                2,
            ));
        }
        iron.append(&bevel_box(
            Vec3::new(x, height - 0.045, 0.0),
            Vec3::new(0.034, 0.052, depth * 0.90),
            0.008,
            2,
        ));
        iron.append(&bevel_box(
            Vec3::new(x, foot_h + 0.045, 0.0),
            Vec3::new(0.034, 0.052, depth * 0.90),
            0.008,
            2,
        ));
        // End sections extend down as cast-iron feet touching y = 0.
        if i == 0 || i == sections - 1 {
            iron.append(&bevel_box(
                Vec3::new(x, foot_h * 0.5 + 0.01, 0.0),
                Vec3::new(0.040, foot_h + 0.02, depth * 0.95),
                0.006,
                2,
            ));
        }
    }
    // Horizontal tie manifolds running through all sections.
    for my in [foot_h + 0.045, height - 0.045] {
        iron.append(
            &TriMesh::cylinder(0.022, span + 0.06, 12).transformed(&Transform {
                position: Vec3::new(0.0, my, 0.0),
                rotation: Quat::from_axis_angle(Vec3::Z, core::f64::consts::FRAC_PI_2),
                ..Transform::IDENTITY
            }),
        );
    }

    // Brass inlet valve and handwheel on the +X lower boss.
    let valve_x = span * 0.5 + 0.055;
    let valve_y = foot_h + 0.045;
    let mut brass = TriMesh::cylinder(0.016, 0.055, 10).transformed(&Transform {
        position: Vec3::new(valve_x - 0.01, valve_y, 0.0),
        rotation: Quat::from_axis_angle(Vec3::Z, core::f64::consts::FRAC_PI_2),
        ..Transform::IDENTITY
    });
    brass.append(
        &TriMesh::lathe(
            &[
                [0.0, 0.0],
                [0.010, 0.0],
                [0.010, 0.035],
                [0.028, 0.040],
                [0.028, 0.050],
                [0.0, 0.052],
            ],
            12,
        )
        .transformed(&Transform::from_position(Vec3::new(valve_x, valve_y, 0.0))),
    );

    let mut prop = Prop::new();
    prop.push_part(
        PropPart::new(iron, "cast-iron", Finish::Raw, imp.wear_seed).with_tint([0.32, 0.34, 0.36]),
    );
    prop.push_part(PropPart::new(
        brass,
        "brass",
        Finish::Polished,
        imp.wear_seed.wrapping_add(1),
    ));
    prop.push_collider(ConvexPart::from_centre_size(
        Vec3::new(0.0, height * 0.5, 0.0),
        Vec3::new(span + 0.11, height, depth),
    ));
    Ok(prop)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Ceiling pendant and desk lamp toggle emissive glow with `lit`; switches,
    /// sockets and cast-iron radiators validate cleanly and reject bad sizes.
    #[test]
    fn fixtures_build_valid_meshes_and_respect_lit_flag() {
        let p_off = pendant(0.58, false, 11).unwrap();
        let p_on = pendant(0.58, true, 11).unwrap();
        assert!(p_off.parts.iter().all(|p| p.emissive == 0.0));
        assert!(p_on.parts.iter().any(|p| p.emissive > 0.0));
        assert!(pendant(0.05, true, 11).is_err());

        let l_off = desk_lamp(false, 13);
        let l_on = desk_lamp(true, 13);
        assert!(l_off.parts.iter().all(|p| p.emissive == 0.0));
        assert!(l_on.parts.iter().any(|p| p.emissive > 0.0));

        for prop in [
            light_switch(17),
            power_socket(19),
            radiator(8, 0.66, 23).unwrap(),
        ] {
            assert!(prop.triangle_count() > 0);
            for part in &prop.parts {
                assert_eq!(part.mesh.validate(), Ok(()));
            }
        }
        assert!(radiator(0, 0.66, 23).is_err());
    }
}
