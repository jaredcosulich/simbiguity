//! Material specification builder and sky/weather helpers shared by the
//! simulation-driven surface weather showcase scenes.

use simbiguity_core::{Seconds, Simulation};
use simbiguity_math::Vec3;
use simbiguity_render::{catalog_material, Finish, Material, MaterialWeather, SkyIbl};
use simbiguity_weather::{Climate, WeatherSim};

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
pub(crate) fn build_day_sky(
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
