use alloc::vec;
use alloc::vec::Vec;
use core::f64::consts::PI;

use simbiguity_core::{Simulation, Snapshot};
use simbiguity_geometry::{
    material_index, Absorber, AcousticLayout, Emitter, EmitterKind, FloorPatch, LayoutPortal,
    LayoutRoom, OUTSIDE_ROOM,
};
use simbiguity_math::float::{cos, sin};

use super::*;

fn idx(id: &str) -> u16 {
    material_index(id).expect("catalog material exists")
}

/// Bare flagship shell: 4.8 × 3.0 × 4.4 m oak floor, lime-plaster walls &
/// ceiling, 2.45 × 1.85 m wool-carpet rug patch, and 1.50 × 1.60 m glass window.
fn flagship_bare_shell_layout() -> AcousticLayout {
    AcousticLayout {
        rooms: vec![LayoutRoom {
            min: [-2.4, 0.0, -2.2],
            max: [2.4, 3.0, 2.2],
            floor: idx("oak"),
            walls: idx("lime-plaster"),
            ceiling: idx("lime-plaster"),
        }],
        patches: vec![FloorPatch {
            room: 0,
            min: [-0.905, -1.005],
            max: [1.545, 0.845],
            material: idx("wool-carpet"),
        }],
        portals: vec![LayoutPortal {
            rooms: [0, OUTSIDE_ROOM],
            centre: [2.4, 1.6, -0.15],
            width: 1.50,
            height: 1.60,
            leaf: idx("glass"),
            open: 0.0,
        }],
        absorbers: Vec::new(),
        emitters: vec![
            Emitter {
                kind: EmitterKind::Clock,
                room: 0,
                position: [1.22, 0.82, -0.15],
            },
            Emitter {
                kind: EmitterKind::Curtain,
                room: 0,
                position: [2.24, 1.55, 0.55],
            },
        ],
    }
}

/// Furnished flagship layout with the flagship room's measured furniture,
/// upholstery, books, wooden shutters, and curtain absorber areas.
fn flagship_furnished_layout() -> AcousticLayout {
    let mut layout = flagship_bare_shell_layout();
    layout.absorbers.push(Absorber {
        room: 0,
        material: idx("wool-carpet"),
        area: 28.0,
    });
    layout.absorbers.push(Absorber {
        room: 0,
        material: idx("linen"),
        area: 3.0,
    });
    layout.absorbers.push(Absorber {
        room: 0,
        material: idx("oak"),
        area: 48.0,
    });
    layout
}

/// Two adjacent 4 × 2.6 × 4 m house rooms connected by a walnut door portal
/// with a clock in room 0.
fn two_room_door_layout(door_open: f64) -> AcousticLayout {
    AcousticLayout {
        rooms: vec![
            LayoutRoom {
                min: [0.0, 0.0, 0.0],
                max: [4.0, 2.6, 4.0],
                floor: idx("oak"),
                walls: idx("lime-plaster"),
                ceiling: idx("lime-plaster"),
            },
            LayoutRoom {
                min: [4.0, 0.0, 0.0],
                max: [8.0, 2.6, 4.0],
                floor: idx("oak"),
                walls: idx("lime-plaster"),
                ceiling: idx("lime-plaster"),
            },
        ],
        patches: Vec::new(),
        portals: vec![LayoutPortal {
            rooms: [0, 1],
            centre: [4.0, 1.02, 2.0],
            width: 0.90,
            height: 2.04,
            leaf: idx("walnut"),
            open: door_open,
        }],
        absorbers: Vec::new(),
        emitters: vec![Emitter {
            kind: EmitterKind::Clock,
            room: 0,
            position: [2.0, 0.9, 2.0],
        }],
    }
}

/// Computes energy above `cutoff_hz` using a direct DFT over a short sample bank.
fn high_freq_energy(samples: &[f32], cutoff_hz: f64) -> f64 {
    let n = samples.len().min(2048);
    let min_k = ((cutoff_hz * n as f64) / SAMPLE_RATE).ceil() as usize;
    let max_k = n / 2;
    let mut energy = 0.0;
    for k in min_k..=max_k {
        let mut re = 0.0;
        let mut im = 0.0;
        let step = 2.0 * PI * (k as f64) / (n as f64);
        for (i, &s) in samples[..n].iter().enumerate() {
            let angle = step * (i as f64);
            re += f64::from(s) * cos(angle);
            im -= f64::from(s) * sin(angle);
        }
        energy += re * re + im * im;
    }
    energy
}

/// The bare flagship room shell (oak floor, wool-carpet rug, lime-plaster
/// walls/ceiling, glass window) matches the hand-calculated 1 kHz Sabine RT60
/// of `1.91 s ± 1%`.
#[test]
fn flagship_bare_shell_rt60_1khz() {
    let sc = Soundscape::from_layout(&flagship_bare_shell_layout(), 1).expect("build soundscape");
    let t60 = sc.scene().rooms()[0].room.rt60_sabine().expect("sabine")[3];
    assert!(
        (t60 - 1.91).abs() <= 1.91 * 0.01,
        "expected 1.91 ± 1% s at 1 kHz, got {t60:.4} s"
    );
}

/// Furnished flagship room with soft absorbers lands in the living-room realism
/// floor of `0.6 ± 0.2 s` at 500 Hz.
#[test]
fn flagship_furnished_rt60_500hz() {
    let sc = Soundscape::from_layout(&flagship_furnished_layout(), 1).expect("build soundscape");
    let t60 = sc.scene().rooms()[0].room.rt60_eyring().expect("eyring")[2];
    assert!(
        (t60 - 0.6).abs() <= 0.2,
        "expected 0.6 ± 0.2 s at 500 Hz, got {t60:.4} s"
    );
}

/// Walking 7.0 m straight at 1.4 m/s while grounded emits exactly 10 footfalls
/// (one every 0.70 m).
#[test]
fn footfalls_every_0_7_m() {
    let mut sc =
        Soundscape::from_layout(&flagship_bare_shell_layout(), 7).expect("build soundscape");
    let mut count = 0usize;
    let total_steps = 300usize; // 5.0 s at 60 Hz => 7.0 m at 1.4 m/s
    let mut x = -2.0;
    let dx = 1.4 * STEP_DT;
    let _ = sc.step(&WorldInput {
        eye: [x, 1.6, 1.5],
        yaw: 0.0,
        grounded: true,
        door_open: Vec::new(),
        curtain_speed: 0.0,
    });
    for _ in 0..total_steps {
        x += dx;
        let evs = sc.step(&WorldInput {
            eye: [x, 1.6, 1.5],
            yaw: 0.0,
            grounded: true,
            door_open: Vec::new(),
            curtain_speed: 0.0,
        });
        count += evs
            .iter()
            .filter(|e| e.kind == SoundEventKind::Footstep)
            .count();
    }
    assert_eq!(count, 10, "expected exactly 10 footfalls over 7.0 m");
}

/// Standing still for 600 steps emits zero footstep events.
#[test]
fn standing_still_makes_no_footsteps() {
    let mut sc =
        Soundscape::from_layout(&flagship_bare_shell_layout(), 7).expect("build soundscape");
    let input = WorldInput {
        eye: [0.0, 1.6, 0.0],
        yaw: 0.0,
        grounded: true,
        door_open: Vec::new(),
        curtain_speed: 0.0,
    };
    let mut count = 0usize;
    for _ in 0..600 {
        count += sc
            .step(&input)
            .iter()
            .filter(|e| e.kind == SoundEventKind::Footstep)
            .count();
    }
    assert_eq!(count, 0);
}

/// A wool-carpet footstep bank has at least 15 dB less energy above 1 kHz than
/// an oak footstep bank because carpet's low modulus lengthens contact time.
#[test]
fn rug_footstep_quieter_than_oak_above_1khz() {
    let sc = Soundscape::from_layout(&flagship_bare_shell_layout(), 11).expect("build soundscape");
    let oak_base = sc.footstep_bank_for(idx("oak")).expect("oak bank");
    let rug_base = sc.footstep_bank_for(idx("wool-carpet")).expect("rug bank");
    let mut oak_e = 0.0;
    let mut rug_e = 0.0;
    for v in 0..FOOTSTEP_VARIANTS {
        oak_e += high_freq_energy(&sc.banks()[oak_base + v], 1_000.0);
        rug_e += high_freq_energy(&sc.banks()[rug_base + v], 1_000.0);
    }
    let diff_db = 10.0 * (oak_e / rug_e.max(1e-30)).log10();
    assert!(
        diff_db >= 15.0,
        "expected rug >= 15 dB quieter than oak above 1 kHz, got {diff_db:.2} dB"
    );
}

/// Closing the walnut door between two rooms attenuates the clock in the next
/// room by at least 10 dB compared with the door wide open.
#[test]
fn clock_through_closed_door_quieter_than_open() {
    let mut sc_open =
        Soundscape::from_layout(&two_room_door_layout(1.0), 3).expect("open door soundscape");
    let mut sc_shut =
        Soundscape::from_layout(&two_room_door_layout(0.0), 3).expect("shut door soundscape");
    let input = WorldInput {
        eye: [6.0, 1.6, 2.0],
        yaw: 0.0,
        grounded: true,
        door_open: Vec::new(),
        curtain_speed: 0.0,
    };
    let mut gain_open = 0.0;
    let mut gain_shut = 0.0;
    for _ in 0..60 {
        for ev in sc_open.step(&input) {
            if ev.kind == SoundEventKind::Clock {
                gain_open = ev.gain;
            }
        }
        for ev in sc_shut.step(&input) {
            if ev.kind == SoundEventKind::Clock {
                gain_shut = ev.gain;
            }
        }
    }
    assert!(gain_open > 0.0 && gain_shut > 0.0);
    let drop_db = 20.0 * (gain_open / gain_shut).log10();
    assert!(
        drop_db >= 10.0,
        "expected >= 10 dB drop through closed door, got {drop_db:.2} dB"
    );
}

/// Curtain rustle emits zero events when cloth speed is below 0.02 m/s.
#[test]
fn curtain_rustle_silent_when_still() {
    let mut sc =
        Soundscape::from_layout(&flagship_bare_shell_layout(), 5).expect("build soundscape");
    let mut count = 0usize;
    for speed in [0.0, 0.005, 0.019] {
        let input = WorldInput {
            eye: [0.0, 1.6, 0.0],
            yaw: 0.0,
            grounded: true,
            door_open: Vec::new(),
            curtain_speed: speed,
        };
        for _ in 0..30 {
            count += sc
                .step(&input)
                .iter()
                .filter(|e| e.kind == SoundEventKind::Curtain)
                .count();
        }
    }
    assert_eq!(count, 0);
}

/// Doubling curtain cloth speed raises rustle level by `20·log10(2) = 6.02 ± 0.1 dB`.
#[test]
fn curtain_rustle_louder_with_breeze() {
    let mut sc_lo =
        Soundscape::from_layout(&flagship_bare_shell_layout(), 5).expect("build soundscape");
    let mut sc_hi =
        Soundscape::from_layout(&flagship_bare_shell_layout(), 5).expect("build soundscape");
    let ev_lo = sc_lo
        .step(&WorldInput {
            eye: [0.0, 1.6, 0.0],
            yaw: 0.0,
            grounded: true,
            door_open: Vec::new(),
            curtain_speed: 0.25,
        })
        .iter()
        .find(|e| e.kind == SoundEventKind::Curtain)
        .copied()
        .expect("low breeze rustle");
    let ev_hi = sc_hi
        .step(&WorldInput {
            eye: [0.0, 1.6, 0.0],
            yaw: 0.0,
            grounded: true,
            door_open: Vec::new(),
            curtain_speed: 0.50,
        })
        .iter()
        .find(|e| e.kind == SoundEventKind::Curtain)
        .copied()
        .expect("high breeze rustle");
    let delta_db = 20.0 * (ev_hi.gain / ev_lo.gain).log10();
    assert!(
        (delta_db - 6.02).abs() <= 0.1,
        "expected 6.02 ± 0.1 dB on speed doubling, got {delta_db:.3} dB"
    );
}

/// Live voices per step never exceed `MAX_VOICES` (16), and excess quiet voices
/// are dropped deterministically.
#[test]
fn voice_cap_holds() {
    let mut layout = flagship_bare_shell_layout();
    for i in 0..28 {
        layout.emitters.push(Emitter {
            kind: EmitterKind::Clock,
            room: 0,
            position: [-2.0 + (i as f64) * 0.15, 1.0, -1.5],
        });
    }
    let mut sc = Soundscape::from_layout(&layout, 9).expect("build soundscape");
    let input = WorldInput {
        eye: [0.0, 1.6, 0.0],
        yaw: 0.0,
        grounded: true,
        door_open: Vec::new(),
        curtain_speed: 0.4,
    };
    assert_eq!(MAX_VOICES, 16);
    for _ in 0..90 {
        let evs = sc.step(&input);
        assert!(evs.len() <= 16);
        assert!(sc.active_voice_count() <= 16);
    }
}

/// Replaying the same layout, seed, and 600-step pose script (and saving/restoring
/// via `Snapshot` / `Simulation`) produces bit-identical banks and event buffers.
#[test]
fn soundscape_replay_is_bit_identical() {
    let layout = flagship_furnished_layout();
    let mut a = Soundscape::from_layout(&layout, 42).expect("build a");
    let mut b = Soundscape::from_layout(&layout, 42).expect("build b");
    assert_eq!(a.banks(), b.banks());
    assert_eq!(a.impulse_responses(), b.impulse_responses());

    let mut snap = None;
    for step in 0..600 {
        let t = (step as f64) * STEP_DT;
        let input = WorldInput {
            eye: [-1.8 + 0.5 * sin(t), 1.6, 1.0 - 0.6 * cos(t)],
            yaw: 0.25 * t,
            grounded: true,
            door_open: Vec::new(),
            curtain_speed: if step % 60 < 30 { 0.3 } else { 0.0 },
        };
        let ev_a = a.step(&input).to_vec();
        b.apply(input);
        Simulation::step(&mut b, simbiguity_core::Seconds(STEP_DT));
        assert_eq!(&ev_a, b.state(), "mismatch at step {step}");
        if step == 299 {
            snap = Some(a.snapshot());
        }
    }

    let snap = snap.expect("snapshot captured");
    let mut c = Soundscape::from_layout(&layout, 42).expect("build c");
    c.restore(&snap);
    for step in 300..360 {
        let t = (step as f64) * STEP_DT;
        let input = WorldInput {
            eye: [-1.8 + 0.5 * sin(t), 1.6, 1.0 - 0.6 * cos(t)],
            yaw: 0.25 * t,
            grounded: true,
            door_open: Vec::new(),
            curtain_speed: if step % 60 < 30 { 0.3 } else { 0.0 },
        };
        let ev_c = c.step(&input).to_vec();
        let ev_b_again = {
            let mut d = Soundscape::from_layout(&layout, 42).expect("build d");
            d.restore(&snap);
            for s in 300..=step {
                let ts = (s as f64) * STEP_DT;
                let inp = WorldInput {
                    eye: [-1.8 + 0.5 * sin(ts), 1.6, 1.0 - 0.6 * cos(ts)],
                    yaw: 0.25 * ts,
                    grounded: true,
                    door_open: Vec::new(),
                    curtain_speed: if s % 60 < 30 { 0.3 } else { 0.0 },
                };
                let _ = d.step(&inp);
            }
            d.last_events().to_vec()
        };
        assert_eq!(ev_c, ev_b_again);
    }
}

/// `Soundscape::impulse_response` looks up room impulse responses by typed
/// `RoomId` (returning `None` out of bounds), and emitted `SoundEvent::room`
/// reports the listener's typed `RoomId`.
#[test]
fn sound_event_room_and_impulse_response_use_typed_room_id() {
    let layout = two_room_door_layout(1.0);
    let mut sc = Soundscape::from_layout(&layout, 11).expect("build two-room soundscape");

    let ir0 = sc.impulse_response(RoomId(0)).expect("room 0 IR");
    let ir1 = sc.impulse_response(RoomId(1)).expect("room 1 IR");
    assert_eq!(ir0, sc.impulse_responses()[0].as_slice());
    assert_eq!(ir1, sc.impulse_responses()[1].as_slice());
    assert!(!ir0.is_empty());
    assert!(sc.impulse_response(RoomId(99)).is_none());

    // Step in room 0 until a clock tick fires and check its typed room ID.
    let mut seen_room_0 = false;
    for _ in 0..40 {
        let evs = sc.step(&WorldInput {
            eye: [2.0, 1.6, 2.0],
            ..WorldInput::default()
        });
        for ev in evs {
            assert_eq!(ev.room, RoomId(0));
            seen_room_0 = true;
        }
    }
    assert!(seen_room_0);

    // Move listener into room 1 and confirm emitted events tag RoomId(1).
    let mut seen_room_1 = false;
    for _ in 0..40 {
        let evs = sc.step(&WorldInput {
            eye: [6.0, 1.6, 2.0],
            ..WorldInput::default()
        });
        for ev in evs {
            assert_eq!(ev.room, RoomId(1));
            seen_room_1 = true;
        }
    }
    assert!(seen_room_1);
}

/// Real-time budget check: per-step p99 for one 1/60 s flagship
/// `Soundscape::step` stays at or below 0.1 ms on the reference core.
#[test]
#[ignore = "realtime_budget"]
fn world_step_cost() {
    let mut sc = Soundscape::from_layout(&flagship_furnished_layout(), 1).expect("build");
    let steps = 600usize;
    let mut step_ms = Vec::with_capacity(steps);
    for s in 0..steps {
        let t = (s as f64) * STEP_DT;
        let input = WorldInput {
            eye: [-1.5 + 0.6 * sin(t), 1.6, 0.8 * cos(t)],
            yaw: t,
            grounded: true,
            door_open: Vec::new(),
            curtain_speed: 0.35,
        };
        let t0 = std::time::Instant::now();
        let evs = sc.step(&input);
        core::hint::black_box(evs.len());
        step_ms.push(t0.elapsed().as_secs_f64() * 1000.0);
    }
    step_ms.sort_by(f64::total_cmp);
    let p99_ms = step_ms[(step_ms.len() * 99) / 100];
    assert!(
        p99_ms <= 0.1,
        "world_step_cost p99 {p99_ms:.4} ms exceeded 0.1 ms budget"
    );
}

/// Same-run interleaved ratio regression guard for 600 flagship `Soundscape::step`
/// ticks against the standard latency reference loop (ratio <= 1.25).
#[test]
#[ignore = "same_run_ratio"]
fn world_step_ratio_guard() {
    let layout = flagship_furnished_layout();
    let mut sc = Soundscape::from_layout(&layout, 1).expect("build");
    let mut sink = 0usize;
    let m = simbiguity_core::timing::measure_interleaved_ratio(
        7,
        || {
            for s in 0..600usize {
                let t = (s as f64) * STEP_DT;
                let evs = sc.step(&WorldInput {
                    eye: [-1.5 + 0.6 * sin(t), 1.6, 0.8 * cos(t)],
                    yaw: t,
                    grounded: true,
                    door_open: Vec::new(),
                    curtain_speed: 0.35,
                });
                sink = sink.wrapping_add(evs.len());
            }
        },
        || {
            core::hint::black_box(simbiguity_core::timing::reference_work_loop(300_000));
        },
    );
    core::hint::black_box(sink);
    let enforce = !cfg!(debug_assertions) && !cfg!(coverage);
    simbiguity_core::timing::check_ratio_budget(&m, 1.25, enforce, "world_step_ratio_guard")
        .unwrap_or_else(|e| panic!("{e}"));
}

/// Real-time budget check: one-time bank and IR synthesis for the flagship
/// layout stays at or below 40 ms on the reference core.
#[test]
#[ignore = "realtime_budget"]
fn bank_build_cost() {
    let layout = flagship_furnished_layout();
    let start = std::time::Instant::now();
    let sc = Soundscape::from_layout(&layout, 1).expect("build");
    let ms = start.elapsed().as_secs_f64() * 1000.0;
    core::hint::black_box(sc.banks().len());
    assert!(
        ms <= 40.0,
        "bank_build_cost {ms:.2} ms exceeded 40 ms budget"
    );
}
