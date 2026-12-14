//! Falling leaves, autorotating maple samaras, and single-drop trajectory
//! probe subsystem owned by [`crate::view::GardenView`].

use std::vec::Vec;

use simbiguity_core::Rng;
use simbiguity_math::float::{clamp_f32, sin_cos, sqrt};
use simbiguity_math::Vec3;
use simbiguity_plants::{
    ballistic_dispersal_distance, FallField, FallingPlate, Leaf, Plant, Samara, SpeciesKind,
    WindField,
};
use simbiguity_render::InstanceTransform;

use crate::fall_probe::{
    compute_probe, make_heavy_tumble_plate, make_light_flutter_plate, ProbeSummary,
};
use crate::presets::SceneKind;

pub use crate::fall_probe::ProbeKind;

/// Batch falling-object display mode for autumn fall scenes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FallMode {
    /// Both fluttering/tumbling autumn leaves and spinning maple samaras.
    Mixed = 0,
    /// Autumn leaves only (fluttering and tumbling from the canopy).
    Leaves = 1,
    /// Autorotating maple samaras only.
    Samaras = 2,
    /// Side-by-side light fluttering leaves vs heavy tumbling leaves.
    Compare = 3,
}

impl FallMode {
    /// Decodes a numeric WASM fall mode (`0..=3`).
    pub const fn from_code(code: u32) -> Option<FallMode> {
        match code {
            0 => Some(FallMode::Mixed),
            1 => Some(FallMode::Leaves),
            2 => Some(FallMode::Samaras),
            3 => Some(FallMode::Compare),
            _ => None,
        }
    }

    /// Stable lowercase slug for URL hashes and readouts.
    pub const fn slug(self) -> &'static str {
        match self {
            FallMode::Mixed => "mixed",
            FallMode::Leaves => "leaves",
            FallMode::Samaras => "samaras",
            FallMode::Compare => "compare",
        }
    }
}

/// Summary telemetry serialized into `plants_readouts` JSON.
pub(crate) struct FallReadouts {
    pub active: bool,
    pub mode_slug: &'static str,
    pub leaf_count: usize,
    pub samara_count: usize,
    pub airborne_count: usize,
    pub mean_drift_m: f64,
    pub ballistic_m: f64,
    pub samara_descent_m_s: f64,
    pub probe_kind_slug: &'static str,
    pub probe_regime_slug: &'static str,
    pub probe_i_star: f64,
    pub probe_descent_m_s: f64,
    pub probe_drift_m: f64,
    pub probe_revolutions: f64,
    pub compare_regime_slug: &'static str,
    pub compare_i_star: f64,
    pub compare_revolutions: f64,
}

/// Falling leaf / samara batch and single-drop trajectory solver for `GardenView`.
pub(crate) struct FallSubsystem {
    pub active: bool,
    pub mode: FallMode,
    pub field: FallField,
    /// Ground dwell timer per plate so continuous showers recycle cleanly while
    /// keeping a carpet of fallen leaves on the grass.
    plate_land_age: Vec<f64>,
    samara_land_age: Vec<f64>,
    /// Packed flat `[px, py, pz, qx, qy, qz, qw, scale, r, g, b, kind]` buffer.
    pub packed_instances: Vec<f32>,
    /// Single-drop trajectory samples `[x, y, angle_rad, series_id]` (stride 4).
    pub trajectory: Vec<f32>,
    pub probe_kind: ProbeKind,
    probe: ProbeSummary,
    canopy_origin: Vec3,
    canopy_radius: f64,
    canopy_height: f64,
    rng: Rng,
}

impl FallSubsystem {
    /// Creates the falling-object subsystem; inactive on non-fall scenes `0..=6`.
    pub(crate) fn new(kind: SceneKind, seed: u64) -> Self {
        let active = kind.has_falling_objects();
        let mode = match kind {
            SceneKind::SamaraDispersal => FallMode::Samaras,
            _ => FallMode::Mixed,
        };
        let probe_kind = match kind {
            SceneKind::SamaraDispersal => ProbeKind::Samara,
            _ => ProbeKind::Compare,
        };
        Self {
            active,
            mode,
            field: FallField::new(seed ^ 0x517C_C1B7_2722_0A95),
            plate_land_age: Vec::new(),
            samara_land_age: Vec::new(),
            packed_instances: Vec::new(),
            trajectory: Vec::new(),
            probe_kind,
            probe: ProbeSummary::default(),
            canopy_origin: Vec3::new(0.0, 6.2, 0.0),
            canopy_radius: 3.4,
            canopy_height: 3.2,
            rng: Rng::new(seed ^ 0xA076_1D64_78BD_642F),
        }
    }

    /// Populates the initial batch of falling leaves/samaras from the grown tree
    /// canopy and warms the shower up deterministically so the first frame is
    /// already mid-flight.
    pub(crate) fn populate_from_plant(
        &mut self,
        plant: &Plant,
        focal_offset: Vec3,
        wind_field: &WindField,
        wind_speed_m_s: f64,
        seed: u64,
    ) {
        if !self.active {
            self.field = FallField::new(seed);
            self.plate_land_age.clear();
            self.samara_land_age.clear();
            self.packed_instances.clear();
            self.trajectory.clear();
            return;
        }
        self.rng = Rng::new(seed ^ 0xA076_1D64_78BD_642F);
        self.field = FallField::new(seed ^ 0x517C_C1B7_2722_0A95);
        self.plate_land_age.clear();
        self.samara_land_age.clear();

        let h = plant.height().max(4.0);
        let r = (plant.crown_width() * 0.45).max(1.8);
        self.canopy_origin = Vec3::new(focal_offset.x, h * 0.68, focal_offset.z);
        self.canopy_radius = r;
        self.canopy_height = (h * 0.42).max(2.0);

        let leaves = plant.leaves();
        let species = plant.species().kind;

        match self.mode {
            FallMode::Mixed => {
                self.spawn_canopy_leaves(leaves, species, focal_offset, 76);
                self.spawn_canopy_samaras(focal_offset, 34);
            }
            FallMode::Leaves => {
                self.spawn_canopy_leaves(leaves, species, focal_offset, 96);
            }
            FallMode::Samaras => {
                self.spawn_canopy_samaras(focal_offset, 78);
            }
            FallMode::Compare => {
                // Side-by-side comparison: light fluttering golden leaves on the left
                // (x < 0), heavy tumbling crimson-russet leaves on the right.
                for i in 0..32 {
                    let s = self.rng.next_u64();
                    let mut light = make_light_flutter_plate(s);
                    let y = 1.4 + (i as f64 / 32.0) * (h * 0.78);
                    let ox = focal_offset.x - 2.6 + (self.rng.next_f64() - 0.5) * 1.6;
                    let oz = focal_offset.z + 1.4 + (self.rng.next_f64() - 0.5) * 1.4;
                    light.set_position(Vec3::new(ox, y, oz));
                    light.set_heading(0.15);
                    self.field.apply_plate(light);
                    self.plate_land_age.push(0.0);
                }
                for i in 0..32 {
                    let s = self.rng.next_u64();
                    let mut heavy = make_heavy_tumble_plate(s);
                    let y = 1.4 + (i as f64 / 32.0) * (h * 0.78);
                    let ox = focal_offset.x + 2.6 + (self.rng.next_f64() - 0.5) * 1.6;
                    let oz = focal_offset.z + 1.4 + (self.rng.next_f64() - 0.5) * 1.4;
                    heavy.set_position(Vec3::new(ox, y, oz));
                    heavy.set_heading(0.15);
                    self.field.apply_plate(heavy);
                    self.plate_land_age.push(0.0);
                }
            }
        }

        // Warm up deterministically so leaves and samaras are mid-flight on frame 0
        // without blocking browser startup.
        let warmup_s = match self.mode {
            FallMode::Samaras => 0.80,
            FallMode::Compare => 0.50,
            _ => 0.60,
        };
        let steps = (warmup_s / 0.05) as usize;
        for _ in 0..steps {
            self.step(0.05, wind_field, wind_speed_m_s);
        }
        self.recompute_probe(wind_speed_m_s);
        self.field.pack_instances(&mut self.packed_instances);
    }

    fn spawn_canopy_leaves(
        &mut self,
        canopy_leaves: &[Leaf],
        species: SpeciesKind,
        focal_offset: Vec3,
        count: usize,
    ) {
        let mut palette = [
            [0.92_f32, 0.24, 0.08],
            [0.95, 0.58, 0.10],
            [0.82, 0.14, 0.09],
            [0.96, 0.76, 0.16],
            [0.68, 0.28, 0.09],
        ];
        if let Some(first) = canopy_leaves.first() {
            palette[0] = [
                clamp_f32(first.color[0] * 1.15, 0.0, 1.0),
                clamp_f32(first.color[1] * 1.10, 0.0, 1.0),
                clamp_f32(first.color[2] * 1.05, 0.0, 1.0),
            ];
        }
        for i in 0..count {
            let s = self.rng.next_u64();
            let mut plate = if (i % 5) == 0 {
                make_heavy_tumble_plate(s)
            } else if !canopy_leaves.is_empty() {
                let src = &canopy_leaves[(self.rng.next_u32() as usize) % canopy_leaves.len()];
                FallingPlate::from_leaf(src, species, s)
            } else {
                FallingPlate::leaf(species, s)
            };
            let pos = self.random_spawn_pos(i, count, focal_offset);
            plate.set_position(pos);
            plate.set_color(palette[i % palette.len()]);
            self.field.apply_plate(plate);
            self.plate_land_age.push(0.0);
        }
    }

    fn spawn_canopy_samaras(&mut self, focal_offset: Vec3, count: usize) {
        for i in 0..count {
            let s = self.rng.next_u64();
            let mut sam = Samara::maple_seeded(s);
            let pos = self.random_spawn_pos(i, count, focal_offset);
            sam.set_position(pos);
            self.field.apply_samara(sam);
            self.samara_land_age.push(0.0);
        }
    }

    fn random_spawn_pos(&mut self, idx: usize, total: usize, focal_offset: Vec3) -> Vec3 {
        let frac = (idx as f64 + 0.5) / total.max(1) as f64;
        let r = self.canopy_radius * sqrt(self.rng.next_f64());
        let phi = self.rng.next_f64() * core::f64::consts::TAU;
        let (sp, cp) = sin_cos(phi);
        let y = 0.8 + frac * (self.canopy_origin.y + self.canopy_height * 0.45 - 0.8);
        Vec3::new(focal_offset.x + r * cp, y, focal_offset.z + r * sp)
    }

    /// Advances all falling leaves and samaras by `dt` seconds and recycles
    /// aged ground litter back into the canopy so the autumn shower persists.
    pub(crate) fn step(&mut self, dt: f64, wind_field: &WindField, wind_speed_m_s: f64) {
        if !self.active || !(dt.is_finite() && dt > 0.0) {
            return;
        }
        self.field.step_with(dt, |pos| {
            if wind_speed_m_s <= 1e-9 {
                Vec3::ZERO
            } else {
                wind_field.wind_at(pos)
            }
        });
        self.recycle_landed_plates(dt);
        self.recycle_landed_samaras(dt);
        self.field.pack_instances(&mut self.packed_instances);
    }

    fn recycle_landed_plates(&mut self, dt: f64) {
        let origin = self.canopy_origin;
        let radius = self.canopy_radius;
        let h_span = self.canopy_height;
        let is_compare = matches!(self.mode, FallMode::Compare);

        let plates = self.field.plates_mut();
        for (i, p) in plates.iter_mut().enumerate() {
            let pos_now = p.position();
            let far_downwind =
                (pos_now.x - origin.x).abs() > 16.0 || (pos_now.z - origin.z).abs() > 16.0;
            if p.is_landed() || far_downwind {
                if let Some(age) = self.plate_land_age.get_mut(i) {
                    *age += if far_downwind { 4.0 } else { dt };
                    if *age > 2.2 {
                        *age = 0.0;
                        let s = self.rng.next_u64();
                        let col = p.color();
                        let is_heavy = p.dimensionless_inertia() >= 0.45;
                        let mut fresh = if is_heavy {
                            make_heavy_tumble_plate(s)
                        } else if is_compare {
                            make_light_flutter_plate(s)
                        } else {
                            FallingPlate::leaf(SpeciesKind::Maple, s)
                        };
                        fresh.set_color(col);
                        let pos = if is_compare {
                            let side = if is_heavy { 2.6 } else { -2.6 };
                            fresh.set_heading(0.15);
                            Vec3::new(
                                origin.x + side + (self.rng.next_f64() - 0.5) * 1.4,
                                origin.y + (self.rng.next_f64() - 0.15) * h_span * 0.6,
                                origin.z + 1.4 + (self.rng.next_f64() - 0.5) * 1.2,
                            )
                        } else {
                            let rr = radius * sqrt(self.rng.next_f64());
                            let phi = self.rng.next_f64() * core::f64::consts::TAU;
                            let (sp, cp) = sin_cos(phi);
                            Vec3::new(
                                origin.x + rr * cp,
                                origin.y + (self.rng.next_f64() - 0.25) * h_span,
                                origin.z + rr * sp,
                            )
                        };
                        fresh.set_position(pos);
                        *p = fresh;
                    }
                }
            }
        }
    }

    fn recycle_landed_samaras(&mut self, dt: f64) {
        let origin = self.canopy_origin;
        let radius = self.canopy_radius;
        let h_span = self.canopy_height;

        let samaras = self.field.samaras_mut();
        for (i, sam) in samaras.iter_mut().enumerate() {
            if sam.is_landed() {
                if let Some(age) = self.samara_land_age.get_mut(i) {
                    *age += dt;
                    if *age > 1.8 {
                        *age = 0.0;
                        let s = self.rng.next_u64();
                        let mut fresh = Samara::maple_seeded(s);
                        let rr = radius * sqrt(self.rng.next_f64());
                        let phi = self.rng.next_f64() * core::f64::consts::TAU;
                        let (sp, cp) = sin_cos(phi);
                        fresh.set_position(Vec3::new(
                            origin.x + rr * cp,
                            origin.y + (self.rng.next_f64() - 0.15) * h_span,
                            origin.z + rr * sp,
                        ));
                        *sam = fresh;
                    }
                }
            }
        }
    }

    /// Drops one specimen (or light-vs-heavy pair) from 4 m height and records
    /// its exact Rust `(x, y, angle_rad, series_id)` trajectory for the 2D drop panel.
    pub(crate) fn recompute_probe(&mut self, wind_speed_m_s: f64) {
        self.probe = compute_probe(self.probe_kind, wind_speed_m_s, &mut self.trajectory);
    }

    /// Collects 3D render instances for falling leaf plates.
    pub(crate) fn collect_leaf_instances(&self) -> Vec<InstanceTransform> {
        if !self.active {
            return Vec::new();
        }
        let mut out = Vec::with_capacity(self.field.plates().len());
        for p in self.field.plates() {
            let (pos, rot) = p.transform();
            let c = p.color();
            out.push(InstanceTransform {
                translation: Vec3::new(pos.x, pos.y.max(0.04), pos.z),
                rotation: rot,
                scale: p.scale() * 1.45,
                tint: [c[0], c[1], c[2], 1.0],
            });
        }
        out
    }

    /// Collects 3D render instances for autorotating maple samaras.
    pub(crate) fn collect_samara_instances(&self) -> Vec<InstanceTransform> {
        if !self.active {
            return Vec::new();
        }
        let mut out = Vec::with_capacity(self.field.samaras().len());
        for s in self.field.samaras() {
            let (pos, rot) = s.transform();
            let c = s.color();
            out.push(InstanceTransform {
                translation: Vec3::new(pos.x, pos.y.max(0.05), pos.z),
                rotation: rot,
                scale: s.scale() * 1.65,
                tint: [c[0], c[1], c[2], 1.0],
            });
        }
        out
    }

    /// Computes live telemetry summary for JSON readouts.
    pub(crate) fn readouts(&self, focal_offset: Vec3, wind_speed_m_s: f64) -> FallReadouts {
        let st = self.field.state_summary();
        let sam_vt = self
            .field
            .samaras()
            .first()
            .map_or_else(|| Samara::maple().descent_speed(), Samara::descent_speed);
        let mean_off = if !self.field.samaras().is_empty() && self.field.plates().is_empty() {
            self.field.mean_samara_offset(focal_offset)
        } else {
            self.field.mean_leaf_offset(focal_offset)
        };
        let mean_drift_m = sqrt(mean_off.x * mean_off.x + mean_off.z * mean_off.z);
        let ballistic_m = ballistic_dispersal_distance(
            self.canopy_origin.y.max(1.0),
            wind_speed_m_s.max(0.0),
            sam_vt.max(0.1),
        );
        FallReadouts {
            active: self.active,
            mode_slug: self.mode.slug(),
            leaf_count: st.0,
            samara_count: st.1,
            airborne_count: st.2,
            mean_drift_m,
            ballistic_m,
            samara_descent_m_s: sam_vt,
            probe_kind_slug: self.probe_kind.slug(),
            probe_regime_slug: self.probe.regime_slug,
            probe_i_star: self.probe.i_star,
            probe_descent_m_s: self.probe.descent_m_s,
            probe_drift_m: self.probe.drift_m,
            probe_revolutions: self.probe.revolutions,
            compare_regime_slug: self.probe.compare_regime_slug,
            compare_i_star: self.probe.compare_i_star,
            compare_revolutions: self.probe.compare_revolutions,
        }
    }
}

trait FallFieldExt {
    fn apply_plate(&mut self, plate: FallingPlate);
    fn apply_samara(&mut self, samara: Samara);
    fn state_summary(&self) -> (usize, usize, usize);
}

impl FallFieldExt for FallField {
    fn apply_plate(&mut self, plate: FallingPlate) {
        use simbiguity_core::Simulation;
        self.apply(simbiguity_plants::FallInput::SpawnPlate(plate));
    }

    fn apply_samara(&mut self, samara: Samara) {
        use simbiguity_core::Simulation;
        self.apply(simbiguity_plants::FallInput::SpawnSamara(samara));
    }

    fn state_summary(&self) -> (usize, usize, usize) {
        use simbiguity_core::Simulation;
        let s = self.state();
        (
            s.plate_count,
            s.samara_count,
            s.airborne_plates + s.airborne_samaras,
        )
    }
}
