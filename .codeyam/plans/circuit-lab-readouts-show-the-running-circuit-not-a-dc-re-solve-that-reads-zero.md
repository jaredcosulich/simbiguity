---
title: "Circuit Lab readouts show the running circuit, not a DC re-solve that reads zero"
mode: ui
createdAt: "2026-12-27T11:05:21Z"
source: manual
---

## Summary

The Circuit Lab's readouts are wrong for most of its six experiments. Each experiment's `readouts()` calls `sim.solve()`, which is a **DC** solve: capacitors open, inductors as wires, the AC source at its DC value. So while the scope shows a live sine wave, the panel beside it reads 0 V of rectifier peak, 0 A of RLC current and 0 V of RC output. The RC "Phase Lag" is a hard-coded `0`, so the lab's 45° lesson cannot be read from the panel at all. Two supplies also contradict the lesson the lab was specified to teach. The LED runs from 9 V, so the specified "160 Ω gives 20 mA" blows the LED instead. The 1 Ω ladder runs from 9 V, so it reads 5.56 A instead of the golden-ratio 0.618 A. Five of the six integration tests that pin these values are `it.skip`. This plan takes the readouts from the running transient and the probe traces, fixes the two supplies, and un-skips the tests.

## Investigation

- `site/demos/circuit-lab/experiments.js`: every `readouts` closure starts `const resData = sim.solve();`. The `rc` experiment returns `"Phase Lag": 0` as a literal, and `ladder` and `led` call `sim.battery(1, 0, 9)` / `sim.battery(1, 0, 9.0)`.
- `site/js/simbiguity.js`: `solve()` calls `circuits_solve`, and `step(dt)` calls `circuits_step`, which already returns `{ solved, parts, issues }` for the transient state.
- `crates/simbiguity-circuits/src/sim.rs`, `Sim::solve`: "Runs a DC solve, treating capacitors as open and inductors as wires," and it replaces `self.analysis`. The lab's loop in `site/demos/circuit-lab/lab.js` steps the transient (`currentCircuit.step(stepSize)`), then calls `setupData.readouts()` each frame, so each frame's displayed numbers come from a DC re-solve.
- `site/integration/circuit-lab-experiments.test.js` skips five tests, each with its observed value: rectifier "observed peak 0.00 (3.75e-28)", RLC "observed amplitude 0", RC "observed output amp 0, lag 0", ladder "observed 5.562305898749054", and `rlc_sweep_peaks_at_1591_hz` "observed amplitude 0". The LED R=160 test is skipped with "bulb 2 blew".
- The lab's spec (`.codeyam/plans/completed/circuit-lab-demo-leds-rectifiers-resonance-and-a-live-oscilloscope.md`) says "at R = 160 Ω, the readout shows 20.0 mA", "Big ladder … reads source current → 0.618 A", and "the scope shows … the 45° lag at 159 Hz". From 9 V, 160 Ω gives (9 − 1.8)/160 = 45 mA, which is 2.25× rated, so the LED blows. The infinite 1 Ω ladder is φ = 1.618 Ω, so 9 V gives 5.562 A, which is exactly the skipped test's observed value. The engine is right in both cases. The supplies are wrong for the lesson.

## Key Decisions

- **Readouts come from the transient, never from `solve()` mid-run.** Instantaneous values come from the `parts` that `step()` returns, which the loop already has. Peak, amplitude and phase lag come from the probe ring buffers the scope already reads (`probes[i].read()`). Peak is the max over the last full period. Amplitude is (max − min)/2. Phase lag is the time between matching rising zero crossings of channel 1 and channel 2, × 360·f. That is plain arithmetic over Rust's samples, with no physics in JS. If the arithmetic grows past a few lines, put it in Rust behind one export instead.
- **Fix the supplies, not the tests.** Power the LED experiment from 5 V: (5 − 1.8)/160 = 20 mA, and it still blows at the 47 Ω end of the slider. Power the ladder from 1 V, so the readout is 1/φ = 0.618034 A, which is the golden-ratio lesson. The tests' expected values are what the lab was specified to show.
- **The ladder keeps its single DC `solve()`**, since it is a DC experiment. Only the AC and transient experiments stop re-solving.
- Confirm at execution whether calling `Sim::solve` mid-transient also disturbs the next `step` through `self.analysis`. If it does, that is a second symptom of the same fix and needs no extra work.

## Implementation

### 1. Transient readouts

**File**: `site/demos/circuit-lab/experiments.js`

Change `readouts` to take the latest step result and the probe samples, as `readouts(stepResult)`. Compute peak, amplitude and phase lag from the probe traces as described above. Remove the literal `"Phase Lag": 0`.

### 2. The loop passes the step result through

**File**: `site/demos/circuit-lab/lab.js`

Keep the last `step()` return value from the inner loop and pass it to `setupData.readouts(...)`.

### 3. Supplies that match the lesson

**File**: `site/demos/circuit-lab/experiments.js`

Set the LED battery to 5 V and the ladder battery to 1 V, in both the `sim.battery` call and the `parts` layout `emf`, so the 3D board label matches.

### 4. Un-skip the experiments

**File**: `site/integration/circuit-lab-experiments.test.js`

Remove all six `it.skip`s and rename the `it()` titles to the snake_case names in Acceptance Values (`rectifier_output_peak`, `rlc_current_amplitude_at_resonance`, `rc_lowpass_amplitude_and_lag_at_corner`, `ladder_source_current_is_one_over_phi`, `led_current_at_160_ohms`) so each value is pinned by name; update their registry entries. Remove the harness comment that pre-creates 20 nodes if the setup functions turn out not to need it, and drive readouts the way the lab now does.

## Reused existing code

- `createProbeReader` in `site/js/simbiguity.js`: probe samples, already read each frame for the scope
- `findTrigger` in `site/demos/circuit-lab/scope.js`: rising-edge trigger detection, reusable for the zero crossings behind phase lag
- `formatReadouts` in `site/demos/circuit-lab/readouts.js`: display formatting, unchanged

## Reproduction Test

The Circuit Lab's AC readouts come from a DC re-solve, so the rectifier's output peak reads 0 V while the scope shows a 9.3 V half-wave.

**Target**: `site/integration/circuit-lab-experiments.test.js` — run with `codeyam-editor editor refresh-tests --test rectifier_output_peak`.

```js
  // The half-wave rectifier's output peak is the 10 V sine minus one diode drop,
  // read from the running transient: a DC re-solve would report 0 V here.
  it("rectifier_output_peak", async () => {
    const res = await runExp("rectifier", {});
    assert.ok(Math.abs(res.peak - 9.29) <= 0.02);
  });
```

Status: PROPOSED — confirm red at execution. Expected failure: `res.peak` is about 3.75e-28, so the `<= 0.02` assertion fails. This is the existing skipped `rectifier` test with `.skip` removed and its title renamed.

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `rectifier_output_peak` | 9.29 | ±0.02 | required | output peak, V |
| `rlc_current_amplitude_at_resonance` | 0.100 | ±0.002 | required | current amplitude, A |
| `rc_lowpass_amplitude_and_lag_at_corner` | 0.707 | ±0.01 | required | output amplitude, V; lag 45° ± 2° in the same test |
| `ladder_source_current_is_one_over_phi` | 0.618034 | ±1e-6 | required | source current, A, from 1 V |
| `led_current_at_160_ohms` | 0.020 | ±0.0001 | required | LED current, A, from 5 V |
| `rlc_sweep_peaks_at_1591_hz` | 0 | 2% | target | peak-frequency error |

## Scenarios to Demonstrate

- RC low-pass at 159 Hz: the scope shows the lagging output, and the panel reads 0.71 V and 45°
- RLC at resonance reading 0.100 A, and off resonance at 1 kHz reading much less
- LED at 160 Ω lit at 20 mA, and at 47 Ω blown with the engine's issue text
- The 1000-rung ladder reading 0.618 A, with its solve time