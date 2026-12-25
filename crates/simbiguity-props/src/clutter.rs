//! Lived-in room clutter with seeded imperfection: varied rows and stacks of
//! books, lathed porcelain teacup and saucer, green glass bottle, mitred
//! picture frames and woven rugs.

use simbiguity_core::Rng;
use simbiguity_geometry::{Transform, TriMesh};
use simbiguity_materials::Finish;
use simbiguity_math::{float, Quat, Vec3};

use crate::{
    append_at, append_bevel_box_tf, append_bevel_boxes_f32, append_cyl_rot, append_transformed,
    bevel_box, check_positive, ConvexPart, HingedPart, Imperfection, Prop, PropError, PropPart,
};

/// Period cloth and leather book-binding palette (linear RGB).
const BOOK_TINTS: [[f32; 3]; 8] = [
    [0.46, 0.11, 0.10], // oxblood
    [0.13, 0.25, 0.17], // forest green
    [0.13, 0.19, 0.36], // deep navy
    [0.58, 0.42, 0.14], // ochre cloth
    [0.34, 0.22, 0.14], // calfskin brown
    [0.24, 0.25, 0.28], // slate cloth
    [0.64, 0.57, 0.46], // vellum cream
    [0.36, 0.14, 0.24], // plum cloth
];

/// A row of upright hardback books along `+X` resting on `y = 0` (spines facing
/// `+Z`), filling up to `max_width` metres with deterministic height,
/// thickness, depth and slight push-back/lean variation from `seed`.
pub fn book_row(max_width: f64, max_depth: f64, seed: u64) -> Result<Prop, PropError> {
    check_positive(max_width, "book row width")?;
    check_positive(max_depth, "book row depth")?;

    let mut rng = Rng::with_stream(seed, 71);
    let mut prop = Prop::new();
    let mut x = -max_width * 0.5 + 0.008;
    let limit = max_width * 0.5 - 0.015;
    let mut idx = 0usize;

    while x < limit {
        let thick = 0.022 + rng.next_f64() * 0.024;
        if x + thick > limit {
            break;
        }
        let height = 0.18 + rng.next_f64() * 0.075;
        let depth = (0.14 + rng.next_f64() * 0.045).min(max_depth - 0.01);
        let z_jitter = (rng.next_f64() - 0.5) * 0.018;
        let tint_idx = (rng.next_u64() as usize) % BOOK_TINTS.len();
        let binding = if (idx + tint_idx) % 2 == 0 {
            "linen"
        } else {
            "leather"
        };
        let centre = Vec3::new(x + thick * 0.5, height * 0.5, z_jitter);
        let mesh = bevel_box(centre, Vec3::new(thick, height, depth), 0.0025, 2);
        let book_seed = rng.next_u64() | 1;
        prop.push_mesh_tinted(mesh, binding, Finish::Raw, book_seed, BOOK_TINTS[tint_idx]);
        prop.push_collider(ConvexPart::from_centre_size(
            centre,
            Vec3::new(thick, height, depth),
        ));
        x += thick + 0.003 + rng.next_f64() * 0.004;
        idx += 1;
    }
    Ok(prop)
}

/// A horizontal stack of `count` books resting on `y = 0` with subtle seeded
/// yaw and planar offset jitter.
pub fn book_stack(count: usize, seed: u64) -> Result<Prop, PropError> {
    if count == 0 {
        return Err(PropError::InvalidDimension("book stack count must be >= 1"));
    }
    let mut rng = Rng::with_stream(seed, 73);
    let mut prop = Prop::new();
    let mut y = 0.0;

    for i in 0..count {
        let shrink = 1.0 - (i as f64) * 0.04;
        let w = (0.21 + rng.next_f64() * 0.03) * shrink.max(0.75);
        let d = (0.15 + rng.next_f64() * 0.025) * shrink.max(0.75);
        let h = 0.024 + rng.next_f64() * 0.014;
        let yaw = (rng.next_f64() - 0.5) * 0.24;
        let dx = (rng.next_f64() - 0.5) * 0.012;
        let dz = (rng.next_f64() - 0.5) * 0.012;
        let tint = BOOK_TINTS[(rng.next_u64() as usize) % BOOK_TINTS.len()];
        let binding = if i % 2 == 0 { "leather" } else { "linen" };
        let tf = Transform {
            position: Vec3::new(dx, y + h * 0.5, dz),
            rotation: Quat::from_axis_angle(Vec3::Y, yaw),
            ..Transform::IDENTITY
        };
        let mesh = TriMesh::rounded_cuboid(Vec3::new(w, h, d), 0.003, 2).transformed(&tf);
        prop.push_mesh_tinted(mesh, binding, Finish::Raw, rng.next_u64() | 1, tint);
        prop.push_collider(ConvexPart {
            centre: tf.position,
            half_extents: Vec3::new(w * 0.5, h * 0.5, d * 0.5),
            rotation: tf.rotation,
        });
        y += h - 0.001;
    }
    Ok(prop)
}

/// A lathed porcelain teacup resting in its saucer on `y = 0`, with a curved
/// swept handle and subtle seeded rotation.
pub fn cup(seed: u64) -> Prop {
    let imp = Imperfection::from_seed(seed, core::f64::consts::TAU, 0.006, 0.0);

    // Saucer resting on y = 0.
    const SAUCER: &[[f32; 2]] = &[
        [0.0, 0.0],
        [0.038, 0.0],
        [0.068, 0.011],
        [0.072, 0.016],
        [0.068, 0.018],
        [0.036, 0.008],
        [0.0, 0.007],
    ];
    let mut porcelain = crate::lathe_f32(SAUCER, 20);

    // Cup bowl sitting inside the saucer well (y = 0.006..0.078).
    const BOWL: &[[f32; 2]] = &[
        [0.0, 0.006],
        [0.025, 0.006],
        [0.034, 0.022],
        [0.042, 0.052],
        [0.044, 0.078],
        [0.040, 0.078],
        [0.037, 0.052],
        [0.028, 0.024],
        [0.020, 0.014],
        [0.0, 0.014],
    ];
    porcelain.append(&crate::lathe_f32(BOWL, 20));

    // Curved ear handle swept along a D-shaped path on +X.
    let handle_profile = [
        [-0.0035, -0.005],
        [0.0035, -0.005],
        [0.0035, 0.005],
        [-0.0035, 0.005],
    ];
    let handle_path = [
        Vec3::new(0.038, 0.066, 0.0),
        Vec3::new(0.056, 0.064, 0.0),
        Vec3::new(0.060, 0.047, 0.0),
        Vec3::new(0.052, 0.032, 0.0),
        Vec3::new(0.034, 0.028, 0.0),
    ];
    porcelain.append(&TriMesh::sweep(&handle_profile, &handle_path));

    let tf = Transform {
        position: Vec3::ZERO,
        rotation: Quat::from_axis_angle(Vec3::Y, imp.yaw),
        ..Transform::IDENTITY
    };
    let mut prop = Prop::new();
    prop.push_mesh_tinted(
        porcelain.transformed(&tf),
        "porcelain",
        Finish::Raw,
        imp.wear_seed,
        [0.96, 0.94, 0.90],
    );
    prop.push_collider(ConvexPart::from_centre_size(
        Vec3::new(0.0, 0.040, 0.0),
        Vec3::new(0.144, 0.080, 0.144),
    ));
    prop
}

const BOTTLE_PROFILE: &[[f32; 2]] = &[
    [0.0, 0.0],
    [0.036, 0.0],
    [0.039, 0.012],
    [0.039, 0.165],
    [0.034, 0.195],
    [0.018, 0.225],
    [0.014, 0.245],
    [0.014, 0.275],
    [0.017, 0.282],
    [0.017, 0.290],
    [0.011, 0.290],
    [0.011, 0.245],
    [0.015, 0.223],
    [0.031, 0.193],
    [0.036, 0.163],
    [0.036, 0.020],
    [0.031, 0.018],
    [0.0, 0.024],
];

const TUMBLER_GLASS_PROFILE: &[[f32; 2]] = &[
    [0.0, 0.0],
    [0.033, 0.0],
    [0.034, 0.005],
    [0.035, 0.098],
    [0.0345, 0.100],
    [0.0335, 0.100],
    [0.033, 0.098],
    [0.031, 0.008],
    [0.030, 0.006],
    [0.0, 0.006],
];

/// A hollow, lathed green glass wine / apothecary bottle resting on `y = 0`
/// (height ~0.29 m, 3 mm wall, thick punt base, 48 segments) with a tapered
/// shoulder, lip and cork stopper.
pub fn bottle(seed: u64) -> Prop {
    let mut rng = Rng::with_stream(seed, 79);
    let h_scale = 0.92 + rng.next_f64() * 0.16;
    let wear_seed = rng.next_u64() | 1;

    // Closed hollow (r, y) loop: outer profile bottom->top, lip, inner cavity
    // 3 mm inside the wall down to a thick 18 mm glass punt/base.
    let glass = crate::lathe_f32_scaled(BOTTLE_PROFILE, h_scale, 48);
    let cork = crate::bevel_cyl(0.011, 0.022, 0.002, 12).transformed(&Transform::from_position(
        Vec3::new(0.0, 0.294 * h_scale, 0.0),
    ));

    let mut prop = Prop::new();
    prop.push_mesh_tinted(
        glass,
        "bottle-glass",
        Finish::Polished,
        wear_seed,
        [0.16, 0.72, 0.16],
    );
    prop.push_mesh_tinted(
        cork,
        "pine",
        Finish::Raw,
        wear_seed.wrapping_add(1),
        [0.74, 0.58, 0.38],
    );
    prop.push_collider(ConvexPart::from_centre_size(
        Vec3::new(0.0, 0.15 * h_scale, 0.0),
        Vec3::new(0.078, 0.30 * h_scale, 0.078),
    ));
    prop
}

/// A clear glass water tumbler resting on `y = 0` (`0.035 m` outer radius,
/// `0.10 m` tall, `2 mm` wall thickness, 48 lathe segments) containing a
/// separate closed `"water"` volume `0.3 mm` inside the inner wall (standard
/// air-gap dielectric approximation) filled to `fill ∈ [0, 1]`.
pub fn tumbler(seed: u64, fill: f64) -> Prop {
    let mut rng = Rng::with_stream(seed, 81);
    let wear_seed = rng.next_u64() | 1;
    #[allow(clippy::manual_clamp)]
    let fill = fill.max(0.0).min(0.92);

    let glass = crate::lathe_f32(TUMBLER_GLASS_PROFILE, 48);

    let mut prop = Prop::new();
    prop.push_part(PropPart::new(glass, "glass", Finish::Polished, wear_seed));

    // Separate closed water cylinder sitting 0.3 mm inside the glass inner wall.
    let water_h = 0.088 * fill;
    if water_h > 0.004 {
        let y0 = 0.0063;
        let y1 = y0 + water_h;
        let rw0 = (0.031 + 0.002 * ((y0 - 0.006) / 0.094) - 0.0003).max(0.005);
        let rw1 = (0.031 + 0.002 * ((y1 - 0.006) / 0.094) - 0.0003).max(0.005);
        let water = TriMesh::lathe(
            &[
                [0.0, y0],
                [rw0, y0],
                [rw1, y1],
                [rw1 - 0.001, y1 - 0.0005],
                [0.0, y1 - 0.0005],
            ],
            48,
        );
        prop.push_part(PropPart::new(
            water,
            "water",
            Finish::Raw,
            wear_seed.wrapping_add(1),
        ));
    }

    prop.push_collider(ConvexPart::from_centre_size(
        Vec3::new(0.0, 0.05, 0.0),
        Vec3::new(0.070, 0.10, 0.070),
    ));
    prop
}

/// A framed picture hanging against `z = 0` facing `+Z`, built from a mitred
/// swept walnut moulding around a recessed linen canvas with subtle seeded
/// crookedness (`±1.2°`).
pub fn picture_frame(width: f64, height: f64, seed: u64) -> Result<Prop, PropError> {
    check_positive(width, "picture width")?;
    check_positive(height, "picture height")?;
    if width < 0.12 || height < 0.12 {
        return Err(PropError::InvalidDimension("picture frame too small"));
    }

    let mut rng = Rng::with_stream(seed, 83);
    let crooked = (rng.next_f64() * 2.0 - 1.0) * 1.2_f64.to_radians();
    let wear_seed = rng.next_u64() | 1;

    // Frame outer loop in XY plane (z = 0 back face, projecting into +Z).
    let hw = width * 0.5;
    let hh = height * 0.5;
    let bar = 0.036;
    let depth = 0.028;

    // Build four mitred bars around the perimeter cleanly in XY.
    let mut frame = TriMesh::default();
    let (hwf, hhf, bf, df, twf, shf) = (
        hw as f32,
        hh as f32,
        bar as f32,
        depth as f32,
        width as f32,
        (height - 2.0 * bar).max(0.02) as f32,
    );
    append_bevel_boxes_f32(
        &mut frame,
        &[
            ([0.0, hhf - bf * 0.5, df * 0.5], [twf, bf, df]),
            ([0.0, -(hhf - bf * 0.5), df * 0.5], [twf, bf, df]),
            ([-(hwf - bf * 0.5), 0.0, df * 0.5], [bf, shf + 0.004, df]),
            ([hwf - bf * 0.5, 0.0, df * 0.5], [bf, shf + 0.004, df]),
        ],
        0.004,
        2,
    );

    // Inner gilt/brass slip bordering the canvas.
    let slip_w = (width - 2.0 * bar).max(0.04);
    let slip_h = (height - 2.0 * bar).max(0.04);
    let canvas = bevel_box(
        Vec3::new(0.0, 0.0, 0.009),
        Vec3::new(slip_w + 0.006, slip_h + 0.006, 0.014),
        0.001,
        1,
    );

    // Subtle landscape-toned canvas tint chosen deterministically from seed.
    let palettes: [[f32; 3]; 4] = [
        [0.42, 0.48, 0.40], // pastoral green-ochre
        [0.52, 0.44, 0.34], // warm golden study
        [0.34, 0.42, 0.50], // maritime slate-blue
        [0.48, 0.34, 0.30], // still-life umber
    ];
    let canvas_tint = palettes[(rng.next_u64() as usize) % palettes.len()];

    let tf = Transform {
        position: Vec3::ZERO,
        rotation: Quat::from_axis_angle(Vec3::Z, crooked),
        ..Transform::IDENTITY
    };

    let mut prop = Prop::new();
    prop.push_mesh(
        frame.transformed(&tf),
        "walnut",
        Finish::Varnished,
        wear_seed,
    );
    prop.push_mesh_tinted(
        canvas.transformed(&tf),
        "linen",
        Finish::Raw,
        wear_seed.wrapping_add(2),
        canvas_tint,
    );
    prop.push_collider(ConvexPart::from_centre_size(
        Vec3::new(0.0, 0.0, depth * 0.5),
        Vec3::new(width, height, depth),
    ));
    Ok(prop)
}

/// A woven floor rug resting flush at `y = 0` (`width × depth` in XZ) with a
/// low bevelled profile and a woven border frame.
pub fn rug(width: f64, depth: f64, seed: u64) -> Result<Prop, PropError> {
    check_positive(width, "rug width")?;
    check_positive(depth, "rug depth")?;
    if width < 0.4 || depth < 0.4 {
        return Err(PropError::InvalidDimension("rug too small"));
    }

    let imp = Imperfection::from_seed(seed, 0.025, 0.015, 0.0);
    let thick = 0.009;
    let border = 0.14_f64.min(width * 0.16).min(depth * 0.16);

    let outer = bevel_box(
        Vec3::new(0.0, thick * 0.5, 0.0),
        Vec3::new(width, thick, depth),
        0.003,
        2,
    );
    let field = bevel_box(
        Vec3::new(0.0, thick * 0.5 + 0.001, 0.0),
        Vec3::new(width - 2.0 * border, thick, depth - 2.0 * border),
        0.002,
        2,
    );

    let mut prop = Prop::new();
    prop.push_mesh_tinted(
        outer,
        "linen",
        Finish::Raw,
        imp.wear_seed,
        [0.36, 0.14, 0.12],
    );
    prop.push_mesh_tinted(
        field,
        "linen",
        Finish::Raw,
        imp.wear_seed.wrapping_add(3),
        [0.52, 0.24, 0.16],
    );
    prop.push_collider(ConvexPart::from_centre_size(
        Vec3::new(0.0, thick * 0.5, 0.0),
        Vec3::new(width, thick, depth),
    ));
    Ok(prop)
}

/// A brass chamberstick (saucer, nozzle and finger ring) with a separable
/// paraffin-wax candle and exposed flame position at the wick tip.
#[derive(Debug, Clone, PartialEq)]
pub struct Candlestick {
    /// Turned brass saucer, candle sconce/nozzle and swept finger-ring handle resting on `y = 0`.
    pub holder: Prop,
    /// Separable paraffin-wax candle with melted cup and cotton wick seated in the nozzle.
    pub candle: Prop,
    /// Position of the candle flame base at the wick tip in prop-local coordinates, metres.
    pub flame_position: Vec3,
    /// Base diameter of the paraffin candle flame, metres (matches `PARAFFIN_WAX.flame_diameter`).
    pub flame_diameter: f64,
}

impl Candlestick {
    /// Combines the brass holder and unlit paraffin candle into one [`Prop`].
    pub fn to_prop(&self) -> Prop {
        let mut out = self.holder.clone();
        out.append(self.candle.clone());
        out
    }

    /// Combines the brass holder, paraffin candle and a glowing emissive flame
    /// teardrop placed at [`Self::flame_position`].
    pub fn to_prop_lit(&self) -> Prop {
        let mut out = self.to_prop();
        let r = (self.flame_diameter * 0.24) as f32;
        let h = 0.036_f32;
        let flame = crate::lathe_f32(
            &[
                [0.0, 0.0],
                [r * 0.72, h * 0.14],
                [r, h * 0.34],
                [r * 0.78, h * 0.62],
                [r * 0.34, h * 0.86],
                [0.0, h],
            ],
            12,
        )
        .transformed(&Transform::from_position(self.flame_position));
        let flame_seed = self
            .candle
            .parts
            .first()
            .map_or(1, |p| p.seed.wrapping_add(11));
        out.push_part(
            PropPart::new(flame, "frosted-glass", Finish::Raw, flame_seed)
                .with_tint([1.0, 0.78, 0.32])
                .with_emissive(16.0),
        );
        out
    }
}

/// Builds a brass chamberstick (`0.15 × 0.10 m`, `army-navy-1907`) resting on
/// `y = 0` with a separable `0.0225 m` paraffin candle (`hamins-2005`,
/// matching `PARAFFIN_WAX`) and its flame position exposed at the wick.
pub fn candlestick(seed: u64) -> Result<Candlestick, PropError> {
    use crate::dimensions::{
        CANDLESTICK_DIAMETER, CANDLESTICK_HEIGHT, CANDLE_DIAMETER, CANDLE_HEIGHT,
        CANDLE_WICK_HEIGHT,
    };

    let imp = Imperfection::from_seed(seed, 0.0, 0.0, 0.0);
    let mut rng = Rng::with_stream(seed, 97);
    let sym = |r: &mut Rng| r.next_f64() * 2.0 - 1.0;
    let collar_swell = 1.0 + sym(&mut rng) * 0.06;
    let wax_dip = sym(&mut rng) * 0.0008;

    let saucer_r = CANDLESTICK_DIAMETER * 0.5; // 0.075 m
    let h = CANDLESTICK_HEIGHT; // 0.10 m
    let socket_floor_y = 0.032;
    let candle_r = CANDLE_DIAMETER * 0.5; // 0.01125 m

    // Turned brass saucer + flared rim + central stem + beaded candle nozzle.
    let sr = saucer_r as f32;
    let cs = collar_swell as f32;
    let cr = candle_r as f32;
    let hf = h as f32;
    let sf = socket_floor_y as f32;
    let mut brass = crate::lathe_f32(
        &[
            [0.0, 0.0],
            [sr * 0.62, 0.0],
            [sr * 0.94, 0.010],
            [sr, 0.018],
            [sr * 0.96, 0.022],
            [sr * 0.88, 0.014],
            [0.024, 0.009],
            [0.022, 0.024],
            [0.015 * cs, 0.044],
            [0.020 * cs, 0.058],
            [0.015, 0.074],
            [0.017, 0.092],
            [0.024 * cs, hf - 0.002],
            [0.024 * cs, hf],
            [cr + 0.002, hf],
            [cr + 0.0015, sf],
            [0.0, sf],
        ],
        20,
    );

    // Curved brass finger-ring handle swept along a C-loop tucked flush with the saucer rim.
    let ring_prof = [
        [-0.0025, -0.0035],
        [0.0025, -0.0035],
        [0.0025, 0.0035],
        [-0.0025, 0.0035],
    ];
    let ring_path = [
        Vec3::new(saucer_r * 0.70, 0.016, 0.0),
        Vec3::new(saucer_r - 0.002, 0.024, 0.0),
        Vec3::new(saucer_r - 0.002, 0.046, 0.0),
        Vec3::new(saucer_r * 0.82, 0.056, 0.0),
        Vec3::new(saucer_r * 0.66, 0.044, 0.0),
        Vec3::new(saucer_r * 0.70, 0.020, 0.0),
    ];
    brass.append(&TriMesh::sweep(&ring_prof, &ring_path));

    let mut holder = Prop::new();
    holder.push_mesh(brass, "brass", Finish::Polished, imp.wear_seed);
    holder.push_collider(ConvexPart::from_centre_size(
        Vec3::new(0.0, 0.011, 0.0),
        Vec3::new(CANDLESTICK_DIAMETER, 0.022, CANDLESTICK_DIAMETER),
    ));
    holder.push_collider(ConvexPart::from_centre_size(
        Vec3::new(0.0, h * 0.5, 0.0),
        Vec3::new(0.048, h, 0.048),
    ));

    // Separable paraffin-wax candle seated in the brass socket with cupped top and cotton wick.
    let c_top = socket_floor_y + CANDLE_HEIGHT;
    let cup_y = c_top - 0.004 + wax_dip;
    let ct = c_top as f32;
    let cy = cup_y as f32;
    let wax = crate::lathe_f32(
        &[
            [0.0, sf],
            [cr * 0.96, sf],
            [cr, sf + 0.010],
            [cr, ct - 0.008],
            [cr * 0.94, ct],
            [cr * 0.68, ct - 0.0015],
            [0.003, cy],
            [0.0, cy],
        ],
        16,
    );
    let wick = TriMesh::cylinder(0.0012, CANDLE_WICK_HEIGHT + 0.004, 8).transformed(
        &Transform::from_position(Vec3::new(
            0.0,
            cup_y + (CANDLE_WICK_HEIGHT + 0.004) * 0.5 - 0.002,
            0.0,
        )),
    );
    let flame_position = Vec3::new(0.0, cup_y + CANDLE_WICK_HEIGHT * 0.85, 0.0);

    let mut candle = Prop::new();
    candle.push_mesh(
        wax,
        "paraffin-wax",
        Finish::Raw,
        imp.wear_seed.wrapping_add(2),
    );
    candle.push_mesh_tinted(
        wick,
        "linen",
        Finish::Raw,
        imp.wear_seed.wrapping_add(3),
        [0.14, 0.12, 0.10],
    );
    candle.push_collider(ConvexPart::from_min_max(
        Vec3::new(-candle_r, socket_floor_y, -candle_r),
        Vec3::new(candle_r, c_top + CANDLE_WICK_HEIGHT, candle_r),
    ));

    Ok(Candlestick {
        holder,
        candle,
        flame_position,
        flame_diameter: CANDLE_DIAMETER,
    })
}

/// A brass-bound walnut writing box resting on `y = 0` (lock escutcheon facing
/// `+Z`) with a hinged lid as its own movable [`HingedPart`].
#[derive(Debug, Clone, PartialEq)]
pub struct WritingBox {
    /// Lower walnut case with baize writing slope, inkwell recess, brass corners and hinge barrels.
    pub body: Prop,
    /// Hinged walnut lid with brass corner straps and top cartouche rotating about the rear edge.
    pub lid: HingedPart,
}

impl WritingBox {
    /// Combines the lower case and closed lid (`angle == 0.0`) into one [`Prop`].
    pub fn to_prop(&self) -> Prop {
        self.to_prop_open(0.0)
    }

    /// Combines the lower case and lid rotated open by `angle` radians.
    pub fn to_prop_open(&self, angle: f64) -> Prop {
        let mut out = self.body.clone();
        out.append(self.lid.at_angle(angle));
        out
    }
}

/// Builds a brass-bound walnut writing box (`0.35 × 0.25 × 0.15 m`,
/// `army-navy-1907`) resting on `y = 0` with a hinged lid as its own part.
pub fn writing_box(seed: u64) -> Result<WritingBox, PropError> {
    use crate::dimensions::{WRITING_BOX_DEPTH, WRITING_BOX_HEIGHT, WRITING_BOX_WIDTH};

    let imp = Imperfection::from_seed(seed, 0.0, 0.0, 0.0);
    let mut rng = Rng::with_stream(seed, 103);
    let sym = |r: &mut Rng| r.next_f64() * 2.0 - 1.0;
    let wood_shift = (sym(&mut rng) * 0.04) as f32;
    let walnut_tint = [
        1.0 + wood_shift,
        1.0 + wood_shift * 0.7,
        1.0 - wood_shift * 0.4,
    ];
    let cartouche_w = 0.068 + sym(&mut rng) * 0.008;

    const W: f64 = WRITING_BOX_WIDTH;
    const D: f64 = WRITING_BOX_DEPTH;
    const H: f64 = WRITING_BOX_HEIGHT;
    const SPLIT_Y: f64 = 0.104;
    const LID_H: f64 = H - SPLIT_Y;
    const WALL: f64 = 0.015;
    const FLOOR_T: f64 = 0.014;
    const INNER_W: f64 = W - 2.0 * WALL;
    const INNER_D: f64 = D - 2.0 * WALL;
    const WALL_H: f64 = SPLIT_Y - FLOOR_T;
    const WALL_YC: f64 = FLOOR_T + WALL_H * 0.5;
    const LID_TOP_T: f64 = 0.016;
    const SKIRT_H: f64 = LID_H - LID_TOP_T;
    const SKIRT_YC: f64 = SPLIT_Y + SKIRT_H * 0.5;
    let (w, d, h, split_y, floor_t, inner_w, inner_d) = (
        WRITING_BOX_WIDTH,
        WRITING_BOX_DEPTH,
        WRITING_BOX_HEIGHT,
        0.104,
        0.014,
        WRITING_BOX_WIDTH - 0.030,
        WRITING_BOX_DEPTH - 0.030,
    );

    // Lower walnut case (hollow 5-sided box with pen-tray divider).
    let mut body_wood = TriMesh::default();
    const BODY_BOXES: &[([f32; 3], [f32; 3])] = &[
        (
            [0.0, (FLOOR_T * 0.5) as f32, 0.0],
            [W as f32, FLOOR_T as f32, D as f32],
        ),
        (
            [-(W * 0.5 - WALL * 0.5) as f32, WALL_YC as f32, 0.0],
            [WALL as f32, WALL_H as f32, D as f32],
        ),
        (
            [(W * 0.5 - WALL * 0.5) as f32, WALL_YC as f32, 0.0],
            [WALL as f32, WALL_H as f32, D as f32],
        ),
        (
            [0.0, WALL_YC as f32, (D * 0.5 - WALL * 0.5) as f32],
            [(INNER_W + 0.004) as f32, WALL_H as f32, WALL as f32],
        ),
        (
            [0.0, WALL_YC as f32, -(D * 0.5 - WALL * 0.5) as f32],
            [(INNER_W + 0.004) as f32, WALL_H as f32, WALL as f32],
        ),
        (
            [
                0.0,
                (FLOOR_T + WALL_H * 0.42) as f32,
                -(INNER_D * 0.5 - 0.048) as f32,
            ],
            [INNER_W as f32, (WALL_H * 0.84) as f32, 0.008],
        ),
        (
            [
                (INNER_W * 0.5 - 0.048) as f32,
                (FLOOR_T + WALL_H * 0.42) as f32,
                -(INNER_D * 0.5 - 0.024) as f32,
            ],
            [0.008, (WALL_H * 0.84) as f32, 0.044],
        ),
    ];
    crate::append_bevel_boxes_f32(&mut body_wood, BODY_BOXES, 0.002, 2);

    // Green baize writing surface inside the main compartment.
    let baize = bevel_box(
        Vec3::new(0.0, floor_t + 0.005, 0.024),
        Vec3::new(inner_w - 0.008, 0.008, inner_d - 0.056),
        0.001,
        1,
    );

    // Small glass inkwell with brass cap seated in the rear-right compartment.
    let ink_pos = Vec3::new(inner_w * 0.5 - 0.024, floor_t, -(inner_d * 0.5 - 0.024));
    let ink_glass = bevel_box(
        ink_pos + Vec3::new(0.0, 0.018, 0.0),
        Vec3::new(0.032, 0.036, 0.032),
        0.003,
        2,
    );
    let mut body_brass = crate::bevel_cyl(0.011, 0.010, 0.002, 12).transformed(
        &Transform::from_position(ink_pos + Vec3::new(0.0, 0.041, 0.0)),
    );
    // Front keyhole escutcheon, brass corner straps, and two rear hinge barrels.
    const BODY_BRASS_BOXES: &[([f32; 3], [f32; 3])] = &[
        (
            [0.0, (SPLIT_Y - 0.024) as f32, (D * 0.5 - 0.001) as f32],
            [0.026, 0.034, 0.004],
        ),
        (
            [-(W * 0.5 - 0.012) as f32, 0.014, (D * 0.5 - 0.001) as f32],
            [0.026, 0.024, 0.004],
        ),
        (
            [(W * 0.5 - 0.012) as f32, 0.014, (D * 0.5 - 0.001) as f32],
            [0.026, 0.024, 0.004],
        ),
        (
            [-(W * 0.5 - 0.012) as f32, 0.014, -(D * 0.5 - 0.001) as f32],
            [0.026, 0.024, 0.004],
        ),
        (
            [(W * 0.5 - 0.012) as f32, 0.014, -(D * 0.5 - 0.001) as f32],
            [0.026, 0.024, 0.004],
        ),
    ];
    crate::append_bevel_boxes_f32(&mut body_brass, BODY_BRASS_BOXES, 0.001, 1);
    for hx in [-w * 0.30, w * 0.30] {
        append_cyl_rot(
            &mut body_brass,
            0.0035,
            0.036,
            8,
            Vec3::new(hx, split_y, -d * 0.5),
            Vec3::Z,
            core::f64::consts::FRAC_PI_2,
        );
    }

    let mut body = Prop::new();
    body.push_mesh_tinted(
        body_wood,
        "walnut",
        Finish::Varnished,
        imp.wear_seed,
        walnut_tint,
    );
    body.push_mesh_tinted(
        baize,
        "linen",
        Finish::Raw,
        imp.wear_seed.wrapping_add(1),
        [0.11, 0.30, 0.16],
    );
    body.push_mesh(
        ink_glass,
        "glass",
        Finish::Polished,
        imp.wear_seed.wrapping_add(2),
    );
    body.push_mesh(
        body_brass,
        "brass",
        Finish::Polished,
        imp.wear_seed.wrapping_add(3),
    );
    // Separate convex colliders for bottom and four walls leaving interior open.
    const WF: f32 = W as f32;
    const DF: f32 = D as f32;
    const BODY_COLLS: &[([f32; 3], [f32; 3])] = &[
        (
            [-WF * 0.5, 0.0, -DF * 0.5],
            [WF * 0.5, FLOOR_T as f32, DF * 0.5],
        ),
        (
            [-WF * 0.5, FLOOR_T as f32, -DF * 0.5],
            [-WF * 0.5 + WALL as f32, SPLIT_Y as f32, DF * 0.5],
        ),
        (
            [WF * 0.5 - WALL as f32, FLOOR_T as f32, -DF * 0.5],
            [WF * 0.5, SPLIT_Y as f32, DF * 0.5],
        ),
        (
            [
                -(INNER_W * 0.5) as f32,
                FLOOR_T as f32,
                DF * 0.5 - WALL as f32,
            ],
            [(INNER_W * 0.5) as f32, SPLIT_Y as f32, DF * 0.5],
        ),
        (
            [-(INNER_W * 0.5) as f32, FLOOR_T as f32, -DF * 0.5],
            [
                (INNER_W * 0.5) as f32,
                SPLIT_Y as f32,
                -DF * 0.5 + WALL as f32,
            ],
        ),
    ];
    crate::push_colliders_min_max_f32(&mut body, BODY_COLLS);

    // Hinged walnut lid (hollow skirt + bevelled top + brass corner plates + nameplate cartouche).
    let mut lid_wood = TriMesh::default();
    const LID_BOXES: &[([f32; 3], [f32; 3])] = &[
        (
            [0.0, (H - LID_TOP_T * 0.5) as f32, 0.0],
            [W as f32, LID_TOP_T as f32, D as f32],
        ),
        (
            [-(W * 0.5 - WALL * 0.5) as f32, SKIRT_YC as f32, 0.0],
            [WALL as f32, SKIRT_H as f32, D as f32],
        ),
        (
            [(W * 0.5 - WALL * 0.5) as f32, SKIRT_YC as f32, 0.0],
            [WALL as f32, SKIRT_H as f32, D as f32],
        ),
        (
            [0.0, SKIRT_YC as f32, (D * 0.5 - WALL * 0.5) as f32],
            [(INNER_W + 0.004) as f32, SKIRT_H as f32, WALL as f32],
        ),
        (
            [0.0, SKIRT_YC as f32, -(D * 0.5 - WALL * 0.5) as f32],
            [(INNER_W + 0.004) as f32, SKIRT_H as f32, WALL as f32],
        ),
    ];
    crate::append_bevel_boxes_f32(&mut lid_wood, LID_BOXES, 0.0025, 2);
    let mut lid_brass = bevel_box(
        Vec3::new(0.0, h - 0.001, 0.0),
        Vec3::new(cartouche_w, 0.004, 0.024),
        0.001,
        1,
    );
    const LID_CORNERS: &[([f32; 3], [f32; 3])] = &[
        (
            [
                -(W * 0.5 - 0.015) as f32,
                (H - 0.001) as f32,
                (D * 0.5 - 0.015) as f32,
            ],
            [0.028, 0.004, 0.028],
        ),
        (
            [
                (W * 0.5 - 0.015) as f32,
                (H - 0.001) as f32,
                (D * 0.5 - 0.015) as f32,
            ],
            [0.028, 0.004, 0.028],
        ),
        (
            [
                -(W * 0.5 - 0.015) as f32,
                (H - 0.001) as f32,
                -(D * 0.5 - 0.015) as f32,
            ],
            [0.028, 0.004, 0.028],
        ),
        (
            [
                (W * 0.5 - 0.015) as f32,
                (H - 0.001) as f32,
                -(D * 0.5 - 0.015) as f32,
            ],
            [0.028, 0.004, 0.028],
        ),
    ];
    crate::append_bevel_boxes_f32(&mut lid_brass, LID_CORNERS, 0.001, 1);

    let mut lid_prop = Prop::new();
    lid_prop.push_mesh_tinted(
        lid_wood,
        "walnut",
        Finish::Varnished,
        imp.wear_seed.wrapping_add(5),
        walnut_tint,
    );
    lid_prop.push_mesh(
        lid_brass,
        "brass",
        Finish::Polished,
        imp.wear_seed.wrapping_add(6),
    );
    lid_prop.push_collider(ConvexPart::from_min_max(
        Vec3::new(-w * 0.5, split_y, -d * 0.5),
        Vec3::new(w * 0.5, h, d * 0.5),
    ));

    let lid = HingedPart {
        prop: lid_prop,
        pivot: Vec3::new(0.0, split_y, -d * 0.5),
        axis: -Vec3::X,
        min_angle: 0.0,
        max_angle: 100.0_f64.to_radians(),
    };

    Ok(WritingBox { body, lid })
}

/// An open-face gentleman's pocket watch resting flat on `y = 0` (dial facing
/// `+Y`, 12 o'clock toward `-Z`) with separate case, dial, domed crystal,
/// hour/minute hands and exposed hands pivot.
#[derive(Debug, Clone, PartialEq)]
pub struct PocketWatch {
    /// Turned silver/brass case body, bezel, winding crown and bow ring.
    pub case: Prop,
    /// White enamel dial face with 12 hour chapter ticks.
    pub dial: Prop,
    /// Domed glass crystal lens covering the dial.
    pub crystal: Prop,
    /// Hour hand rotating clockwise (`-Y`) about [`Self::hands_pivot`] (`0.0` = 12 o'clock).
    pub hour_hand: HingedPart,
    /// Minute hand rotating clockwise (`-Y`) about [`Self::hands_pivot`] (`0.0` = 12 o'clock).
    pub minute_hand: HingedPart,
    /// Pivot centre of the watch hands in prop-local coordinates, metres.
    pub hands_pivot: Vec3,
}

impl PocketWatch {
    /// Combines every watch part in its default pose (set to 10:10) into one [`Prop`].
    pub fn to_prop(&self) -> Prop {
        self.to_prop_at_time(10.0, 10.0)
    }

    /// Combines every watch part with the hands rotated to `hours` and `minutes`.
    pub fn to_prop_at_time(&self, hours: f64, minutes: f64) -> Prop {
        let wrap = |x: f64| {
            let r = x % 1.0;
            if r < 0.0 {
                r + 1.0
            } else {
                r
            }
        };
        let min_ang = wrap(minutes / 60.0) * core::f64::consts::TAU;
        let hour_ang = wrap((hours + minutes / 60.0) / 12.0) * core::f64::consts::TAU;
        let mut out = self.case.clone();
        out.append(self.dial.clone());
        out.append(self.hour_hand.at_angle(hour_ang));
        out.append(self.minute_hand.at_angle(min_ang));
        out.append(self.crystal.clone());
        out
    }
}

/// Builds an open-face pocket watch (`0.050 × 0.015 m`, `army-navy-1907`)
/// resting on `y = 0` with separate case, dial, crystal, hour/minute hands
/// and the hands' pivot exposed.
pub fn pocket_watch(seed: u64) -> Result<PocketWatch, PropError> {
    use crate::dimensions::{POCKET_WATCH_DIAMETER, POCKET_WATCH_THICKNESS};

    let imp = Imperfection::from_seed(seed, 0.0, 0.0, 0.0);
    let mut rng = Rng::with_stream(seed, 107);
    let crown_swell = 1.0 + (rng.next_f64() - 0.5) * 0.08;
    let case_mat = if seed % 2 == 0 { "brass" } else { "silver" };

    const R: f64 = POCKET_WATCH_DIAMETER * 0.5 - 0.0002;
    const DIAL_Y: f64 = 0.0102;
    const BOW_Z: f64 = -(R - 0.0026);
    let r = R;
    let t = POCKET_WATCH_THICKNESS;
    let dial_y = DIAL_Y;
    let hands_pivot = Vec3::new(0.0, 0.0113, 0.0);

    // 1. Turned open-face case with curved back, bezel rim, winding pendant crown & bow.
    const CASE_PROFILE: &[[f32; 2]] = &[
        [0.0, 0.0],
        [(R * 0.72) as f32, 0.0],
        [(R * 0.94) as f32, 0.0022],
        [R as f32, 0.0062],
        [(R * 0.98) as f32, 0.0106],
        [(R * 0.92) as f32, 0.0126],
        [(R * 0.86) as f32, 0.0126],
        [(R * 0.85) as f32, DIAL_Y as f32],
        [0.0, DIAL_Y as f32],
    ];
    let mut case_mesh = crate::lathe_f32(CASE_PROFILE, 24);
    // Compact winding crown at 12 o'clock (-Z), kept within ±2% of 0.050 m overall Z.
    let cs = crown_swell as f32;
    let crown = crate::lathe_f32(
        &[
            [0.0, 0.0],
            [0.0024, 0.0],
            [0.0024, 0.0010],
            [0.0038 * cs, 0.0014],
            [0.0038 * cs, 0.0032],
            [0.0, 0.0036],
        ],
        12,
    );
    append_transformed(
        &mut case_mesh,
        &crown,
        &Transform {
            position: Vec3::new(0.0, 0.0068, -(r - 0.0034)),
            rotation: Quat::from_axis_angle(Vec3::X, -core::f64::consts::FRAC_PI_2),
            ..Transform::IDENTITY
        },
    );

    // Swept bow ring resting neatly around the winding crown.
    const BOW_PROF: &[[f64; 2]] = &[
        [-0.0008, -0.0008],
        [0.0008, -0.0008],
        [0.0008, 0.0008],
        [-0.0008, 0.0008],
    ];
    const BOW_PATH: &[Vec3] = &[
        Vec3::new(-0.0028, 0.0068, BOW_Z),
        Vec3::new(-0.0066, 0.0068, BOW_Z + 0.0022),
        Vec3::new(-0.0050, 0.0068, BOW_Z - 0.0014),
        Vec3::new(0.0, 0.0068, BOW_Z - 0.0018),
        Vec3::new(0.0050, 0.0068, BOW_Z - 0.0014),
        Vec3::new(0.0066, 0.0068, BOW_Z + 0.0022),
        Vec3::new(0.0028, 0.0068, BOW_Z),
    ];
    case_mesh.append(&TriMesh::sweep(BOW_PROF, BOW_PATH));

    let mut case = Prop::new();
    case.push_mesh(case_mesh, case_mat, Finish::Polished, imp.wear_seed);
    case.push_collider(ConvexPart::from_centre_size(
        Vec3::new(0.0, 0.0063, 0.0),
        Vec3::new(POCKET_WATCH_DIAMETER, 0.0126, POCKET_WATCH_DIAMETER),
    ));

    // 2. White enamel porcelain dial + 12 dark hour chapter ticks.
    let dial_r = r * 0.855;
    let dial_disc = TriMesh::cylinder(dial_r, 0.0008, 22).transformed(&Transform::from_position(
        Vec3::new(0.0, dial_y + 0.0004, 0.0),
    ));
    let mut ticks = TriMesh::default();
    for k in 0..12 {
        let ang = (k as f64) * core::f64::consts::TAU / 12.0;
        let (s, c) = float::sin_cos(ang);
        let tr = dial_r * 0.84;
        let major = k % 3 == 0;
        append_bevel_box_tf(
            &mut ticks,
            Vec3::ZERO,
            Vec3::new(
                if major { 0.0012 } else { 0.0007 },
                0.0004,
                if major { 0.0032 } else { 0.0022 },
            ),
            0.0001,
            1,
            &Transform {
                position: Vec3::new(tr * s, dial_y + 0.0009, -tr * c),
                rotation: Quat::from_axis_angle(Vec3::Y, -ang),
                ..Transform::IDENTITY
            },
        );
    }
    let mut dial = Prop::new();
    dial.push_mesh_tinted(
        dial_disc,
        "porcelain",
        Finish::Polished,
        imp.wear_seed.wrapping_add(1),
        [0.97, 0.95, 0.90],
    );
    dial.push_mesh_tinted(
        ticks,
        "cast-iron",
        Finish::Raw,
        imp.wear_seed.wrapping_add(2),
        [0.12, 0.14, 0.18],
    );
    dial.push_collider(ConvexPart::from_centre_size(
        Vec3::new(0.0, dial_y + 0.0005, 0.0),
        Vec3::new(dial_r * 2.0, 0.0010, dial_r * 2.0),
    ));

    // 3. Domed glass crystal rising smoothly to exact POCKET_WATCH_THICKNESS (0.015 m).
    let crystal_r = r * 0.87;
    let crystal_mesh = TriMesh::lathe(
        &[
            [0.0, t - 0.0012],
            [crystal_r * 0.55, t - 0.0016],
            [crystal_r * 0.92, 0.0122],
            [crystal_r, 0.0124],
            [crystal_r * 0.96, 0.0132],
            [crystal_r * 0.58, t - 0.0004],
            [0.0, t],
        ],
        22,
    );
    let mut crystal = Prop::new();
    crystal.push_mesh(
        crystal_mesh,
        "glass",
        Finish::Polished,
        imp.wear_seed.wrapping_add(3),
    );
    crystal.push_collider(ConvexPart::from_min_max(
        Vec3::new(-crystal_r, 0.0122, -crystal_r),
        Vec3::new(crystal_r, t, crystal_r),
    ));

    // 4. Hour and minute hands centred on `hands_pivot` pointing toward 12 o'clock (-Z).
    let make_hand = |len: f64, width: f64, y: f64, seed_off: u64| -> HingedPart {
        let mut hm = bevel_box(
            Vec3::new(0.0, y, -len * 0.42),
            Vec3::new(width, 0.0004, len),
            0.0001,
            1,
        );
        append_at(
            &mut hm,
            &TriMesh::cylinder(0.0013, 0.0007, 8),
            Vec3::new(0.0, y, 0.0),
        );
        let mut hp = Prop::new();
        hp.push_mesh_tinted(
            hm,
            "cast-iron",
            Finish::Polished,
            imp.wear_seed.wrapping_add(seed_off),
            [0.12, 0.16, 0.26],
        );
        hp.push_collider(ConvexPart::from_centre_size(
            Vec3::new(0.0, y, -len * 0.42),
            Vec3::new(width.max(0.002), 0.0006, len),
        ));
        HingedPart {
            prop: hp,
            pivot: hands_pivot,
            axis: -Vec3::Y,
            min_angle: 0.0,
            max_angle: core::f64::consts::TAU,
        }
    };

    let hour_hand = make_hand(dial_r * 0.58, 0.0014, hands_pivot.y, 4);
    let minute_hand = make_hand(dial_r * 0.84, 0.0010, hands_pivot.y + 0.0005, 5);

    Ok(PocketWatch {
        case,
        dial,
        crystal,
        hour_hand,
        minute_hand,
        hands_pivot,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Books, cups, bottles, framed pictures and rugs emit valid meshes resting
    /// cleanly on their support planes and reject degenerate inputs.
    #[test]
    fn clutter_props_build_valid_meshes_and_reject_bad_sizes() {
        let row = book_row(1.10, 0.24, 31).unwrap();
        assert!(row.parts.len() >= 2);
        let stack = book_stack(3, 37).unwrap();
        assert!(stack.bounds().min.y.abs() < 1e-9);
        assert!(book_stack(0, 37).is_err());

        let c = cup(41);
        assert!(c.bounds().min.y.abs() < 1e-9);
        let b = bottle(43);
        assert!(b.bounds().min.y.abs() < 1e-9);

        let pic = picture_frame(0.76, 0.54, 47).unwrap();
        assert_eq!(pic.parts.len(), 2);
        assert!(picture_frame(0.05, 0.54, 47).is_err());

        let r = rug(2.4, 1.8, 53).unwrap();
        assert!(r.bounds().min.y.abs() < 1e-9);
        assert!(rug(0.1, 1.0, 53).is_err());

        for prop in [row, stack, c, b, pic, r] {
            for part in &prop.parts {
                assert_eq!(part.mesh.validate(), Ok(()));
            }
        }
    }

    /// Clear glass water tumbler builds a closed glass shell plus an inner
    /// water volume when filled, and omits the water mesh when empty.
    #[test]
    fn tumbler_builds_valid_glass_and_water_meshes() {
        let filled = tumbler(81, 0.72);
        assert_eq!(filled.parts.len(), 2);
        assert_eq!(filled.parts[0].material, "glass");
        assert_eq!(filled.parts[1].material, "water");
        assert!(filled.bounds().min.y.abs() < 1e-9);
        for part in &filled.parts {
            assert_eq!(part.mesh.validate(), Ok(()));
        }

        let empty = tumbler(81, 0.0);
        assert_eq!(empty.parts.len(), 1);
        assert_eq!(empty.parts[0].material, "glass");
        assert_eq!(empty.parts[0].mesh.validate(), Ok(()));
    }
}
