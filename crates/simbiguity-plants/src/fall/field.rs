//! Deterministic batch simulation (`FallField`) of falling leaves and
//! autorotating samaras implementing [`Simulation`] and [`Snapshot`].

use alloc::vec::Vec;
use core::f64::consts::TAU;

use simbiguity_core::{Rng, Seconds, Simulation, Snapshot};
use simbiguity_math::float::{sin_cos, sqrt};
use simbiguity_math::Vec3;

use crate::species::SpeciesKind;

use super::plate::FallingPlate;
use super::samara::Samara;

/// Input commands accepted by [`FallField`] through [`Simulation::apply`].
#[derive(Debug, Clone, PartialEq)]
pub enum FallInput {
    /// Sets the uniform ambient wind vector used by [`Simulation::step`], m/s.
    SetWind(Vec3),
    /// Sets the ground plane elevation `y`, metres.
    SetGroundY(f64),
    /// Adds a falling leaf plate to the batch.
    SpawnPlate(FallingPlate),
    /// Adds an autorotating samara to the batch.
    SpawnSamara(Samara),
    /// Removes all plates and samaras and resets elapsed time.
    Clear,
}

/// Read-only summary returned by [`Simulation::state`] for [`FallField`].
#[derive(Debug, Clone, PartialEq)]
pub struct FallState {
    /// Elapsed simulation time, seconds.
    pub elapsed_s: f64,
    /// Total falling leaf plates in the batch.
    pub plate_count: usize,
    /// Currently airborne leaf plates.
    pub airborne_plates: usize,
    /// Total autorotating samaras in the batch.
    pub samara_count: usize,
    /// Currently airborne samaras.
    pub airborne_samaras: usize,
    /// Uniform wind vector configured for [`Simulation::step`], m/s.
    pub wind: Vec3,
    /// Ground elevation `y`, metres.
    pub ground_y: f64,
}

/// Exact save/restore snapshot of a [`FallField`] for [`Snapshot`].
#[derive(Debug, Clone, PartialEq)]
pub struct FallSnapshot {
    rng: Rng,
    elapsed_s: f64,
    wind: Vec3,
    ground_y: f64,
    plates: Vec<FallingPlate>,
    samaras: Vec<Samara>,
}

/// Deterministic batch simulation of falling leaves ([`FallingPlate`]) and
/// autorotating seeds ([`Samara`]).
///
/// Implements [`Simulation`] and [`Snapshot`] for lockstep stepping and
/// bit-exact undo/replay, and exposes [`Self::step_with`] for coupling to any
/// external `wind_at(Vec3) -> Vec3` field (such as [`crate::WindField`] or
/// `simbiguity-wind`).
#[derive(Debug, Clone)]
pub struct FallField {
    rng: Rng,
    elapsed_s: f64,
    wind: Vec3,
    ground_y: f64,
    plates: Vec<FallingPlate>,
    samaras: Vec<Samara>,
    state_cache: FallState,
}

impl FallField {
    /// Creates an empty deterministic [`FallField`] seeded by `seed`.
    pub fn new(seed: u64) -> Self {
        let state_cache = FallState {
            elapsed_s: 0.0,
            plate_count: 0,
            airborne_plates: 0,
            samara_count: 0,
            airborne_samaras: 0,
            wind: Vec3::ZERO,
            ground_y: 0.0,
        };
        Self {
            rng: Rng::new(seed),
            elapsed_s: 0.0,
            wind: Vec3::ZERO,
            ground_y: 0.0,
            plates: Vec::new(),
            samaras: Vec::new(),
            state_cache,
        }
    }

    /// Spawns `count` leaves of `species` scattered inside a canopy cylinder
    /// centred at `origin` with horizontal radius `radius_m` and vertical span
    /// `height_span_m`.
    pub fn spawn_leaf_canopy(
        &mut self,
        species: SpeciesKind,
        count: usize,
        origin: Vec3,
        radius_m: f64,
        height_span_m: f64,
    ) {
        let r_max = radius_m.max(0.1);
        let h_span = height_span_m.max(0.1);
        for _ in 0..count {
            let sub_seed = self.rng.next_u64();
            let mut plate = FallingPlate::leaf(species, sub_seed);
            let r = r_max * sqrt(self.rng.next_f64());
            let phi = self.rng.next_f64() * TAU;
            let (sp, cp) = sin_cos(phi);
            let y = (origin.y + (self.rng.next_f64() - 0.35) * h_span).max(self.ground_y + 0.4);
            plate.set_ground_y(self.ground_y);
            plate.set_position(Vec3::new(origin.x + r * cp, y, origin.z + r * sp));
            self.plates.push(plate);
        }
        self.refresh_state();
    }

    /// Spawns `count` maple samaras from a canopy region around `origin`.
    pub fn spawn_samara_canopy(
        &mut self,
        count: usize,
        origin: Vec3,
        radius_m: f64,
        height_span_m: f64,
    ) {
        let r_max = radius_m.max(0.1);
        let h_span = height_span_m.max(0.1);
        for _ in 0..count {
            let sub_seed = self.rng.next_u64();
            let mut samara = Samara::maple_seeded(sub_seed);
            let r = r_max * sqrt(self.rng.next_f64());
            let phi = self.rng.next_f64() * TAU;
            let (sp, cp) = sin_cos(phi);
            let y = (origin.y + (self.rng.next_f64() - 0.30) * h_span).max(self.ground_y + 0.6);
            samara.set_ground_y(self.ground_y);
            samara.set_position(Vec3::new(origin.x + r * cp, y, origin.z + r * sp));
            self.samaras.push(samara);
        }
        self.refresh_state();
    }

    /// Steps every leaf plate and samara by `dt` seconds using an arbitrary
    /// 3D wind closure `wind_at(pos) -> Vec3`.
    pub fn step_with(&mut self, dt: f64, wind_at: impl Fn(Vec3) -> Vec3) {
        if !(dt.is_finite() && dt > 0.0) {
            return;
        }
        for plate in &mut self.plates {
            plate.step(dt, &wind_at);
        }
        for samara in &mut self.samaras {
            samara.step(dt, &wind_at);
        }
        self.elapsed_s += dt;
        self.refresh_state();
    }

    /// Read-only slice of all leaf plates.
    pub fn plates(&self) -> &[FallingPlate] {
        &self.plates
    }

    /// Mutable slice of all leaf plates.
    pub fn plates_mut(&mut self) -> &mut [FallingPlate] {
        &mut self.plates
    }

    /// Read-only slice of all samaras.
    pub fn samaras(&self) -> &[Samara] {
        &self.samaras
    }

    /// Mutable slice of all samaras.
    pub fn samaras_mut(&mut self) -> &mut [Samara] {
        &mut self.samaras
    }

    /// Mean horizontal landing offset relative to `origin` across all landed
    /// leaves (or all leaves if none have landed yet).
    pub fn mean_leaf_offset(&self, origin: Vec3) -> Vec3 {
        let mut sum = Vec3::ZERO;
        let mut count = 0usize;
        for p in &self.plates {
            if p.is_landed() {
                sum += p.position() - origin;
                count += 1;
            }
        }
        if count == 0 {
            for p in &self.plates {
                sum += p.position() - origin;
                count += 1;
            }
        }
        if count == 0 {
            Vec3::ZERO
        } else {
            sum * (1.0 / count as f64)
        }
    }

    /// Mean horizontal offset relative to `origin` across all samaras.
    pub fn mean_samara_offset(&self, origin: Vec3) -> Vec3 {
        if self.samaras.is_empty() {
            return Vec3::ZERO;
        }
        let mut sum = Vec3::ZERO;
        for s in &self.samaras {
            sum += s.position() - origin;
        }
        sum * (1.0 / self.samaras.len() as f64)
    }

    /// Cheap point query counting landed leaves and samaras within horizontal
    /// radius `radius_m` of `point` (for ground litter / forest recruitment).
    pub fn landed_count_near(&self, point: Vec3, radius_m: f64) -> usize {
        if !(radius_m.is_finite() && radius_m >= 0.0) {
            return 0;
        }
        let r2 = radius_m * radius_m;
        let mut n = 0usize;
        for p in &self.plates {
            if p.is_landed() {
                let dx = p.position.x - point.x;
                let dz = p.position.z - point.z;
                if dx * dx + dz * dz <= r2 {
                    n += 1;
                }
            }
        }
        for s in &self.samaras {
            if s.is_landed() {
                let dx = s.position.x - point.x;
                let dz = s.position.z - point.z;
                if dx * dx + dz * dz <= r2 {
                    n += 1;
                }
            }
        }
        n
    }

    /// Packs all falling leaves and samaras into a flat `f32` instance buffer
    /// of stride 12 (`[px, py, pz, qx, qy, qz, qw, scale, r, g, b, kind]`,
    /// where `kind` is `0.0` for a leaf plate and `1.0` for a samara).
    pub fn pack_instances(&self, out: &mut Vec<f32>) {
        out.clear();
        out.reserve((self.plates.len() + self.samaras.len()) * 12);
        for p in &self.plates {
            let (pos, rot) = p.transform();
            let c = p.color();
            out.extend_from_slice(&[
                pos.x as f32,
                pos.y as f32,
                pos.z as f32,
                rot.x as f32,
                rot.y as f32,
                rot.z as f32,
                rot.w as f32,
                p.scale() as f32,
                c[0],
                c[1],
                c[2],
                0.0,
            ]);
        }
        for s in &self.samaras {
            let (pos, rot) = s.transform();
            let c = s.color();
            out.extend_from_slice(&[
                pos.x as f32,
                pos.y as f32,
                pos.z as f32,
                rot.x as f32,
                rot.y as f32,
                rot.z as f32,
                rot.w as f32,
                s.scale() as f32,
                c[0],
                c[1],
                c[2],
                1.0,
            ]);
        }
    }

    fn refresh_state(&mut self) {
        let airborne_plates = self.plates.iter().filter(|p| !p.is_landed()).count();
        let airborne_samaras = self.samaras.iter().filter(|s| !s.is_landed()).count();
        self.state_cache = FallState {
            elapsed_s: self.elapsed_s,
            plate_count: self.plates.len(),
            airborne_plates,
            samara_count: self.samaras.len(),
            airborne_samaras,
            wind: self.wind,
            ground_y: self.ground_y,
        };
    }
}

impl Simulation for FallField {
    type State = FallState;
    type Input = FallInput;

    fn step(&mut self, dt: Seconds) {
        let w = self.wind;
        self.step_with(dt.get(), |_| w);
    }

    fn apply(&mut self, input: FallInput) {
        match input {
            FallInput::SetWind(w) => {
                if w.is_finite() {
                    self.wind = w;
                }
            }
            FallInput::SetGroundY(y) => {
                if y.is_finite() {
                    self.ground_y = y;
                    for p in &mut self.plates {
                        p.set_ground_y(y);
                    }
                    for s in &mut self.samaras {
                        s.set_ground_y(y);
                    }
                }
            }
            FallInput::SpawnPlate(mut plate) => {
                plate.set_ground_y(self.ground_y);
                self.plates.push(plate);
            }
            FallInput::SpawnSamara(mut samara) => {
                samara.set_ground_y(self.ground_y);
                self.samaras.push(samara);
            }
            FallInput::Clear => {
                self.plates.clear();
                self.samaras.clear();
                self.elapsed_s = 0.0;
            }
        }
        self.refresh_state();
    }

    fn state(&self) -> &FallState {
        &self.state_cache
    }
}

impl Snapshot for FallField {
    type Snapshot = FallSnapshot;

    fn snapshot(&self) -> FallSnapshot {
        FallSnapshot {
            rng: self.rng.clone(),
            elapsed_s: self.elapsed_s,
            wind: self.wind,
            ground_y: self.ground_y,
            plates: self.plates.clone(),
            samaras: self.samaras.clone(),
        }
    }

    fn restore(&mut self, snapshot: &FallSnapshot) {
        self.rng = snapshot.rng.clone();
        self.elapsed_s = snapshot.elapsed_s;
        self.wind = snapshot.wind;
        self.ground_y = snapshot.ground_y;
        self.plates = snapshot.plates.clone();
        self.samaras = snapshot.samaras.clone();
        self.refresh_state();
    }
}
