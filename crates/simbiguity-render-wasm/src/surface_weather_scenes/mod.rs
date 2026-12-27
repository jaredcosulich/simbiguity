//! Simulation-driven surface weather showcase presets for `/demos/materials/`:
//!
//! - [`PRESET_STREET_BEFORE`] (`#scene=streetbefore`): dry street before rain
//!   (dusty asphalt, pale porous sandstone vs sealed granite).
//! - [`PRESET_STREET_DURING`] (`#scene=streetduring`): heavy storm driven by
//!   `simbiguity-weather` + `simbiguity-moisture` (darkened porous masonry,
//!   expanding raindrop ripples in standing puddles, camera-lens rain).
//! - [`PRESET_STREET_AFTER`] (`#scene=streetafter`): one hour after rain driven
//!   by `simbiguity-moisture` Magnus evaporation (drying high spots, calm
//!   mirror-still puddles in hollows, lingering damp in porous stone).
//! - [`PRESET_NIGHT_PUDDLE`] (`#scene=nightpuddle`): calm puddle reflecting a
//!   warm lit mullioned window at night via live reflection probes + SSR.
//! - [`PRESET_FIRST_SNOW`] (`#scene=firstsnow`): first snowfall driven by
//!   `simbiguity-snow` settling on a pitched cottage roof and tree branches
//!   while vertical brick walls, trunk and overhanging eaves remain bare.
//! - [`PRESET_RAIN_WINDOW`] (`#scene=rainwindow`): storm rain streaking down a
//!   misted window pane with cleared vertical trails and refracting beads in
//!   front of a warm lit room.

mod first_snow;
mod night_puddle;
mod rain_window;
mod street;
#[cfg(test)]
mod tests;

use simbiguity_core::{Seconds, Simulation};
use simbiguity_math::{Mat4, Vec3};
use simbiguity_render::probes::GiScene;
use simbiguity_render::{
    catalog_material, Finish, LightSource, Material, MaterialWeather, Mesh, MeshId, NodeId,
    ReflectionProbeSpec, ReflectionProbes, Scene, SkyIbl,
};
use simbiguity_weather::{Climate, WeatherSim};

pub use first_snow::{first_snow_scene, simulate_first_snow};
pub use night_puddle::night_puddle_scene;
pub use rain_window::rain_window_scene;
pub use street::{simulate_street_weather, street_rain_scene, StreetRainPhase};

/// Preset `23`: street before rain (dry porous sandstone vs sealed granite).
pub const PRESET_STREET_BEFORE: u32 = 23;
/// Preset `24`: street during heavy rain (rippling puddles, darkened pores, lens rain).
pub const PRESET_STREET_DURING: u32 = 24;
/// Preset `25`: street one hour after rain (drying high spots, calm mirror puddles).
pub const PRESET_STREET_AFTER: u32 = 25;
/// Preset `26`: calm night puddle reflecting a warm lit window.
pub const PRESET_NIGHT_PUDDLE: u32 = 26;
/// Preset `27`: first snow settling on a cottage roof and tree branches, not walls.
pub const PRESET_FIRST_SNOW: u32 = 27;
/// Preset `28`: rain streaking down a window with a warm lit room behind it.
pub const PRESET_RAIN_WINDOW: u32 = 28;

#[inline(never)]
pub(crate) fn cat_raw(id: &str, rough: f32) -> Material {
    let mut m = catalog_material(id, Finish::Raw, 0.0, 0);
    m.roughness = rough.clamp(0.0, 1.0);
    m
}

#[inline(never)]
pub(crate) fn cat_raw_tinted(id: &str, rough: f32, tint: [f32; 3]) -> Material {
    let mut m = cat_raw(id, rough);
    m.color = [
        m.color[0] * tint[0],
        m.color[1] * tint[1],
        m.color[2] * tint[2],
    ];
    m
}

#[inline(never)]
pub(crate) fn cat_mat(id: &str, polished: bool, seed: u64, rough: f32) -> Material {
    let fin = if polished {
        Finish::Polished
    } else {
        Finish::Raw
    };
    let mut m = catalog_material(id, fin, 0.0, seed);
    m.roughness = rough.clamp(0.0, 1.0);
    m
}

#[inline(never)]
pub(crate) fn cat_glass(id: &str, rough: f32, ior: f32, atten: [f32; 3], dist: f32) -> Material {
    let mut m = cat_raw(id, rough);
    m.transmission = 1.0;
    m.ior = ior.clamp(1.0, 3.0);
    m.attenuation_color = atten.map(|c| c.clamp(0.0, 1.0));
    m.attenuation_distance = dist.max(1e-6);
    m
}

#[inline(never)]
pub(crate) fn add_unit_cube(s: &mut Scene) -> MeshId {
    s.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0)))
}

#[inline(never)]
pub(crate) fn add_sphere(s: &mut Scene, r: f64, rings: u32, segs: u32) -> MeshId {
    s.add_mesh(Mesh::sphere(r, rings, segs))
}

#[inline(never)]
pub(crate) fn add_cyl(s: &mut Scene, r: f64, h: f64, segs: u32) -> MeshId {
    s.add_mesh(Mesh::cylinder(r, h, segs))
}

#[inline(never)]
pub(crate) fn add_point_light(
    s: &mut Scene,
    position: Vec3,
    lumens: f64,
    range: f64,
    color: [f32; 3],
) {
    s.lights.push(LightSource::Point {
        position,
        lumens,
        range,
        color,
    });
}

#[inline(never)]
pub(crate) fn add_sun_light(s: &mut Scene, direction: Vec3, lux: f64, color: [f32; 3]) {
    s.lights.push(LightSource::Sun {
        direction: direction.normalize().unwrap_or(Vec3::Y),
        lux,
        color,
    });
}

#[allow(clippy::too_many_arguments)]
#[inline(never)]
pub(crate) fn add_spot_light(
    s: &mut Scene,
    position: Vec3,
    direction: Vec3,
    lumens: f64,
    inner_deg: f64,
    outer_deg: f64,
    color: [f32; 3],
) {
    s.lights.push(LightSource::Spot {
        position,
        direction,
        lumens,
        inner: inner_deg.to_radians(),
        outer: outer_deg.to_radians(),
        range: f64::INFINITY,
        color,
    });
}

#[inline(never)]
pub(crate) fn add_shadow(s: &mut Scene, light: usize, size: f64) {
    s.shadows.push(simbiguity_render::Shadow { light, size });
}

#[inline(never)]
pub(crate) fn scene_black() -> Scene {
    let mut s = Scene::new();
    s.clear = [0.0, 0.0, 0.0, 1.0];
    s
}

#[inline(never)]
pub(crate) fn scene_with(ev100: f64, ambient_lux: f64, clear: [f32; 4]) -> Scene {
    let mut s = Scene::new();
    s.ev100 = ev100;
    s.ambient_lux = ambient_lux;
    s.clear = clear;
    s
}

#[inline(never)]
pub(crate) fn build_studio_room(
    ev100: f64,
    ambient_lux: f64,
    clear: [f32; 4],
    floor: Material,
    wall: Material,
    wall_z: f64,
) -> Scene {
    let mut s = scene_with(ev100, ambient_lux, clear);
    let slab = add_unit_cube(&mut s);
    add_block(
        &mut s,
        slab,
        Vec3::new(0.0, -0.01, 0.5),
        Vec3::new(8.0, 0.02, 5.0),
        floor,
    );
    add_block(
        &mut s,
        slab,
        Vec3::new(0.0, 1.5, wall_z),
        Vec3::new(8.0, 3.0, 0.04),
        wall,
    );
    s
}

#[inline(never)]
pub(crate) fn rot_axis(axis: Vec3, angle: f64) -> Mat4 {
    Mat4::rotation(simbiguity_math::Quat::from_axis_angle(axis, angle))
}

#[inline(never)]
pub(crate) fn unlit_glow(color: [f32; 3]) -> Material {
    let mut m = Material::unlit(color);
    m.emissive = 1.0;
    m
}

#[inline(never)]
pub(crate) fn apply_look(s: &mut Scene, scale: f64) {
    let mut look = simbiguity_render::Look::realistic();
    if scale > 0.0 {
        look.governor.set_scale(scale);
    }
    look.apply_to_scene(s);
}

#[inline(never)]
pub(crate) fn add_at(s: &mut Scene, mesh: MeshId, pos: Vec3, mat: Material) -> NodeId {
    s.add_node(mesh, Mat4::translation(pos), mat)
}

#[inline(never)]
pub(crate) fn add_block(
    s: &mut Scene,
    slab: MeshId,
    centre: Vec3,
    size: Vec3,
    mat: Material,
) -> NodeId {
    s.add_node(slab, Mat4::translation(centre) * Mat4::scale(size), mat)
}

#[inline(never)]
pub(crate) fn add_slab_one(
    s: &mut Scene,
    cube: MeshId,
    min: Vec3,
    max: Vec3,
    mat: Material,
) -> NodeId {
    add_block(s, cube, (min + max) * 0.5, max - min, mat)
}

#[inline(never)]
pub(crate) fn add_slabs(
    s: &mut Scene,
    cube: MeshId,
    mats: &[Material],
    slabs: &[([f32; 3], [f32; 3], u8)],
) {
    for &(lo, hi, m) in slabs {
        if let Some(&mat) = mats.get(m as usize) {
            let min = Vec3::new(f64::from(lo[0]), f64::from(lo[1]), f64::from(lo[2]));
            let max = Vec3::new(f64::from(hi[0]), f64::from(hi[1]), f64::from(hi[2]));
            add_slab_one(s, cube, min, max, mat);
        }
    }
}

#[inline(never)]
pub(crate) fn add_boxes(
    s: &mut Scene,
    slab: MeshId,
    mats: &[Material],
    boxes: &[([f32; 3], [f32; 3], u8)],
) {
    for &(p, sz, m) in boxes {
        if let Some(&mat) = mats.get(m as usize) {
            add_block(
                s,
                slab,
                Vec3::new(f64::from(p[0]), f64::from(p[1]), f64::from(p[2])),
                Vec3::new(f64::from(sz[0]), f64::from(sz[1]), f64::from(sz[2])),
                mat,
            );
        }
    }
}

/// Places a compact static table of `(offset, scale, mesh_idx, mat_idx)` nodes
/// relative to `origin`, avoiding repeated inline `Mat4` construction in WASM.
#[inline(never)]
pub(crate) fn add_placed(
    s: &mut Scene,
    meshes: &[MeshId],
    mats: &[Material],
    origin: Vec3,
    items: &[([f32; 3], [f32; 3], u8, u8)],
) {
    for &(p, sz, mesh_i, mat_i) in items {
        if let (Some(&mesh), Some(&mat)) = (meshes.get(mesh_i as usize), mats.get(mat_i as usize)) {
            let pos = origin + Vec3::new(f64::from(p[0]), f64::from(p[1]), f64::from(p[2]));
            let xform = if sz == [1.0, 1.0, 1.0] {
                Mat4::translation(pos)
            } else {
                Mat4::translation(pos)
                    * Mat4::scale(Vec3::new(
                        f64::from(sz[0]),
                        f64::from(sz[1]),
                        f64::from(sz[2]),
                    ))
            };
            s.add_node(mesh, xform, mat);
        }
    }
}

#[inline(never)]
pub(crate) fn add_street_windows(s: &mut Scene, slab: MeshId, warm: Material, cool: Material) {
    const WINS: &[(f32, f32, [f32; 3], bool)] = &[
        (-2.58, 1.15, [0.06, 1.45, 1.55], false),
        (-2.58, 3.15, [0.06, 1.05, 0.95], false),
        (2.58, 1.15, [0.06, 1.45, 1.55], false),
        (2.58, 3.05, [0.06, 1.05, 0.95], true),
    ];
    for z in [-4.4_f64, -1.8, 0.8] {
        for &(x, y, sz, is_cool) in WINS {
            add_block(
                s,
                slab,
                Vec3::new(f64::from(x), f64::from(y), z),
                Vec3::new(f64::from(sz[0]), f64::from(sz[1]), f64::from(sz[2])),
                if is_cool { cool } else { warm },
            );
        }
    }
}

#[inline(never)]
pub(crate) fn capture_street_probe(
    s: &mut Scene,
    pos: [f64; 3],
    bmin: [f64; 3],
    bmax: [f64; 3],
    blend: f64,
) {
    let spec = ReflectionProbeSpec {
        position: Vec3::new(pos[0], pos[1], pos[2]),
        box_min: Vec3::new(bmin[0], bmin[1], bmin[2]),
        box_max: Vec3::new(bmax[0], bmax[1], bmax[2]),
        blend_distance: blend,
    };
    let mut rp = ReflectionProbes::from_specs(&[spec]);
    let gi = GiScene::from_scene(s);
    rp.capture_all_gi(&gi, s);
    s.reflection_probes = Some(rp);
}

#[derive(Clone, Copy)]
pub(crate) struct MatSpec {
    pub id: &'static str,
    pub polished: bool,
    pub seed: u64,
    pub tint: [f32; 3],
    pub rough: f32,
    pub outdoor_porosity: f32,
    pub exposed: bool,
    pub puddle: f32,
    pub dust: f32,
    pub full_sheet: bool,
}

impl MatSpec {
    pub(super) const fn catalog(id: &'static str, seed: u64, rough: f32, exposed: bool) -> Self {
        Self {
            id,
            polished: false,
            seed,
            tint: [0.0; 3],
            rough,
            outdoor_porosity: -1.0,
            exposed,
            puddle: 0.0,
            dust: -1.0,
            full_sheet: false,
        }
    }

    pub(super) const fn polished(mut self) -> Self {
        self.polished = true;
        self
    }

    pub(super) const fn tint(mut self, tint: [f32; 3]) -> Self {
        self.tint = tint;
        self
    }

    pub(super) const fn outdoor(mut self, porosity: f32) -> Self {
        self.outdoor_porosity = porosity;
        self.exposed = true;
        self
    }

    pub(super) const fn puddle(mut self, puddle: f32) -> Self {
        self.puddle = puddle;
        self
    }

    pub(super) const fn dust(mut self, dust: f32) -> Self {
        self.dust = dust;
        self
    }

    pub(super) const fn full_sheet(mut self) -> Self {
        self.full_sheet = true;
        self
    }

    #[inline(never)]
    pub(super) fn build(&self) -> Material {
        let fin = if self.polished {
            Finish::Polished
        } else {
            Finish::Raw
        };
        let mut m = catalog_material(self.id, fin, 0.0, self.seed);
        m.roughness = self.rough.clamp(0.0, 1.0);
        if self.tint[0] != 0.0 || self.tint[1] != 0.0 || self.tint[2] != 0.0 {
            m.color = [
                (m.color[0] * self.tint[0]).clamp(0.0, 1.0),
                (m.color[1] * self.tint[1]).clamp(0.0, 1.0),
                (m.color[2] * self.tint[2]).clamp(0.0, 1.0),
            ];
        }
        if self.exposed {
            let mut w = if self.outdoor_porosity >= 0.0 {
                MaterialWeather::outdoor(self.outdoor_porosity)
            } else {
                MaterialWeather::for_catalog(self.id, 1.0)
            };
            if self.puddle > 0.0 {
                w.puddle_capacity = self.puddle.clamp(0.0, 1.0);
            }
            if self.dust >= 0.0 {
                w.dust_retention = self.dust.clamp(0.0, 1.0);
            }
            if self.full_sheet {
                w.full_puddle_sheet = true;
            }
            m.weather = w;
        }
        m
    }

    #[inline(never)]
    pub(super) fn build_list(
        specs: &[MatSpec],
        emissives: &[([f32; 3], f32, f32)],
    ) -> std::vec::Vec<Material> {
        let mut out = std::vec::Vec::with_capacity(specs.len() + emissives.len());
        for sp in specs {
            out.push(sp.build());
        }
        for &(col, r, nits) in emissives {
            out.push(Material::emissive(col, r, nits));
        }
        out
    }

    #[inline(never)]
    pub(super) fn step_weather(
        seed: u64,
        keys: &[[f32; 5]],
        steps: usize,
        fallback: bool,
    ) -> Option<(f64, f64, f64)> {
        let mut sim = crate::weather_scene::scripted_weather(seed, keys).ok();
        if sim.is_none() && fallback {
            sim = WeatherSim::new(seed, Climate::TEMPERATE_SPRING, 0.0).ok();
        }
        if let Some(ref mut wsim) = sim {
            for _ in 0..steps {
                wsim.step(Seconds(300.0));
            }
        }
        sim.map(|s| {
            let st = s.state();
            (st.rain_mm_per_h, st.wind.x, st.wind.y)
        })
    }
}

#[inline(never)]
pub(super) fn build_day_sky(
    el_deg: f64,
    az_deg: f64,
    cloud_cov: f32,
    seed: u64,
) -> (SkyIbl, Vec3, f64, [f32; 3]) {
    MatSpec::build_clouded_sky(
        el_deg,
        az_deg,
        2.6,
        900.0,
        cloud_cov,
        1.0 - 0.82 * f64::from(cloud_cov),
        1.0 - 0.48 * f64::from(cloud_cov),
        3_000.0 * (1.0 - 0.52 * f64::from(cloud_cov)),
        4_000.0,
        [1.0, 0.90, 0.78],
        [0.20, 0.22, 0.26],
        seed,
        seed,
    )
}
