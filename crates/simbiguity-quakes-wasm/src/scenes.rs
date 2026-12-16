//! Scene construction, stepping, parameter mutation, and interaction logic for `simbiguity-quakes-wasm`.

use simbiguity_core::{Seconds, Simulation};
use simbiguity_math::{float::clamp_f64, Vec2};
use simbiguity_quakes::{
    BkConfig, BkInput, BuildingRow, BurridgeKnopoff, OfcBoundary, OfcConfig, OfcFault, OfcInput,
    SingleBlock, SingleBlockConfig, SingleBlockInput, WaveModel,
};

use crate::state::{make_wave_event, ActiveScene, BLOCK_HISTORY_CAP};

/// Constructs one of the five interactive quakes scenes (`0..=4`).
pub(crate) fn build_scene(
    scene_code: u32,
    param_a: f64,
    param_b: f64,
    seed: u64,
) -> Result<ActiveScene, &'static str> {
    match scene_code {
        0 => build_block_scene(param_a, param_b, seed),
        1 => build_ofc_scene(param_a, param_b, seed),
        2 => build_triangulate_scene(param_a),
        3 => build_waves_scene(param_a),
        4 => build_town_scene(param_a, param_b),
        _ => Err("unknown quakes scene code (expected 0..=4)"),
    }
}

fn build_block_scene(param_a: f64, param_b: f64, seed: u64) -> Result<ActiveScene, &'static str> {
    let count = if param_a.is_finite() && param_a >= 1.5 {
        (param_a as usize).min(24)
    } else {
        1
    };
    let vel = if param_b.is_finite() && (0.0..=2.0).contains(&param_b) {
        param_b
    } else if count == 1 {
        0.28
    } else {
        0.18
    };
    if count == 1 {
        let cfg = SingleBlockConfig {
            driver_velocity: vel,
            ..SingleBlockConfig::default()
        };
        let sb = SingleBlock::new(cfg).map_err(|_| "invalid single-block config")?;
        Ok(ActiveScene::Block {
            single: Some(sb),
            chain: None,
            history: Vec::with_capacity(BLOCK_HISTORY_CAP * 4),
            steps: 0,
        })
    } else {
        let cfg = BkConfig {
            count,
            driver_velocity: vel,
            ..BkConfig::default()
        };
        let bk = BurridgeKnopoff::new(cfg, seed).map_err(|_| "invalid Burridge-Knopoff config")?;
        Ok(ActiveScene::Block {
            single: None,
            chain: Some(bk),
            history: Vec::with_capacity(BLOCK_HISTORY_CAP * 4),
            steps: 0,
        })
    }
}

fn build_ofc_scene(param_a: f64, param_b: f64, seed: u64) -> Result<ActiveScene, &'static str> {
    let alpha = if param_a.is_finite() && (0.05..=0.25).contains(&param_a) {
        param_a
    } else {
        0.22
    };
    let burn_in = if param_b.is_finite() && param_b >= 0.0 {
        (param_b as usize).min(40_000)
    } else {
        16_000
    };
    let cfg = OfcConfig {
        width: 36,
        height: 36,
        alpha,
        boundary: OfcBoundary::Open,
        ..OfcConfig::default()
    };
    let mut fault = OfcFault::new(cfg, seed).map_err(|_| "invalid OFC config")?;
    for _ in 0..burn_in {
        let _ = fault.next_event();
    }
    if burn_in > 0 {
        fault.clear_catalog();
        for _ in 0..2_500 {
            let _ = fault.next_event();
        }
    }
    let mut flash = vec![0.0f32; cfg.width * cfg.height];
    for (i, &c) in fault.state().last_rupture_counts.iter().enumerate() {
        if c > 0 {
            flash[i] = 1.0;
        }
    }
    Ok(ActiveScene::Ofc {
        fault,
        years_per_unit: 120.0,
        steps: 0,
        events_per_step: 20,
        flash,
    })
}

fn build_triangulate_scene(param_a: f64) -> Result<ActiveScene, &'static str> {
    let mw = if param_a.is_finite() && (3.0..=8.5).contains(&param_a) {
        param_a
    } else {
        6.0
    };
    Ok(ActiveScene::Triangulate {
        wave_model: WaveModel::CRUSTAL_DEFAULT,
        event: make_wave_event(1, 18.0, -12.0, 0.0, mw),
        stations: [
            Vec2::new(-72.0, 56.0),
            Vec2::new(82.0, 48.0),
            Vec2::new(-24.0, -78.0),
        ],
        time_s: 0.0,
        window_s: 60.0,
        steps: 0,
    })
}

fn build_waves_scene(param_a: f64) -> Result<ActiveScene, &'static str> {
    let mw = if param_a.is_finite() && (3.0..=8.5).contains(&param_a) {
        param_a
    } else {
        6.2
    };
    let buildings = BuildingRow::valley_town(Vec2::new(-10.0, 0.0))
        .map_err(|_| "failed to build valley town buildings")?;
    Ok(ActiveScene::Waves {
        wave_model: WaveModel::CRUSTAL_DEFAULT,
        event: make_wave_event(1, 0.0, 0.0, 0.0, mw),
        stations: [
            Vec2::new(10.0, 0.0),
            Vec2::new(40.0, 0.0),
            Vec2::new(100.0, 0.0),
            Vec2::new(200.0, 0.0),
        ],
        buildings,
        time_s: 0.0,
        window_s: 90.0,
        steps: 0,
    })
}

fn build_town_scene(param_a: f64, param_b: f64) -> Result<ActiveScene, &'static str> {
    let mw = if param_a.is_finite() && (3.0..=8.5).contains(&param_a) {
        param_a
    } else {
        6.0
    };
    let depth_km = if param_b.is_finite() && (0.0..=30.0).contains(&param_b) && param_b > 0.0 {
        param_b
    } else {
        10.0
    };
    let epi = Vec2::new(-10.0, 0.0);
    let buildings = BuildingRow::valley_town(epi).map_err(|_| "failed to build town buildings")?;
    Ok(ActiveScene::Town {
        wave_model: WaveModel::CRUSTAL_DEFAULT,
        event: make_wave_event(1, epi.x, epi.y, depth_km, mw),
        stations: [
            Vec2::new(epi.x + 8.0, 0.0),
            Vec2::new(epi.x + 15.0, 0.0),
            Vec2::new(epi.x + 25.0, 0.0),
            Vec2::new(epi.x + 40.0, 0.0),
        ],
        buildings,
        time_s: 0.0,
        window_s: 45.0,
        steps: 0,
    })
}

/// Steps an active scene forward `n` iterations of `step_dt` seconds.
pub(crate) fn step_scene(scene: &mut ActiveScene, n: u32, step_dt: f64, time_scale: f64) {
    match scene {
        ActiveScene::Block {
            single,
            chain,
            history,
            steps: total,
        } => {
            for _ in 0..n {
                if let Some(sb) = single.as_mut() {
                    sb.step(Seconds(step_dt));
                    let s = sb.state();
                    history.extend_from_slice(&[
                        s.time_s,
                        s.spring_force,
                        s.block_vel,
                        s.driver_pos,
                    ]);
                } else if let Some(bk) = chain.as_mut() {
                    bk.step(Seconds(step_dt));
                    let s = bk.state();
                    let max_f = s.elastic_forces.iter().copied().fold(0.0_f64, f64::max);
                    let max_v = s.velocities.iter().copied().fold(0.0_f64, f64::max);
                    history.extend_from_slice(&[s.time_s, max_f, max_v, s.driver_pos]);
                }
                if history.len() > BLOCK_HISTORY_CAP * 4 {
                    let excess = history.len() - BLOCK_HISTORY_CAP * 4;
                    history.drain(0..excess);
                }
                *total += 1;
            }
        }
        ActiveScene::Ofc {
            fault,
            steps: total,
            events_per_step,
            flash,
            ..
        } => {
            for _ in 0..n {
                for f in flash.iter_mut() {
                    *f *= 0.84;
                }
                let batch = (*events_per_step).clamp(1, 200);
                let mut largest_mask_applied = false;
                let mut best_size = 0u32;
                for _ in 0..batch {
                    if let Some(ev) = fault.next_event() {
                        if ev.rupture_cells >= best_size {
                            best_size = ev.rupture_cells;
                            largest_mask_applied = true;
                            for (i, &c) in fault.state().last_rupture_counts.iter().enumerate() {
                                if c > 0 {
                                    flash[i] = 1.0;
                                }
                            }
                        }
                    }
                }
                if !largest_mask_applied {
                    for (i, &c) in fault.state().last_rupture_counts.iter().enumerate() {
                        if c > 0 {
                            flash[i] = flash[i].max(0.8);
                        }
                    }
                }
                *total += 1;
            }
        }
        ActiveScene::Triangulate {
            time_s,
            window_s,
            steps: total,
            ..
        } => {
            let dt = step_dt * time_scale;
            for _ in 0..n {
                *time_s = (*time_s + dt).min(*window_s);
                *total += 1;
            }
        }
        ActiveScene::Waves {
            wave_model,
            event,
            buildings,
            time_s,
            window_s,
            steps: total,
            ..
        }
        | ActiveScene::Town {
            wave_model,
            event,
            buildings,
            time_s,
            window_s,
            steps: total,
            ..
        } => {
            let dt = step_dt * time_scale;
            // Substep Newmark-β at <= 0.02 s so 2-storey (T = 0.2 s) and 6-storey (T = 0.6 s)
            // oscillators resolve every S-wave cycle accurately even for large UI steps.
            let substeps = ((dt / 0.02).ceil() as usize).clamp(1, 32);
            let sub_dt = dt / substeps as f64;
            let ev_slice = core::slice::from_ref(event);
            for _ in 0..n {
                for _ in 0..substeps {
                    let next_t = (*time_s + sub_dt).min(*window_s);
                    let eff_dt = next_t - *time_s;
                    if eff_dt > 1e-12 {
                        *time_s = next_t;
                        buildings.step_with_events(Seconds(eff_dt), ev_slice, *time_s, *wave_model);
                    }
                }
                *total += 1;
            }
        }
    }
}

/// Applies live parameter updates to an active scene.
pub(crate) fn set_scene_params(scene: &mut ActiveScene, param_a: f64, param_b: f64, param_c: f64) {
    match scene {
        ActiveScene::Block { single, chain, .. } => {
            if let Some(sb) = single.as_mut() {
                if param_a.is_finite() && param_a >= 0.0 {
                    sb.apply(SingleBlockInput::SetDriverVelocity(param_a));
                }
                if param_b.is_finite() && param_b >= 0.0 && param_b < sb.config().static_friction {
                    sb.apply(SingleBlockInput::SetFriction {
                        static_friction: sb.config().static_friction,
                        dynamic_friction: param_b,
                    });
                }
                if param_c.is_finite() && param_c > 0.0 {
                    sb.apply(SingleBlockInput::SetStiffness(param_c));
                }
            } else if let Some(bk) = chain.as_mut() {
                if param_a.is_finite() && param_a >= 0.0 {
                    bk.apply(BkInput::SetDriverVelocity(param_a));
                }
                if param_b.is_finite() && param_b >= 0.0 && param_b < bk.config().static_friction {
                    bk.apply(BkInput::SetDynamicFriction(param_b));
                }
                if param_c.is_finite() && param_c >= 0.0 {
                    bk.apply(BkInput::SetCoilStiffness(param_c));
                }
            }
        }
        ActiveScene::Ofc {
            fault,
            events_per_step,
            ..
        } => {
            if param_a.is_finite() && (0.05..=0.25).contains(&param_a) {
                fault.apply(OfcInput::SetAlpha(param_a));
            }
            if param_b.is_finite() && param_b >= 1.0 {
                *events_per_step = (param_b as u32).clamp(1, 200);
            }
        }
        ActiveScene::Triangulate {
            wave_model, event, ..
        } => {
            if param_a.is_finite() && (2.5..=8.8).contains(&param_a) {
                *event = make_wave_event(
                    event.id,
                    event.epicentre_km.x,
                    event.epicentre_km.y,
                    event.epicentre_km.z.abs(),
                    param_a,
                );
            }
            if param_b.is_finite() && param_c.is_finite() && param_b > param_c && param_c > 0.5 {
                if let Ok(wm) = WaveModel::new(param_b, param_c) {
                    *wave_model = wm;
                }
            }
        }
        ActiveScene::Waves {
            wave_model, event, ..
        }
        | ActiveScene::Town {
            wave_model, event, ..
        } => {
            if param_a.is_finite() && (2.5..=8.8).contains(&param_a) {
                *event = make_wave_event(
                    event.id,
                    event.epicentre_km.x,
                    event.epicentre_km.y,
                    event.epicentre_km.z.abs(),
                    param_a,
                );
            }
            if param_b.is_finite() && param_c.is_finite() && param_b > param_c && param_c > 0.5 {
                if let Ok(wm) = WaveModel::new(param_b, param_c) {
                    *wave_model = wm;
                }
            }
        }
    }
}

/// Triggers a new earthquake or injects OFC stress into the active scene.
pub(crate) fn trigger_scene_quake(
    scene: &mut ActiveScene,
    x_km: f64,
    y_km: f64,
    magnitude: f64,
) -> Result<(), &'static str> {
    match scene {
        ActiveScene::Ofc { fault, flash, .. } => {
            let w = fault.config().width;
            let h = fault.config().height;
            let gx = (x_km as isize).clamp(0, (w - 1) as isize) as usize;
            let gy = (y_km as isize).clamp(0, (h - 1) as isize) as usize;
            fault.apply(OfcInput::AddCellStress {
                x: gx,
                y: gy,
                delta: fault.config().threshold,
            });
            for (i, &c) in fault.state().last_rupture_counts.iter().enumerate() {
                if c > 0 {
                    flash[i] = 1.0;
                }
            }
            Ok(())
        }
        ActiveScene::Triangulate { event, time_s, .. } => {
            let mw = if magnitude > 0.0 {
                magnitude
            } else {
                event.magnitude
            };
            *event = make_wave_event(
                event.id + 1,
                clamp_f64(x_km, -95.0, 95.0),
                clamp_f64(y_km, -95.0, 95.0),
                0.0,
                mw,
            );
            *time_s = 0.0;
            Ok(())
        }
        ActiveScene::Waves {
            event,
            buildings,
            time_s,
            ..
        } => {
            let mw = if magnitude > 0.0 {
                magnitude
            } else {
                event.magnitude
            };
            *event = make_wave_event(event.id + 1, 0.0, 0.0, 0.0, mw);
            *time_s = 0.0;
            buildings.reset();
            Ok(())
        }
        ActiveScene::Town {
            event,
            buildings,
            time_s,
            ..
        } => {
            let mw = if magnitude > 0.0 {
                magnitude
            } else {
                event.magnitude
            };
            let ex = clamp_f64(x_km, -20.0, 20.0);
            let ey = clamp_f64(y_km, -20.0, 14.0);
            *event = make_wave_event(event.id + 1, ex, ey, event.epicentre_km.z.abs(), mw);
            *time_s = 0.0;
            buildings.reset();
            Ok(())
        }
        ActiveScene::Block { .. } => Err("trigger_quake is not used in block scene"),
    }
}
