//! Shadows: which surfaces a light cannot see, and how soft their edges are.
//!
//! ## Shadow mapping
//!
//! A light "sees" the scene from where it stands. Draw the scene from the
//! light's point of view, but instead of colours store, per pixel, how far
//! the nearest surface is from the light: that image is a **shadow map**.
//! Later, when shading a point P, look P up in the map. If the map holds a
//! nearer surface than P, something stands between P and the light, and P
//! is in shadow.
//!
//! Each kind of light needs its own camera:
//!
//! - the **sun** is so far away its rays are parallel, so its camera is
//!   *orthographic*: a box fitted around everything that casts a shadow
//!   ([`sun_view_projection`]);
//! - a **spot** lamp shines into a cone, so a *perspective* camera with the
//!   cone's angle covers it ([`spot_view_projection`]);
//! - a **point** bulb shines everywhere, so it needs six 90° cameras, one
//!   through each face of a cube around it: a **cube map**
//!   ([`cube_face_view_projection`]).
//!
//! The maps here store plain distances in metres (from the bulb, or along
//! the sun's rays), so the comparison and every bias are in metres too.
//!
//! ## Acne and peter-panning
//!
//! A shadow map has finite resolution: one of its texels covers a patch of
//! surface, and on a tilted surface that patch spans a range of distances.
//! Compared naively, a surface then shadows *itself* in stripes ("shadow
//! acne"). The fix is a small allowance, the **depth bias**, which must grow
//! with the tilt ([`depth_bias`]). Too much bias and shadows detach from
//! the objects that cast them ("peter-panning"), so the bias is computed
//! from the texel size and the angle rather than tuned by eye.
//!
//! ## Soft edges
//!
//! Real lights have a size. Seen from the edge of a shadow, part of the
//! bulb is hidden and part is not: that band of partial light is the
//! **penumbra**, and by similar triangles its width is
//! `light size × (receiver − blocker) / blocker` ([`penumbra_width`]). A
//! large bulb, or a blocker close to the light and far from the floor,
//! casts a soft shadow; a pinpoint light casts a hard one.
//!
//! The shader estimates the blocker distance by averaging a few map samples
//! around P, then averages many depth comparisons over a disc of that
//! width (percentage-closer filtering over a [`POISSON_DISK`]). The
//! [`in_shadow`] function is the exact CPU answer for box-shaped occluders,
//! used by the tests.

use simbiguity_math::{float, Mat4, Vec3};

use crate::pick::{Aabb, Ray};
use crate::scene::{LightShape, LightSource};

pub use crate::shadow_cascades::{
    practical_splits, sun_cascades, sun_cascades_sized, Cascade, CascadeView, CASCADE_COUNT,
    CASCADE_LAMBDA, CASCADE_MAP_SIZE, DEFAULT_SHADOW_DISTANCE,
};
pub use crate::shadow_filter::{
    compare_bilinear, filter_lit_fraction, filter_radius_texels, shadow_rotation_angle,
    MIN_FILTER_TEXELS, PCF_TAPS, POISSON_DISK_12,
};

/// The most lights that cast shadows in one frame. Each needs its own map
/// (six for a point light), so this bounds the cost of a frame.
pub const MAX_SHADOWS: usize = 4;

/// Pixels across a sun or spot shadow map.
pub const MAP_SIZE: u32 = 1024;

/// Pixels across each of the six faces of a point light's cube map.
pub const CUBE_SIZE: u32 = 512;

/// The render target id of shadow cube slot 0; point-light cube slot `s` is
/// `FIRST_TARGET + s`. Well clear of the HDR pipeline's targets
/// ([`crate::pipeline`]).
pub const FIRST_TARGET: u32 = 16;

/// The shared [`crate::commands::TargetFormat::ShadowMap`] 2D texture-array
/// target holding all flat (sun, spot, projector, rect-area) shadow maps:
/// layer `s` (`0..MAX_SHADOWS`) holds slot `s`.
pub const ARRAY_TARGET: u32 = FIRST_TARGET + MAX_SHADOWS as u32;

/// The distance a shadow map is cleared to: "nothing in the way".
pub const FAR: f32 = 1.0e30;

/// How near a positional light's shadow camera starts, metres.
pub const NEAR: f64 = 0.02;

/// The widest penumbra (and blocker search) the shader filters, in texels.
/// Wider would cost more samples than the frame can spend.
pub const MAX_FILTER_TEXELS: f64 = 24.0;

/// The bias every comparison gets, in texels, before any tilt.
pub const BIAS_CONSTANT: f64 = 0.5;

/// How much bias each unit of `tan θ` (surface tilt from the light) adds,
/// in texels, per texel the filter reaches out.
pub const BIAS_SLOPE: f64 = 1.0;

/// Base normal-offset shadow bias in texels (applied along the surface normal
/// before sampling the shadow map, so grazing ceilings never shadow themselves).
pub const NORMAL_BIAS_BASE: f64 = 1.5;

/// Slope-dependent normal-offset shadow bias in texels, multiplied by
/// `sin θ = √(1 − (n·l)²)` so tilted surfaces shift cleanly off quantized
/// shadow texel staircases without peter-panning at normal incidence.
pub const NORMAL_BIAS_SLOPE: f64 = 2.0;

/// The steepest tilt the bias follows (`tan θ`, about 76°). Beyond it, a
/// surface is nearly edge-on to the light and almost unlit anyway.
pub const MAX_SLOPE: f64 = 4.0;

/// The sun's angular radius as seen from Earth, radians (0.27°). Its
/// tangent is the sun's "size" for [`penumbra_width`].
pub const SUN_ANGULAR_RADIUS: f64 = 0.00465;

/// Sixteen points spread evenly over the unit disc with no two too close (a
/// Poisson-disc pattern). Averaging shadow tests at these offsets softens an
/// edge without the regular banding a grid would give. The shader holds
/// the same table.
pub const POISSON_DISK: [[f64; 2]; 16] = [
    [-0.942_016, -0.399_062],
    [0.945_586, -0.768_907],
    [-0.094_184, -0.929_389],
    [0.344_959, 0.293_878],
    [-0.915_886, 0.457_714],
    [-0.815_442, -0.879_125],
    [-0.382_775, 0.276_768],
    [0.974_844, 0.756_484],
    [0.443_233, -0.975_116],
    [0.537_430, -0.473_734],
    [-0.264_969, -0.418_930],
    [0.791_975, 0.190_909],
    [-0.241_888, 0.997_065],
    [-0.814_100, 0.914_376],
    [0.199_841, 0.786_414],
    [0.143_832, -0.141_008],
];

/// A light that casts shadows: which of the scene's lights, and how big its
/// glowing part is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shadow {
    /// Index into [`crate::Scene::lights`].
    pub light: usize,
    /// How big the light is. For a bulb or a lamp, the radius of its
    /// glowing part in metres (a 60 W pearl bulb is about 0.03). For the
    /// sun, its angular radius in radians ([`SUN_ANGULAR_RADIUS`]); a
    /// hazy sky is effectively a much bigger sun. Zero gives hard edges.
    pub size: f64,
}

/// How a shadow map is laid out, which decides the shader's lookup.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum MapKind {
    /// One orthographic image; distances measured along the sun's rays.
    Sun = 0,
    /// One perspective image; distances from the lamp.
    Spot = 1,
    /// Six perspective images in a cube; distances from the bulb.
    Point = 2,
}

/// Everything a frame needs to draw and sample one shadow map.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ShadowMap {
    /// Which layout.
    pub kind: MapKind,
    /// Pixels across (each face, for a cube; total atlas side for cascaded sun).
    pub size: u32,
    /// World → clip for each image: `[0]` for single sun/spot maps, `[0..3]`
    /// for a cascaded sun map, and all six cube faces (in [`CUBE_FACES`] order)
    /// for a point light.
    pub view_proj: [Mat4; 6],
    /// What the depth pass needs to measure distance: the light's position
    /// and `1`, or for the sun the direction toward it and `0`.
    pub light: [f64; 4],
    /// What the shader needs to sample it: world size of one texel (at 1 m
    /// from the light, for perspective maps; absolute for the sun), the
    /// light's [`Shadow::size`] (as `tan` of its angular radius for the
    /// sun), the [`MapKind`], and the map's pixel count across.
    pub params: [f64; 4],
    /// Number of cascades packed in this map (`0` for non-cascaded maps,
    /// [`CASCADE_COUNT`] for a cascaded directional map).
    pub cascade_count: u8,
    /// Far view-depth split distance (metres) for each cascade.
    pub cascade_splits: [f32; CASCADE_COUNT],
    /// World-space texel width (metres) for each cascade.
    pub cascade_texels: [f32; CASCADE_COUNT],
    /// Unit camera forward vector used to compute view-space depth for cascade
    /// selection.
    pub camera_forward: [f32; 3],
    /// Camera near plane distance (metres) for cascade blend bands.
    pub camera_near: f32,
}

impl ShadowMap {
    /// An unused slot: no pixels, and every camera and parameter all
    /// zeros (all-zero, rather than identity, so the WASM binary stores no
    /// data for the empty slots a frame starts from).
    pub const NONE: ShadowMap = ShadowMap {
        kind: MapKind::Sun,
        size: 0,
        view_proj: [Mat4 { m: [0.0; 16] }; 6],
        light: [0.0; 4],
        params: [0.0; 4],
        cascade_count: 0,
        cascade_splits: [0.0; CASCADE_COUNT],
        cascade_texels: [0.0; CASCADE_COUNT],
        camera_forward: [0.0; 3],
        camera_near: 0.0,
    };

    /// How many images this map is drawn as: six for a cube, else one.
    pub fn faces(&self) -> usize {
        if self.kind == MapKind::Point {
            6
        } else {
            1
        }
    }

    /// Whether this slot packs multiple directional shadow cascades in a 2×2
    /// quadrant atlas.
    pub fn is_cascaded(&self) -> bool {
        self.kind == MapKind::Sun && self.cascade_count > 1
    }

    /// Pixel resolution of each cascade quadrant (half the atlas side when
    /// cascaded, else `self.size`).
    pub fn quadrant_size(&self) -> u32 {
        if self.is_cascaded() {
            (self.size / 2).max(16)
        } else {
            self.size
        }
    }
}

/// An orthographic projection: the box `[left, right] × [bottom, top]`
/// between `near` and `far` (distances along −z) is squeezed into the
/// clip cube `[-1, 1]³`, with no perspective: far things stay their size.
/// OpenGL's convention, like [`Mat4::perspective`].
pub fn orthographic(left: f64, right: f64, bottom: f64, top: f64, near: f64, far: f64) -> Mat4 {
    let mut m = [0.0; 16];
    m[0] = 2.0 / (right - left);
    m[5] = 2.0 / (top - bottom);
    m[10] = -2.0 / (far - near);
    m[12] = -(right + left) / (right - left);
    m[13] = -(top + bottom) / (top - bottom);
    m[14] = -(far + near) / (far - near);
    m[15] = 1.0;
    Mat4 { m }
}

/// An "up" for a camera looking along `dir`: world up, unless `dir` is
/// (nearly) vertical, where up would be parallel to the view and useless.
pub(crate) fn up_for(dir: Vec3) -> Vec3 {
    if float::abs(dir.y) > 0.99 {
        Vec3::Z
    } else {
        Vec3::Y
    }
}

/// The sun's shadow camera: looking along its rays (`toward` points *at*
/// the sun), orthographic, its box fitted around the sphere that holds
/// `bounds`. Fitting a sphere rather than the box itself keeps the map the
/// same size from every sun angle, so shadows do not swim as the sun moves.
pub fn sun_view_projection(toward: Vec3, bounds: &Aabb) -> Mat4 {
    let toward = toward.normalize().unwrap_or(Vec3::Y);
    let centre = (bounds.min + bounds.max) * 0.5;
    let r = ((bounds.max - bounds.min) * 0.5).length().max(0.01);
    let eye = centre + toward * (r + 1.0);
    let view = Mat4::look_at(eye, centre, up_for(toward));
    orthographic(-r, r, -r, r, 0.5, 2.0 * r + 1.5) * view
}

/// The width of the sun's shadow box (its sides are `2r`, `r` the radius
/// of the sphere around `bounds`): one texel is this over [`MAP_SIZE`].
pub fn sun_extent(bounds: &Aabb) -> f64 {
    2.0 * ((bounds.max - bounds.min) * 0.5).length().max(0.01)
}

/// The field of view (radians) a spot lamp's shadow camera needs to see
/// its whole cone of half-angle `outer`, with a little to spare, capped
/// below 180° where a perspective camera breaks down.
pub fn spot_fov(outer: f64) -> f64 {
    (2.0 * outer + 0.1).min(2.6)
}

/// A spot lamp's shadow camera: at the lamp, looking down its `axis`, wide
/// enough for a cone of half-angle `outer`, seeing from [`NEAR`] to `far`.
pub fn spot_view_projection(position: Vec3, axis: Vec3, outer: f64, far: f64) -> Mat4 {
    let axis = axis.normalize().unwrap_or(Vec3::new(0.0, -1.0, 0.0));
    let view = Mat4::look_at(position, position + axis, up_for(axis));
    Mat4::perspective(spot_fov(outer), 1.0, NEAR, far) * view
}

/// The six cube faces in the GPU's order (+x, −x, +y, −y, +z, −z): the
/// direction each looks and the "up" each uses. The odd-looking ups are
/// the cube-map convention every GPU follows, so the images line up with
/// the way it samples them (checked in `cube_faces_match_gpu_sampling`).
pub const CUBE_FACES: [(Vec3, Vec3); 6] = [
    (Vec3::new(1.0, 0.0, 0.0), Vec3::new(0.0, -1.0, 0.0)),
    (Vec3::new(-1.0, 0.0, 0.0), Vec3::new(0.0, -1.0, 0.0)),
    (Vec3::new(0.0, 1.0, 0.0), Vec3::new(0.0, 0.0, 1.0)),
    (Vec3::new(0.0, -1.0, 0.0), Vec3::new(0.0, 0.0, -1.0)),
    (Vec3::new(0.0, 0.0, 1.0), Vec3::new(0.0, -1.0, 0.0)),
    (Vec3::new(0.0, 0.0, -1.0), Vec3::new(0.0, -1.0, 0.0)),
];

/// Face `face` (`0..6`, [`CUBE_FACES`] order) of a point light's cube: a
/// square 90° camera at `position`. Six of them see every direction once.
pub fn cube_face_view_projection(position: Vec3, face: usize, far: f64) -> Mat4 {
    let (dir, up) = CUBE_FACES[face % 6];
    let view = Mat4::look_at(position, position + dir, up);
    Mat4::perspective(core::f64::consts::FRAC_PI_2, 1.0, NEAR, far) * view
}

/// The farthest any part of `bounds` is from `p`, plus a little: how far a
/// positional light's shadow camera must see.
fn far_from(p: Vec3, bounds: &Aabb) -> f64 {
    let dx = float::abs(p.x - bounds.min.x).max(float::abs(p.x - bounds.max.x));
    let dy = float::abs(p.y - bounds.min.y).max(float::abs(p.y - bounds.max.y));
    let dz = float::abs(p.z - bounds.min.z).max(float::abs(p.z - bounds.max.z));
    (Vec3::new(dx, dy, dz).length() + 0.1).max(NEAR * 10.0)
}

/// The shadow map for `light` of size `size` (see [`Shadow::size`]),
/// covering the shadow casters inside `bounds`.
pub fn plan(light: &LightSource, size: f64, bounds: &Aabb) -> ShadowMap {
    let resolution = match light.without_spectrum() {
        LightSource::Point { .. } => CUBE_SIZE,
        LightSource::Area { shape, .. } if !matches!(shape, LightShape::Rect { .. }) => CUBE_SIZE,
        _ => MAP_SIZE,
    };
    plan_sized(light, size, bounds, resolution)
}

/// Like [`plan`], using an explicit per-face pixel resolution `resolution`
/// chosen by the shadow-atlas budget allocator ([`crate::shadow_pass`]).
pub fn plan_sized(light: &LightSource, size: f64, bounds: &Aabb, resolution: u32) -> ShadowMap {
    plan_sized_with_camera(light, size, bounds, resolution, None)
}

/// Like [`plan_sized`], using `view` when provided to build a three-cascade
/// directional shadow map for [`LightSource::Sun`] packed into one square atlas
/// of side `resolution` (four `resolution / 2` quadrants). Falls back to a
/// single [`sun_view_projection`] map when `view` is `None`.
#[inline(never)]
pub fn plan_sized_with_camera(
    light: &LightSource,
    size: f64,
    bounds: &Aabb,
    resolution: u32,
    view: Option<&CascadeView>,
) -> ShadowMap {
    let res = resolution.max(16);
    let mut map = ShadowMap::NONE;
    map.view_proj = [Mat4::IDENTITY; 6];
    map.size = res;
    match light.without_spectrum() {
        LightSource::Sun { direction, .. } => {
            let d = direction.normalize().unwrap_or(Vec3::Y);
            map.kind = MapKind::Sun;
            map.light = [d.x, d.y, d.z, 0.0];
            #[cfg(any(feature = "sun-cascades", feature = "outdoor"))]
            let used_cascades = if let Some(cv) = view {
                crate::shadow_cascades::populate_cascaded_sun_map(
                    &mut map, d, size, bounds, res, cv,
                );
                true
            } else {
                false
            };
            #[cfg(not(any(feature = "sun-cascades", feature = "outdoor")))]
            let used_cascades = false;
            if !used_cascades {
                map.view_proj[0] = sun_view_projection(d, bounds);
                map.params = [
                    sun_extent(bounds) / f64::from(res),
                    float::tan(size),
                    MapKind::Sun as u32 as f64,
                    f64::from(res),
                ];
            }
            map
        }
        LightSource::Spot {
            position,
            direction,
            outer,
            range,
            ..
        } => {
            let far = clip_far(far_from(position, bounds), range);
            map.kind = MapKind::Spot;
            map.view_proj[0] = spot_view_projection(position, direction, outer, far);
            map.light = [position.x, position.y, position.z, 1.0];
            map.params = [
                2.0 * float::tan(spot_fov(outer) / 2.0) / f64::from(res),
                size,
                MapKind::Spot as u32 as f64,
                f64::from(res),
            ];
            map
        }
        LightSource::Projector {
            position,
            direction,
            half_width,
            half_height,
            range,
            ..
        } => {
            let corner = float::atan(float::sqrt(
                half_width * half_width + half_height * half_height,
            ));
            let spot = LightSource::Spot {
                position,
                direction,
                lumens: 0.0,
                inner: corner,
                outer: corner,
                range,
                color: [1.0; 3],
            };
            plan_sized_with_camera(&spot, size, bounds, res, view)
        }
        LightSource::Point {
            position, range, ..
        } => {
            let far = clip_far(far_from(position, bounds), range);
            for (face, m) in map.view_proj.iter_mut().enumerate() {
                *m = cube_face_view_projection(position, face, far);
            }
            map.kind = MapKind::Point;
            map.light = [position.x, position.y, position.z, 1.0];
            map.params = [
                2.0 / f64::from(res),
                size,
                MapKind::Point as u32 as f64,
                f64::from(res),
            ];
            map
        }
        LightSource::Area {
            position,
            shape,
            range,
            ..
        } => match shape {
            LightShape::Rect { right, up, .. } => {
                let normal = right.cross(up).normalize().unwrap_or(-Vec3::Y);
                let wide_cone = 1.25;
                let spot = LightSource::Spot {
                    position,
                    direction: normal,
                    lumens: 0.0,
                    inner: wide_cone,
                    outer: wide_cone,
                    range,
                    color: [1.0; 3],
                };
                plan_sized_with_camera(&spot, size, bounds, res, view)
            }
            LightShape::Point | LightShape::Sphere { .. } | LightShape::Tube { .. } => {
                let pt = LightSource::Point {
                    position,
                    lumens: 0.0,
                    range,
                    color: [1.0; 3],
                };
                plan_sized_with_camera(&pt, size, bounds, res, view)
            }
        },
        #[cfg(feature = "spectral-shading")]
        LightSource::Spectral { .. } => map,
    }
}

/// A light's range, if it has a real one, caps how far its camera sees.
fn clip_far(far: f64, range: f64) -> f64 {
    if range.is_finite() && range > NEAR * 10.0 {
        far.min(range)
    } else {
        far
    }
}

/// `tan θ` for a surface facing the light at `n_dot_l = cos θ`, capped at
/// [`MAX_SLOPE`] so grazing surfaces do not run away to infinity.
pub fn slope(n_dot_l: f64) -> f64 {
    let c = n_dot_l.clamp(0.05, 1.0);
    (float::sqrt(1.0 - c * c) / c).min(MAX_SLOPE)
}

/// The depth bias, metres, for a surface whose shadow-map texel spans
/// `texel` metres and which faces the light at `n_dot_l` (the cosine of its
/// tilt θ from the light).
///
/// One texel stores one distance for a patch `texel` metres across, and
/// across that patch a surface tilted by θ recedes `texel · tan θ` from the
/// light. So the allowance is a constant [`BIAS_CONSTANT`] texels plus
/// [`BIAS_SLOPE`] `· tan θ` texels ([`slope`]).
///
/// Soft shadows sample the map up to many texels away, where a tilted
/// surface is farther still. Rather than inflate this bias by the filter's
/// width (which would detach shadows from their casters), the shader
/// follows the surface: at an offset `o` across the light's rays it
/// expects the receiver `o · n / cos θ` farther away
/// ([`receiver_depth_at`]) and compares against that.
pub fn depth_bias(texel: f64, n_dot_l: f64) -> f64 {
    texel * (BIAS_CONSTANT + BIAS_SLOPE * slope(n_dot_l))
}

/// World-space normal-offset distance (metres) scaled by shadow-map texel
/// size and surface tilt `sin θ = √(1 − (n·l)²)`.
///
/// Shifting the shadow lookup point to `p = x + n · normal_offset_bias(texel, nl)`
/// lifts grazing surfaces (such as a flat ceiling above a chandelier) off their
/// own quantized shadow-map texel staircase, eliminating banded shadow acne
/// without detaching contact edges on surfaces facing the light.
pub fn normal_offset_bias(texel: f64, n_dot_l: f64) -> f64 {
    let c = n_dot_l.clamp(0.0, 1.0);
    let sin_theta = float::sqrt((1.0 - c * c).max(0.0));
    texel * (NORMAL_BIAS_BASE + NORMAL_BIAS_SLOPE * sin_theta)
}

/// The distance from the light of the receiving surface at an offset
/// `offset` (perpendicular to the light's rays) from a point `depth` metres
/// away, for a flat surface with normal `normal` facing the light at
/// `n_dot_l`: `depth + (offset · normal) / cos θ`, the cosine floored so a
/// grazing surface follows at most [`MAX_SLOPE`].
pub fn receiver_depth_at(depth: f64, offset: Vec3, normal: Vec3, n_dot_l: f64) -> f64 {
    let floor = 1.0 / float::sqrt(1.0 + MAX_SLOPE * MAX_SLOPE);
    depth + offset.dot(normal) / n_dot_l.max(floor)
}

/// Exact distance from a positional light at `light_pos` along the ray through
/// `p + offset` to the flat receiver plane passing through `p` with unit normal
/// `normal`.
///
/// For perspective shadow maps (point cube maps and spot lamps), the linear
/// orthographic approximation [`receiver_depth_at`] diverges at grazing angles
/// by `O(|offset|² / (d · cos²θ))`, producing concentric self-shadowing bands
/// on flat ceilings above a lamp. Intersecting the perspective ray with the
/// receiver plane gives the exact distance `((p − light_pos) · (-n)) / (dir · (-n))`
/// (clamped to a safe envelope around `dr` near silhouettes).
pub fn receiver_depth_perspective(
    light_pos: Vec3,
    p: Vec3,
    offset: Vec3,
    normal: Vec3,
    dr: f64,
) -> f64 {
    let sample_vec = (p + offset) - light_pos;
    let Some(sample_dir) = sample_vec.normalize() else {
        return dr;
    };
    let denom = sample_dir.dot(-normal);
    let plane_dist = (p - light_pos).dot(-normal);
    let max_delta = MAX_SLOPE * offset.length();
    if denom <= 0.05 || plane_dist <= 0.0 {
        return dr;
    }
    let exact = plane_dist / denom;
    simbiguity_math::clamp_f64(exact, (dr - max_delta).max(NEAR), dr + max_delta)
}

/// The width of the penumbra, metres, cast on a surface `receiver` metres
/// from the light by an edge `blocker` metres from it, for a light of size
/// `size` ([`Shadow::size`]).
///
/// By similar triangles, the two rays from opposite edges of a bulb of
/// radius `R` that graze the blocker's edge spread apart by
/// `R · (receiver − blocker) / blocker` by the time they reach the
/// receiver. The sun is infinitely far away, so its rays spread at a fixed
/// angle: `tan(angular radius) · (receiver − blocker)`.
pub fn penumbra_width(size: f64, receiver: f64, blocker: f64, sun: bool) -> f64 {
    let gap = (receiver - blocker).max(0.0);
    if sun {
        size * gap
    } else {
        size * gap / blocker.max(NEAR)
    }
}

/// Whether `point` is in shadow from `light`, with `occluders` as boxes:
/// the exact answer a shadow map approximates. Cast a ray from the point
/// toward the light; it is shadowed if any box is hit before the light is
/// reached (the sun is never reached, so any hit counts).
pub fn in_shadow(point: Vec3, occluders: &[Aabb], light: &LightSource) -> bool {
    let (dir, reach) = match light.without_spectrum() {
        LightSource::Sun { direction, .. } => (direction, f64::INFINITY),
        LightSource::Point { position, .. }
        | LightSource::Spot { position, .. }
        | LightSource::Projector { position, .. }
        | LightSource::Area { position, .. } => {
            let to = position - point;
            (to, to.length())
        }
        #[cfg(feature = "spectral-shading")]
        LightSource::Spectral { .. } => return false,
    };
    let Some(dir) = dir.normalize() else {
        return false;
    };
    // Start a hair off the surface so a point on a box's face is not
    // shadowed by that same box.
    let ray = Ray {
        origin: point + dir * 1e-9,
        dir,
    };
    occluders
        .iter()
        .any(|b| b.intersect(&ray).is_some_and(|t| t < reach))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64) -> bool {
        float::abs(a - b) < 1e-9
    }

    /// A 1 m table top: x and z from −0.5 to 0.5, 1 m to 1.1 m up.
    fn table() -> Aabb {
        Aabb {
            min: Vec3::new(-0.5, 1.0, -0.5),
            max: Vec3::new(0.5, 1.1, 0.5),
        }
    }

    fn noon() -> LightSource {
        LightSource::Sun {
            direction: Vec3::Y,
            lux: 100_000.0,
            color: [1.0; 3],
        }
    }

    fn bulb(at: Vec3) -> LightSource {
        LightSource::Point {
            position: at,
            lumens: 800.0,
            range: f64::INFINITY,
            color: [1.0; 3],
        }
    }

    /// The clip-space `w` of `p` under `m`: positive in front of the camera.
    fn clip_w(m: &Mat4, p: Vec3) -> f64 {
        m.get(3, 0) * p.x + m.get(3, 1) * p.y + m.get(3, 2) * p.z + m.get(3, 3)
    }

    /// With the sun straight overhead, the floor right under a table is in
    /// its shadow: the ray up from the floor hits the table top. 1 means
    /// shadowed.
    #[test]
    fn point_under_box_is_shadowed() {
        let shadowed = in_shadow(Vec3::ZERO, &[table()], &noon());
        assert_eq!(u8::from(shadowed), 1);
    }

    /// A step to the side of the table, the noon sun's ray up misses the
    /// table top, so the floor there is lit. 0 means lit.
    #[test]
    fn point_beside_box_is_lit() {
        let shadowed = in_shadow(Vec3::new(1.0, 0.0, 0.0), &[table()], &noon());
        assert_eq!(u8::from(shadowed), 0);
    }

    /// A bulb only casts shadows from things *between* it and the surface:
    /// with the bulb below the table top, the floor under it is lit, and
    /// the top's own upper face is not shadowed by the top itself.
    #[test]
    fn only_occluders_before_the_light_count() {
        let low = bulb(Vec3::new(0.0, 0.5, 0.0));
        assert!(!in_shadow(Vec3::ZERO, &[table()], &low));
        let high = bulb(Vec3::new(0.0, 2.0, 0.0));
        assert!(in_shadow(Vec3::ZERO, &[table()], &high));
        assert!(!in_shadow(Vec3::new(0.0, 1.1, 0.0), &[table()], &high));
    }

    /// The six 90° cameras of a bulb's cube map see every direction exactly
    /// once: no gaps (a direction no face sees would never be shadowed) and
    /// no overlaps. Two hundred directions spread over the sphere (a
    /// Fibonacci spiral) each land inside exactly one face. 1 means all did.
    #[test]
    fn cube_faces_cover_the_sphere() {
        let at = Vec3::new(0.3, 1.2, -0.4);
        let golden = core::f64::consts::PI * (3.0 - float::sqrt(5.0));
        let mut all_once = true;
        for i in 0..200 {
            let y = 1.0 - 2.0 * (f64::from(i) + 0.5) / 200.0;
            let r = float::sqrt(1.0 - y * y);
            let a = golden * f64::from(i);
            let d = Vec3::new(r * float::cos(a), y, r * float::sin(a));
            let p = at + d;
            let seen = (0..6)
                .filter(|&f| {
                    let m = cube_face_view_projection(at, f, 10.0);
                    let n = m.transform_point(p);
                    clip_w(&m, p) > 0.0 && float::abs(n.x) < 1.0 && float::abs(n.y) < 1.0
                })
                .count();
            all_once &= seen == 1;
        }
        assert_eq!(u8::from(all_once), 1);
    }

    /// Each face's image must line up with how a GPU reads a cube map. For
    /// a direction `r` whose biggest component (`ma`) picks the face, the
    /// GPU reads image position `(sc, tc) / |ma|` from a fixed table (the
    /// OpenGL specification's): e.g. on +x, `sc = −z`, `tc = −y`. A face
    /// drawn upside down would put every shadow in the wrong place.
    #[test]
    fn cube_faces_match_gpu_sampling() {
        // A direction leaning toward each face, then the table's (sc, tc).
        let r = Vec3::new(0.2, -0.3, 0.1);
        let table = |face: usize, d: Vec3| match face {
            0 => (-d.z, -d.y),
            1 => (d.z, -d.y),
            2 => (d.x, d.z),
            3 => (d.x, -d.z),
            4 => (d.x, -d.y),
            _ => (-d.x, -d.y),
        };
        for (face, (dir, _)) in CUBE_FACES.iter().enumerate() {
            let d = *dir + r;
            let ma = float::abs(d.dot(*dir));
            let (sc, tc) = table(face, d);
            let n = cube_face_view_projection(Vec3::ZERO, face, 10.0).transform_point(d);
            assert!(
                close(n.x, sc / ma) && close(n.y, tc / ma),
                "face {face}: {n:?}"
            );
        }
    }

    /// An orthographic box maps its own corners to the corners of the clip
    /// cube: x from −2 to 2 becomes −1 to 1, and a point `near` metres in
    /// front lands on depth −1, one `far` metres away on +1.
    #[test]
    fn orthographic_maps_the_box_to_the_clip_cube() {
        let m = orthographic(-2.0, 2.0, -1.0, 1.0, 1.0, 5.0);
        let a = m.transform_point(Vec3::new(-2.0, -1.0, -1.0));
        let b = m.transform_point(Vec3::new(2.0, 1.0, -5.0));
        assert!(close(a.x, -1.0) && close(a.y, -1.0) && close(a.z, -1.0));
        assert!(close(b.x, 1.0) && close(b.y, 1.0) && close(b.z, 1.0));
    }

    /// The sun's camera keeps every caster inside its image, whatever angle
    /// the sun comes from: all eight corners of the table land in clip
    /// space for a low morning sun.
    #[test]
    fn the_suns_camera_holds_every_caster() {
        let m = sun_view_projection(Vec3::new(0.8, 0.3, 0.2), &table());
        let t = table();
        for i in 0..8 {
            let pick = |bit: usize, lo: f64, hi: f64| if i & bit == 0 { lo } else { hi };
            let c = Vec3::new(
                pick(1, t.min.x, t.max.x),
                pick(2, t.min.y, t.max.y),
                pick(4, t.min.z, t.max.z),
            );
            let n = m.transform_point(c);
            let inside = |v: f64| float::abs(v) <= 1.0;
            assert!(inside(n.x) && inside(n.y) && inside(n.z), "{n:?}");
        }
    }

    /// A surface facing the light head-on (cos θ = 1) only needs the
    /// constant half-texel bias: 0.01 m texels give 0.005 m. At 45°
    /// (tan θ = 1) it recedes one more texel per texel: 0.015 m.
    #[test]
    fn bias_grows_with_tilt() {
        assert!(close(depth_bias(0.01, 1.0), 0.005));
        let cos45 = float::sqrt(0.5);
        assert!(close(slope(cos45), 1.0));
        assert!(close(depth_bias(0.01, cos45), 0.015));
    }

    /// A surface almost edge-on to the light would need an endless bias
    /// (tan 90° is infinite); it is capped at MAX_SLOPE so shadows never
    /// detach from their casters.
    #[test]
    fn bias_is_capped_at_grazing_angles() {
        assert_eq!(slope(0.0), MAX_SLOPE);
        assert!(close(
            depth_bias(0.01, 0.0),
            0.01 * (BIAS_CONSTANT + MAX_SLOPE)
        ));
    }

    /// Following a floor tilted 45° from the light: one centimetre across
    /// the light's rays, toward the side the floor faces, the floor is
    /// `(0.01 · cos 45°) / cos 45° = 0.01` m farther from the light (tan 45°
    /// is 1, so it recedes as far as you step).
    #[test]
    fn receivers_are_followed_across_the_filter() {
        let cos45 = float::sqrt(0.5);
        let n = Vec3::new(0.0, cos45, cos45);
        let d = receiver_depth_at(2.0, Vec3::new(0.0, 0.0, 0.01), n, cos45);
        assert!(close(d, 2.01));
        assert!(close(receiver_depth_at(2.0, Vec3::ZERO, n, cos45), 2.0));
    }

    /// Similar triangles: a bulb of 3 cm radius hangs 1.6 m above the
    /// floor, over a seat 0.47 m high. The seat's edge is 1.13 m from the
    /// bulb, the floor 1.6 m, so the penumbra is 0.03 × (1.6 − 1.13) / 1.13
    /// ≈ 1.25 cm. A pinpoint bulb (size 0) gives a hard edge.
    #[test]
    fn penumbra_follows_similar_triangles() {
        let w = penumbra_width(0.03, 1.6, 1.13, false);
        assert!(close(w, 0.03 * 0.47 / 1.13));
        assert!(float::abs(w - 0.0125) < 1e-4);
        assert_eq!(penumbra_width(0.0, 1.6, 1.13, false), 0.0);
    }

    /// The sun is so far away that its penumbra only grows with the gap
    /// between blocker and floor: a window bar 2 m above the floor, with
    /// the real sun (tan 0.27° ≈ 0.00465), casts a band about 9.3 mm wide.
    #[test]
    fn sun_penumbra_grows_with_the_gap() {
        let t = float::tan(SUN_ANGULAR_RADIUS);
        let w = penumbra_width(t, 3.0, 1.0, true);
        assert!(close(w, 2.0 * t));
        assert!(float::abs(w - 0.0093) < 1e-4);
    }

    /// Each light gets the right kind of map: a flat sun map with one
    /// camera, a cube with six for a bulb, both reporting their kind to
    /// the shader in `params[2]`.
    #[test]
    fn plan_picks_the_map_for_each_light() {
        let sun = plan(&noon(), SUN_ANGULAR_RADIUS, &table());
        assert_eq!(
            (sun.kind, sun.faces(), sun.size),
            (MapKind::Sun, 1, MAP_SIZE)
        );
        assert_eq!(sun.light[3], 0.0);
        let cube = plan(&bulb(Vec3::new(0.0, 2.0, 0.0)), 0.03, &table());
        assert_eq!(
            (cube.kind, cube.faces(), cube.size),
            (MapKind::Point, 6, CUBE_SIZE)
        );
        assert_eq!(cube.params[2], MapKind::Point as u32 as f64);
        assert_eq!(cube.light, [0.0, 2.0, 0.0, 1.0]);
    }

    /// A spot lamp's camera is a perspective cone; a lamp aimed straight
    /// down at the table sees the table's centre in the middle of its map.
    #[test]
    fn a_spot_lamp_looks_down_its_axis() {
        let lamp = LightSource::Spot {
            position: Vec3::new(0.0, 3.0, 0.0),
            direction: Vec3::new(0.0, -1.0, 0.0),
            lumens: 500.0,
            inner: 0.3,
            outer: 0.5,
            range: f64::INFINITY,
            color: [1.0; 3],
        };
        let m = plan(&lamp, 0.02, &table());
        assert_eq!((m.kind, m.faces()), (MapKind::Spot, 1));
        let n = m.view_proj[0].transform_point(Vec3::new(0.0, 1.05, 0.0));
        assert!(float::abs(n.x) < 1e-9 && float::abs(n.y) < 1e-9);
        assert!(close(spot_fov(0.5), 1.1));
        assert_eq!(spot_fov(2.0), 2.6);
    }

    /// A projector casts shadows like a spot lamp whose cone just holds
    /// its picture's corners: aimed down at the table, it gets one
    /// perspective map with the table's centre in the middle, the same
    /// as a spot lamp of that cone. Its cone half-angle is atan of the
    /// corner's tangent, √(0.5² + 0.5²) ≈ 0.707, so about 35.3°.
    #[test]
    fn a_projector_shadows_like_a_spot_holding_its_picture() {
        let projector = LightSource::Projector {
            position: Vec3::new(0.0, 3.0, 0.0),
            direction: Vec3::new(0.0, -1.0, 0.0),
            lux: 0.05,
            throw: 3.0,
            half_width: 0.5,
            half_height: 0.5,
            image: crate::TextureId(0),
            blur: 0.0,
            range: f64::INFINITY,
            color: [1.0; 3],
        };
        let m = plan(&projector, 0.02, &table());
        assert_eq!((m.kind, m.faces()), (MapKind::Spot, 1));
        let n = m.view_proj[0].transform_point(Vec3::new(0.0, 1.05, 0.0));
        assert!(float::abs(n.x) < 1e-9 && float::abs(n.y) < 1e-9);
        let corner = float::atan(float::sqrt(0.5f64 * 0.5 + 0.5 * 0.5));
        let spot = LightSource::Spot {
            position: Vec3::new(0.0, 3.0, 0.0),
            direction: Vec3::new(0.0, -1.0, 0.0),
            lumens: 0.0,
            inner: corner,
            outer: corner,
            range: f64::INFINITY,
            color: [1.0; 3],
        };
        assert_eq!(m.view_proj, plan(&spot, 0.02, &table()).view_proj);
    }

    /// An unused slot draws nothing: zero pixels and one (empty) image.
    #[test]
    fn an_unused_slot_is_empty() {
        assert_eq!(ShadowMap::NONE.size, 0);
        assert_eq!(ShadowMap::NONE.faces(), 1);
    }

    /// The sun's map is as wide as the sphere around the casters: for the
    /// 1 m × 0.1 m × 1 m table top the half-diagonal is
    /// √(0.5² + 0.05² + 0.5²) ≈ 0.709 m, so the box is ≈ 1.418 m across.
    /// A single point still gets a tiny 2 cm box rather than zero width.
    #[test]
    fn sun_extent_is_the_casters_diameter() {
        let expected = 2.0 * float::sqrt(0.5 * 0.5 + 0.05 * 0.05 + 0.5 * 0.5);
        assert!(close(sun_extent(&table()), expected));
        assert!(close(sun_extent(&Aabb::point(Vec3::ZERO)), 0.02));
    }

    /// A lamp 3 m up aimed straight down with a cone of half-angle 0.5 rad:
    /// a point on the floor right under it is in the centre of its map, a
    /// point at the cone's edge (tan 0.5 ≈ 0.546 m out at 1 m below) still
    /// lands inside the image, at tan 0.5 / tan 0.55 ≈ 0.89 of the way to
    /// its border, and a point above the lamp is behind its camera.
    #[test]
    fn spot_camera_sees_its_whole_cone() {
        let at = Vec3::new(0.0, 3.0, 0.0);
        let m = spot_view_projection(at, Vec3::new(0.0, -1.0, 0.0), 0.5, 10.0);
        let centre = m.transform_point(Vec3::ZERO);
        assert!(float::abs(centre.x) < 1e-9 && float::abs(centre.y) < 1e-9);
        let edge = m.transform_point(Vec3::new(float::tan(0.5), 2.0, 0.0));
        let r = float::sqrt(edge.x * edge.x + edge.y * edge.y);
        assert!(close(r, float::tan(0.5) / float::tan(0.55)), "{edge:?}");
        assert!(clip_w(&m, Vec3::new(0.0, 4.0, 0.0)) < 0.0);
    }

    /// `plan_sized` builds a shadow map at the requested resolution tier.
    #[test]
    fn plan_sized_uses_requested_resolution() {
        let spot = LightSource::Spot {
            position: Vec3::new(0.0, 3.0, 0.0),
            direction: Vec3::new(0.0, -1.0, 0.0),
            lumens: 1200.0,
            inner: 0.4,
            outer: 0.7,
            range: 10.0,
            color: [1.0; 3],
        };
        let m = plan_sized(&spot, 0.02, &table(), 256);
        assert_eq!(m.size, 256);
        assert_eq!(m.kind, MapKind::Spot);
    }

    /// Normal-offset shadow bias grows with texel width and at grazing angles,
    /// and `receiver_depth_perspective` computes the exact plane-ray distance
    /// along an offset PCF sample on a tilted receiver.
    #[test]
    fn normal_offset_bias_and_perspective_receiver_depth_are_exact() {
        let head_on = normal_offset_bias(0.01, 1.0);
        let grazing = normal_offset_bias(0.01, 0.1);
        assert!((head_on - 0.01 * NORMAL_BIAS_BASE).abs() < 1e-12);
        assert!(grazing > head_on);

        let light = Vec3::new(0.0, 2.0, 0.0);
        let receiver = Vec3::new(1.0, 3.0, 0.0);
        let n = -Vec3::Y;
        let dr = (receiver - light).length();
        let offset = Vec3::new(0.05, 0.0, 0.0);
        let expected = receiver_depth_perspective(light, receiver, offset, n, dr);
        // Ray along `q = (receiver + offset) - light` hits plane `y = 3.0` at
        // `t = (3.0 - 2.0) / q_dir.y`.
        let q = (receiver + offset) - light;
        let q_dir = q.normalize().unwrap();
        let exact = (3.0 - light.y) / q_dir.y;
        assert!((expected - exact).abs() < 1e-9, "got {expected} vs {exact}");
    }
}
