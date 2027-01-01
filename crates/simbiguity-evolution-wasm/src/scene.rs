//! 3D woodland showcase scene composing `simbiguity-evolution`,
//! `simbiguity-plants`, `simbiguity-texture`, and `simbiguity-render`.

use std::string::String;
use std::vec::Vec;

use simbiguity_core::Simulation;
use simbiguity_evolution::{
    bark_lightness_from_soot, Cline, EvolutionError, Fitness, Mutation, PepperedMoth, Population,
    PredatorModel,
};
use simbiguity_plants::SpeciesKind;
use simbiguity_render::{
    encode_frame, BonePaletteId, CommandBuffer, FrameBuf, OrbitCamera, Scene, TextureId,
};

use crate::moths::{moth_wing_palette, MothSlot};
use crate::presets::{preset_camera, PresetKind};
use crate::readouts::{format_readouts, HistoryPoint, ReadoutData};
use crate::scene_presets::{
    build_initial_sims, cline_effective_selection, cline_fitness_vector, push_history_point,
    record_drift_traces_step, replay_historical_year, warmup_preset_state,
};
use crate::scene_visuals::{
    build_woodland_scene, rebake_woodland_textures, refresh_moth_instances,
};
use crate::woodland::TrunkPlacement;

const CLINE_DEMES: usize = 24;
const DRIFT_VISIBLE_LINES: usize = 200;
const DRIFT_TRACE_LINES: usize = 24;
const DRIFT_MUTANT_LINES: usize = 2000;
const HIST_BINS: usize = 16;

/// Running 3D peppered moth woodland, drift lab, and spatial cline scene.
pub struct EvolutionView {
    /// Active showcase preset.
    pub kind: PresetKind,
    /// Peppered moth woodland population simulation.
    pub moth: PepperedMoth,
    /// Multi-line Wright-Fisher drift ensemble (200 visible lines starting at `p = 0.5`).
    pub drift_pop: Population,
    /// Large new-mutant Wright-Fisher ensemble (2,000 lines starting at `p = 1/2N`)
    /// powering the empirical `1/2N` fixation probability and `4N` waiting-time histogram.
    pub drift_mutants: Population,
    /// 24-deme city-to-countryside stepping-stone cline.
    pub cline: Cline,
    /// Current calendar year (`1800..=2020`).
    pub year: f64,
    /// Current soot index (`0..=1`).
    pub soot: f64,
    /// Active diploid population size `N`.
    pub pop_n: u32,
    /// Active maximum avian predation mortality `m_max`.
    pub predation: f64,
    /// Dominance of *carbonaria* (`1.0` = complete dominance).
    pub dominance: f64,
    /// Nearest-neighbour migration rate `m` in cline mode.
    pub migration: f64,
    /// 3D PBR woodland scene.
    pub scene: Scene,
    /// Orbitable camera.
    pub camera: OrbitCamera,
    bark_textures: Vec<(TextureId, SpeciesKind, u64)>,
    floor_tex: TextureId,
    moth_set_idx: usize,
    eaten_set_idx: usize,
    hero_moth_palette: BonePaletteId,
    slots: Vec<MothSlot>,
    placements: Vec<TrunkPlacement>,
    history: Vec<HistoryPoint>,
    drift_traces: Vec<Vec<f32>>,
    series: Vec<f32>,
    mesh_version: u32,
    buf: FrameBuf,
    out: CommandBuffer,
    text: String,
}

impl EvolutionView {
    /// Builds one of the five showcase presets and warms it into an immediately
    /// informative visual state.
    pub fn new(kind: PresetKind) -> Result<Self, EvolutionError> {
        let assets = build_woodland_scene(kind == PresetKind::Cline);
        let pop_n = kind.default_n();
        let predation = kind.default_predation();
        let dominance = 1.0;
        let migration = kind.default_migration();
        let year = kind.start_year();
        let sims = build_initial_sims(
            kind,
            pop_n,
            predation,
            dominance,
            migration,
            DRIFT_VISIBLE_LINES,
            DRIFT_MUTANT_LINES,
            CLINE_DEMES,
        )?;

        let mut view = Self {
            kind,
            moth: sims.moth,
            drift_pop: sims.drift_pop,
            drift_mutants: sims.drift_mutants,
            cline: sims.cline,
            year,
            soot: sims.soot,
            pop_n,
            predation,
            dominance,
            migration,
            scene: assets.scene,
            camera: preset_camera(kind),
            bark_textures: assets.bark_textures,
            floor_tex: assets.floor_tex,
            moth_set_idx: assets.moth_set_idx,
            eaten_set_idx: assets.eaten_set_idx,
            hero_moth_palette: assets.hero_moth_palette,
            slots: assets.slots,
            placements: assets.placements,
            history: Vec::with_capacity(200),
            drift_traces: (0..DRIFT_TRACE_LINES)
                .map(|_| Vec::with_capacity(200))
                .collect(),
            series: Vec::new(),
            mesh_version: 1,
            buf: FrameBuf::new(),
            out: CommandBuffer::new(),
            text: String::new(),
        };

        view.warmup_preset();
        view.refresh_visuals(true);
        Ok(view)
    }

    fn warmup_preset(&mut self) {
        warmup_preset_state(
            self.kind,
            self.pop_n,
            &mut self.year,
            &mut self.soot,
            &mut self.moth,
            &mut self.drift_pop,
            &mut self.drift_mutants,
            &mut self.cline,
            &mut self.history,
            &mut self.drift_traces,
        );
    }

    /// Sets soot index directly (`0..=1`), updating bark lightness and visuals.
    pub fn set_soot(&mut self, soot: f64) -> Result<(), EvolutionError> {
        if !soot.is_finite() || !(0.0..=1.0).contains(&soot) {
            return Err(EvolutionError::InvalidParameter {
                name: "soot",
                value: soot,
            });
        }
        self.soot = soot;
        self.moth
            .set_bark_lightness(bark_lightness_from_soot(soot))?;
        self.refresh_visuals(true);
        Ok(())
    }

    /// Scrubs the historical Manchester timeline (`1800..=2020`), replaying the
    /// peppered moth population from 1848 up to `year` so the live chart and
    /// 3D bark stay synchronized with the historical record.
    pub fn set_year(&mut self, year: f64) -> Result<(), EvolutionError> {
        if !year.is_finite() || !(1800.0..=2020.0).contains(&year) {
            return Err(EvolutionError::InvalidParameter {
                name: "year",
                value: year,
            });
        }
        replay_historical_year(
            year,
            self.predation,
            self.dominance,
            &mut self.year,
            &mut self.soot,
            &mut self.moth,
            &mut self.history,
        )?;
        self.refresh_visuals(true);
        Ok(())
    }

    /// Sets maximum avian predation mortality (`0..0.95`).
    pub fn set_predation(&mut self, max_mortality: f64) -> Result<(), EvolutionError> {
        let clamped = max_mortality.clamp(0.0, 0.95);
        let predator = PredatorModel::new(clamped, 0.24)?;
        self.predation = clamped;
        self.moth.set_predator(predator)?;
        if self.kind == PresetKind::Cline {
            let fitness = cline_fitness_vector(CLINE_DEMES, predator, self.dominance);
            self.cline.set_fitness_per_deme(fitness)?;
            self.cline.step_generations(40);
        }
        self.refresh_visuals(false);
        Ok(())
    }

    /// Sets diploid population size `N` (`2..=2000`), rebuilding the drift lab
    /// when in `DriftLab` mode.
    pub fn set_population(&mut self, n: u32) -> Result<(), EvolutionError> {
        if !(2..=2000).contains(&n) {
            return Err(EvolutionError::InvalidParameter {
                name: "n",
                value: f64::from(n),
            });
        }
        self.pop_n = n;
        if self.kind == PresetKind::DriftLab {
            self.drift_pop = Population::from_frequency(
                n,
                DRIFT_VISIBLE_LINES,
                0.5,
                Fitness::neutral(),
                Mutation::none(),
                2025,
            )?;
            self.drift_mutants = Population::new(
                n,
                DRIFT_MUTANT_LINES,
                1,
                Fitness::neutral(),
                Mutation::none(),
                9001,
            )?;
            for tr in &mut self.drift_traces {
                tr.clear();
            }
            self.record_drift_traces();
            let warmup = u64::from(n).clamp(40, 120);
            for _ in 0..warmup {
                self.drift_pop.step_generation();
                self.drift_mutants.step_generation();
                self.record_drift_traces();
            }
            let extra = u64::from(n).saturating_mul(6).min(1200);
            self.drift_mutants.run_until_absorbed(extra);
        }
        self.refresh_visuals(false);
        Ok(())
    }

    /// Sets dominance `h ∈ [0, 1]` of *carbonaria* (`1.0` = dominant, `0.5` = intermediate *insularia*, `0.0` = recessive).
    pub fn set_dominance(&mut self, dominance: f64) -> Result<(), EvolutionError> {
        self.moth.set_dominance(dominance)?;
        self.dominance = dominance;
        if self.kind == PresetKind::Cline {
            let predator = PredatorModel::new(self.predation, 0.24)?;
            let fitness = cline_fitness_vector(CLINE_DEMES, predator, self.dominance);
            self.cline.set_fitness_per_deme(fitness)?;
            self.cline.step_generations(30);
        }
        self.refresh_visuals(false);
        Ok(())
    }

    /// Sets nearest-neighbour migration rate `m ∈ [0, 0.5]` in `Cline` mode.
    pub fn set_migration(&mut self, migration: f64) -> Result<(), EvolutionError> {
        self.cline.set_migration(migration)?;
        self.migration = migration;
        if self.kind == PresetKind::Cline {
            self.cline.step_generations(40);
        }
        self.refresh_visuals(false);
        Ok(())
    }

    /// Advances the active simulation by `generations` discrete generations.
    pub fn advance(&mut self, generations: u32) {
        let count = generations.min(200);
        if count == 0 {
            return;
        }
        match self.kind {
            PresetKind::DriftLab => {
                for _ in 0..count {
                    self.drift_pop.step_generation();
                    self.record_drift_traces();
                }
            }
            PresetKind::Cline => {
                self.cline.step_generations(u64::from(count));
            }
            PresetKind::Clean1848 | PresetKind::Industrial1895 | PresetKind::Recovery2000 => {
                for _ in 0..count {
                    self.moth.step_generation();
                    self.year = (self.year + 1.0).min(2020.0);
                    self.push_history();
                }
            }
        }
        self.refresh_visuals(false);
    }

    fn push_history(&mut self) {
        push_history_point(&mut self.history, &self.moth, self.year, self.soot);
    }

    fn record_drift_traces(&mut self) {
        record_drift_traces_step(&mut self.drift_traces, &self.drift_pop);
    }

    fn refresh_visuals(&mut self, rebake_textures: bool) {
        if rebake_textures {
            rebake_woodland_textures(
                &mut self.scene,
                &self.bark_textures,
                self.floor_tex,
                self.kind,
                self.soot,
            );
            self.mesh_version = self.mesh_version.wrapping_add(1).max(1);
        }

        refresh_moth_instances(
            &mut self.scene,
            self.moth_set_idx,
            self.eaten_set_idx,
            &self.slots,
            self.kind,
            &self.moth,
            &self.drift_pop,
            &self.cline,
            self.predation,
            self.dominance,
            DRIFT_VISIBLE_LINES,
            CLINE_DEMES,
        );

        let gen = match self.kind {
            PresetKind::DriftLab => self.drift_pop.generation(),
            PresetKind::Cline => self.cline.generation(),
            _ => self.moth.state().generation,
        };
        let wing_angle = 0.06 + 0.04 * simbiguity_math::float::sin(gen as f64 * 0.7);
        self.scene
            .set_bone_palette(self.hero_moth_palette, moth_wing_palette(wing_angle));

        self.refresh_series();
        self.refresh_readouts();
    }

    fn refresh_series(&mut self) {
        self.series.clear();
        match self.kind {
            PresetKind::DriftLab => {
                for line in 0..self.drift_pop.line_count() {
                    self.series
                        .push(self.drift_pop.allele_frequency(line) as f32);
                }
            }
            PresetKind::Cline => {
                for &p in self.cline.frequencies() {
                    self.series.push(p as f32);
                }
            }
            _ => {
                for pt in &self.history {
                    self.series.push(pt.melanic as f32);
                }
            }
        }
    }

    fn refresh_readouts(&mut self) {
        let mut hist_bins = [0u32; HIST_BINS];
        let max_gen = (f64::from(self.pop_n) * 8.0).max(40.0);
        for t in self.drift_mutants.fixation_times() {
            let b = (((t as f64) / max_gen) * (HIST_BINS as f64)) as usize;
            let idx = b.min(HIST_BINS - 1);
            hist_bins[idx] = hist_bins[idx].saturating_add(1);
        }

        let st = *self.moth.state();
        let (gen, allele_p, melanic) = match self.kind {
            PresetKind::DriftLab => (
                self.drift_pop.generation(),
                self.drift_pop.mean_frequency(),
                self.drift_pop.mean_frequency(),
            ),
            PresetKind::Cline => (
                self.cline.generation(),
                self.cline.state().mean_frequency,
                self.cline.state().mean_frequency,
            ),
            _ => (st.generation, st.carbonaria_allele, st.melanic_phenotype),
        };

        let data = ReadoutData {
            kind: self.kind,
            year: self.year,
            generation: gen,
            soot: self.soot,
            bark_lightness: st.bark_lightness,
            pop_n: self.pop_n,
            predation: self.predation,
            dominance: self.dominance,
            migration: self.migration,
            allele_p,
            melanic,
            survival_typica: st.survival_typica,
            survival_carbonaria: st.survival_carbonaria,
            selection_s: st.selection_against_typica,
            history: &self.history,
            drift_traces: &self.drift_traces,
            drift_fixed_fraction: self.drift_mutants.fixation_fraction(),
            drift_mean_fix_time: self.drift_mutants.mean_fixation_time(),
            drift_fixed_count: self.drift_pop.fixed_count(),
            drift_lost_count: self.drift_pop.lost_count(),
            drift_poly_count: self.drift_pop.polymorphic_count(),
            drift_hist_bins: &hist_bins,
            drift_hist_max_gen: max_gen,
            cline_freqs: self.cline.frequencies(),
            cline_width: self.cline.cline_width(),
            cline_sigma: self.cline.dispersal_sigma(),
            cline_selection_s: PredatorModel::new(self.predation, 0.24)
                .map(|p| cline_effective_selection(p, self.dominance))
                .unwrap_or(0.0),
        };
        format_readouts(&data, &mut self.text);
    }

    /// Encodes one WebGL2 draw-command buffer frame for viewport `width × height`.
    pub fn encode(&mut self, width: u32, height: u32) -> usize {
        encode_frame(
            &self.scene,
            &self.camera,
            width.max(1),
            height.max(1),
            &mut self.buf,
            &mut self.out,
        );
        self.out.words().len()
    }

    /// Pointer to the encoded command buffer words.
    pub fn commands_ptr(&self) -> *const u32 {
        self.out.words().as_ptr()
    }

    /// Current mesh/texture revision counter.
    pub fn mesh_version(&self) -> u32 {
        self.mesh_version
    }

    /// Length in bytes of the UTF-8 JSON readout buffer.
    pub fn text_len(&self) -> usize {
        self.text.len()
    }

    /// Pointer to the UTF-8 JSON readout buffer.
    pub fn text_ptr(&self) -> *const u8 {
        self.text.as_ptr()
    }

    /// Pointer to the packed `f32` allele-frequency / drift / cline series.
    pub fn series_ptr(&self) -> *const f32 {
        self.series.as_ptr()
    }

    /// Element count of the packed `f32` series.
    pub fn series_len(&self) -> usize {
        self.series.len()
    }

    /// Number of placed woodland trunks.
    pub fn trunk_count(&self) -> usize {
        self.placements.len()
    }

    /// Bit-exact 64-bit FNV-1a fingerprint across the active simulation state.
    pub fn fingerprint(&self) -> u64 {
        let mut fp = simbiguity_core::determinism::Fingerprint::new();
        fp.u64(self.kind as u64)
            .u64(self.moth.fingerprint())
            .u64(self.drift_pop.fingerprint())
            .u64(self.cline.fingerprint())
            .f64(self.soot)
            .f64(self.year);
        fp.finish()
    }
}
