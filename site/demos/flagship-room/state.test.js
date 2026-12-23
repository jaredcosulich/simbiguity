import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  DEFAULT_SEED,
  LOAD_STAGE_LABELS,
  cameraPoseFromHash,
  formatLoadStage,
  formatQualityRung,
  formatReadouts,
  formatWearAgeLabel,
  formatWearUseLabel,
  governorReplayFromHash,
  hashFromState,
  indirectLightLabel,
  motionReplayFromHash,
  renderScaleFromHash,
  stateFromHash,
  walkAxes,
} from "./state.js";

describe("stateFromHash", () => {
  // An empty hash and query default to noon period room with seed 101, zero time, live probes and default mixing.
  it("returns default state for empty inputs", () => {
    assert.deepEqual(stateFromHash("", ""), {
      preset: "noon",
      to: null,
      mode: "room",
      seed: DEFAULT_SEED,
      t: 0,
      adapt: 0,
      compare: false,
      baked: false,
      lampOnly: false,
      lamp: 1,
      carry: 0,
      air: true,
      age: 40,
      use: 0.5,
    });
  });

  // Query parameters and hash parameters merge with hash taking precedence over search.
  it("parses preset mode seed and time with hash precedence", () => {
    assert.deepEqual(
      stateFromHash("#preset=lamplight&seed=202", "?preset=golden&view=seeds&t=1.5"),
      {
        preset: "lamplight",
        to: null,
        mode: "seeds",
        seed: 202,
        t: 1.5,
        adapt: 0,
        compare: false,
        baked: false,
        lampOnly: false,
        lamp: 1,
        carry: 0,
        air: true,
        age: 40,
        use: 0.5,
      },
    );
  });

  // Parses deterministic eye-adaptation transitions and reference comparison flag from hash.
  it("parses adaptation transition target duration and compare flag", () => {
    assert.deepEqual(
      stateFromHash("#preset=moonlight&to=lamplight&adapt=0.4&compare=1"),
      {
        preset: "moonlight",
        to: "lamplight",
        mode: "room",
        seed: DEFAULT_SEED,
        t: 0,
        adapt: 0.4,
        compare: true,
        baked: false,
        lampOnly: false,
        lamp: 1,
        carry: 0,
        air: true,
        age: 40,
        use: 0.5,
      },
    );
    assert.equal(stateFromHash("#compare=0").compare, false);
    assert.equal(stateFromHash("#adapt=9999").adapt, 600);
  });

  // Parses baked lightmap toggle, lamp-only switch, clamped dimmer and carried-box slider from hash.
  it("parses baked lampOnly lamp dimmer and carry box parameters", () => {
    const s = stateFromHash("#preset=lamplight&baked=1&lampOnly=1&lamp=0.35&carry=0.75");
    assert.equal(s.baked, true);
    assert.equal(s.lampOnly, true);
    assert.equal(s.lamp, 0.35);
    assert.equal(s.carry, 0.75);
    assert.equal(stateFromHash("#baked=0&lamp=-2&carry=5").baked, false);
    assert.equal(stateFromHash("#lamp=-2&carry=5").lamp, 0);
    assert.equal(stateFromHash("#lamp=-2&carry=5").carry, 1);
  });

  // Invalid values fall back safely and time offset clamps at 10 seconds.
  it("falls back on invalid values and clamps time", () => {
    assert.deepEqual(
      stateFromHash("#preset=bogus&to=invalid&view=bad&seed=-5&t=99&adapt=-2"),
      {
        preset: "noon",
        to: null,
        mode: "room",
        seed: DEFAULT_SEED,
        t: 10,
        adapt: 0,
        compare: false,
        baked: false,
        lampOnly: false,
        lamp: 1,
        carry: 0,
        air: true,
        age: 40,
        use: 0.5,
      },
    );
  });

  // Non-numeric seed and negative time reset to default seed and zero time.
  it("rejects non-numeric seed and negative time", () => {
    assert.deepEqual(
      stateFromHash("#seed=abc&t=-3"),
      {
        preset: "noon",
        to: null,
        mode: "room",
        seed: DEFAULT_SEED,
        t: 0,
        adapt: 0,
        compare: false,
        baked: false,
        lampOnly: false,
        lamp: 1,
        carry: 0,
        air: true,
        age: 40,
        use: 0.5,
      },
    );
  });

  // Accepts open and studio showcase view modes from URL hash.
  it("parses open and studio showcase modes", () => {
    assert.deepEqual(stateFromHash("#view=open"), {
      preset: "noon",
      to: null,
      mode: "open",
      seed: DEFAULT_SEED,
      t: 0,
      adapt: 0,
      compare: false,
      baked: false,
      lampOnly: false,
      lamp: 1,
      carry: 0,
      air: true,
      age: 40,
      use: 0.5,
    });
    assert.deepEqual(stateFromHash("#view=studio&seed=202"), {
      preset: "noon",
      to: null,
      mode: "studio",
      seed: 202,
      t: 0,
      adapt: 0,
      compare: false,
      baked: false,
      lampOnly: false,
      lamp: 1,
      carry: 0,
      air: true,
      age: 40,
      use: 0.5,
    });
  });

  // Parses air=0 and air=false overrides to disable volumetric air light shafts.
  it("parses volumetric air toggle flag from hash", () => {
    assert.equal(stateFromHash("#air=0").air, false);
    assert.equal(stateFromHash("#air=false").air, false);
    assert.equal(stateFromHash("#air=off").air, false);
    assert.equal(stateFromHash("#air=1").air, true);
  });
});

describe("hashFromState", () => {
  // Default state serializes to an empty hash so clean links stay short.
  it("omits default values", () => {
    assert.equal(hashFromState({ preset: "noon", mode: "room", seed: DEFAULT_SEED }), "");
  });

  // Non-default preset, showcase mode and seed round-trip through stateFromHash.
  it("round-trips non-default state", () => {
    const s = { preset: "moonlight", mode: "seeds", seed: 303 };
    const hash = hashFromState(s);
    assert.equal(hash, "#preset=moonlight&view=seeds&seed=303");
    assert.deepEqual(stateFromHash(hash), {
      ...s,
      to: null,
      t: 0,
      adapt: 0,
      compare: false,
      baked: false,
      lampOnly: false,
      lamp: 1,
      carry: 0,
      air: true,
      age: 40,
      use: 0.5,
    });
  });

  // Serializes air=0 when volumetric air is disabled and round-trips through stateFromHash.
  it("round-trips disabled volumetric air in hash", () => {
    const hash = hashFromState({ preset: "noon", mode: "room", seed: DEFAULT_SEED, air: false });
    assert.equal(hash, "#air=0");
    assert.equal(stateFromHash(hash).air, false);
  });

  // Round-trips baked mode, lamp-only switch, lamp dimmer and carry-box position.
  it("round-trips baked and light mixing fields", () => {
    const hash = hashFromState({
      preset: "lamplight",
      mode: "room",
      seed: DEFAULT_SEED,
      baked: true,
      lampOnly: true,
      lamp: 0.3,
      carry: 0.65,
      compare: true,
    });
    assert.equal(hash, "#preset=lamplight&baked=1&lampOnly=1&lamp=0.30&carry=0.65&compare=1");
    const parsed = stateFromHash(hash);
    assert.equal(parsed.baked, true);
    assert.equal(parsed.lampOnly, true);
    assert.equal(parsed.lamp, 0.3);
    assert.equal(parsed.carry, 0.65);
    assert.equal(parsed.compare, true);
  });

  // Serializes open, studio, and reflections showcase modes into #view=... hashes.
  it("round-trips open studio and reflections showcase modes", () => {
    assert.equal(hashFromState({ preset: "noon", mode: "open", seed: DEFAULT_SEED }), "#view=open");
    assert.equal(
      hashFromState({ preset: "noon", mode: "studio", seed: DEFAULT_SEED }),
      "#view=studio",
    );
    assert.equal(
      hashFromState({ preset: "noon", mode: "reflections", seed: DEFAULT_SEED }),
      "#view=reflections",
    );
    assert.equal(stateFromHash("", "?view=reflections").mode, "reflections");
  });
});

describe("formatReadouts", () => {
  // Formats lighting label, view mode, triangle count, exposure, scale and frame ms.
  it("formats room readouts with active frame time", () => {
    const out = formatReadouts(
      {
        preset: "golden",
        mode: "room",
        propCount: 22,
        triangleCount: 36314,
        ev100: 7.4,
        adaptationLuminance: 4.25,
        renderScale: 0.85,
        seed: 101,
      },
      12.34,
    );
    assert.equal(out["r-preset"], "Golden hour");
    assert.equal(out["r-mode"], "Period room");
    assert.equal(out["r-props"], "22");
    assert.equal(out["r-tris"], "36,314");
    assert.equal(out["r-ev"], "EV 7.4");
    assert.equal(out["r-adapt"], "4.25 cd/m²");
    assert.equal(out["r-scale"], "85%");
    assert.equal(out["r-frame"], "12.3 ms");
    assert.equal(out["r-seed"], "101");
  });

  // Uses 3-seed label and en-dash placeholder when frame time is zero.
  it("formats seed showcase mode and zero frame time", () => {
    const out = formatReadouts(
      {
        preset: "moonlight",
        mode: "seeds",
        propCount: 3,
        triangleCount: 4500,
        ev100: -2.6,
        adaptationLuminance: 0.015,
        renderScale: 1.0,
        seed: 202,
      },
      0,
    );
    assert.equal(out["r-preset"], "Moonlight (lamps off)");
    assert.equal(out["r-mode"], "3-seed chair");
    assert.equal(out["r-adapt"], "0.015 cd/m²");
    assert.equal(out["r-frame"], "–");
  });

  // Uses dedicated labels for open and studio showcase modes.
  it("formats open and studio mode labels", () => {
    const openOut = formatReadouts(
      {
        preset: "noon",
        mode: "open",
        propCount: 5,
        triangleCount: 12000,
        ev100: 5.4,
        renderScale: 0.85,
        seed: 101,
      },
      6.2,
    );
    const studioOut = formatReadouts(
      {
        preset: "noon",
        mode: "studio",
        propCount: 6,
        triangleCount: 18000,
        ev100: 5.4,
        renderScale: 0.85,
        seed: 101,
      },
      7.1,
    );
    const reflOut = formatReadouts(
      {
        preset: "noon",
        mode: "reflections",
        propCount: 31,
        triangleCount: 40000,
        ev100: 8.0,
        renderScale: 0.85,
        seed: 101,
      },
      9.4,
    );
    assert.equal(openOut["r-mode"], "Open parts");
    assert.equal(studioOut["r-mode"], "3-seed easel & box");
    assert.equal(reflOut["r-mode"], "Brass & chrome reflections");
  });
});

describe("walkAxes", () => {
  // Single directional keys produce unit forward or strafe axes.
  it("maps WASD and arrow keys to forward and strafe axes", () => {
    assert.deepEqual(walkAxes(new Set(["KeyW"])), [1, 0]);
    assert.deepEqual(walkAxes(new Set(["ArrowDown", "KeyD"])), [-1, 1]);
  });

  // Opposing keys cancel cleanly to zero.
  it("cancels opposing keys", () => {
    assert.deepEqual(walkAxes(new Set(["KeyW", "KeyS", "KeyA", "KeyD"])), [0, 0]);
  });
});

describe("cameraPoseFromHash", () => {
  // Missing pose parameters default to zero walk and look offsets.
  it("returns zero offsets for empty inputs", () => {
    assert.deepEqual(cameraPoseFromHash("", ""), { fwd: 0, str: 0, yaw: 0, pitch: 0 });
  });

  // Parses walk and look offsets from hash and search with hash taking precedence.
  it("parses walk and look offsets with hash precedence", () => {
    assert.deepEqual(
      cameraPoseFromHash("#preset=moonlight&fwd=1.1&yaw=15&pitch=-20", "?fwd=0.5&str=-0.4"),
      { fwd: 1.1, str: -0.4, yaw: 15, pitch: -20 },
    );
  });

  // Clamps out-of-range offsets and falls back to zero on non-numeric values.
  it("clamps extreme values and ignores non-numeric inputs", () => {
    assert.deepEqual(
      cameraPoseFromHash("#fwd=99&str=-50&yaw=999&pitch=-200"),
      { fwd: 6, str: -6, yaw: 180, pitch: -75 },
    );
    assert.deepEqual(
      cameraPoseFromHash("#fwd=abc&str=&yaw=NaN&pitch=Infinity"),
      { fwd: 0, str: 0, yaw: 0, pitch: 0 },
    );
  });
});

describe("renderScaleFromHash", () => {
  // Returns null when scale is omitted, auto, or non-numeric, and clamps finite values to 0.5..1.
  it("parses and clamps temporal upscaler scale override", () => {
    assert.equal(renderScaleFromHash("", ""), null);
    assert.equal(renderScaleFromHash("#scale=auto", ""), null);
    assert.equal(renderScaleFromHash("#scale=bad", ""), null);
    assert.equal(renderScaleFromHash("#preset=noon&scale=0.67", ""), 0.67);
    assert.equal(renderScaleFromHash("#preset=noon", "?scale=0.77"), 0.77);
    assert.equal(renderScaleFromHash("#scale=0.1", "?scale=0.9"), 0.5);
    assert.equal(renderScaleFromHash("#scale=3.0", ""), 1);
  });
});

describe("formatQualityRung", () => {
  // Formats each ordered quality-ladder rung label and includes render-scale percentage on render-scale rung.
  it("formats all quality rungs and defaults safely to Full", () => {
    assert.equal(formatQualityRung({}), "Full (RT GI)");
    assert.equal(formatQualityRung({ qualityRung: "full" }), "Full (RT GI)");
    assert.equal(
      formatQualityRung({ qualityRung: "render-scale", renderScale: 0.72 }),
      "Render scale (72%)",
    );
    assert.equal(formatQualityRung({ qualityRung: "gi-scale" }), "GI scale 50%");
    assert.equal(formatQualityRung({ qualityRung: "gi-samples" }), "GI samples 50%");
    assert.equal(formatQualityRung({ qualityRung: "shadows" }), "Shadows 1024px");
    assert.equal(formatQualityRung({ qualityRung: "probe-gi" }), "Probe GI");
    assert.equal(formatQualityRung({ qualityRung: "custom" }), "custom");
  });
});

describe("indirectLightLabel", () => {
  // Prioritizes baked lightmaps, then governor probe fallback, then live ReSTIR GI vs live probes.
  it("selects the indirect lighting label from state executor and readouts", () => {
    const rtExec = { isRtGiFrameActive: () => true };
    const probeExec = { isRtGiFrameActive: () => false };
    assert.equal(indirectLightLabel({ baked: true }, rtExec, { useProbeGi: true }), "Baked lightmaps");
    assert.equal(indirectLightLabel({ baked: false }, rtExec, { useProbeGi: true }), "Live probes (governor)");
    assert.equal(indirectLightLabel({ baked: false }, rtExec, { useProbeGi: false }), "WebGPU ReSTIR GI");
    assert.equal(indirectLightLabel({ baked: false }, probeExec, { useProbeGi: false }), "Live probes");
  });
});

describe("governorReplayFromHash", () => {
  // Returns null when absent or invalid, merges query and hash with hash precedence, and clamps frame time and counts.
  it("parses and clamps deterministic governor replay parameters", () => {
    assert.equal(governorReplayFromHash("", ""), null);
    assert.equal(governorReplayFromHash("#govWalk=bad", ""), null);
    assert.equal(governorReplayFromHash("#govWalk=24,0", ""), null);
    assert.deepEqual(
      governorReplayFromHash("#govWalk=65,16&govStill=45,20", "?govWalk=20,2"),
      { walk: { ms: 65, frames: 16 }, still: { ms: 45, frames: 20 } },
    );
    assert.deepEqual(
      governorReplayFromHash("#govWalk=9999,500", ""),
      { walk: { ms: 500, frames: 120 }, still: null },
    );
  });

  // Parses optional govCalm replay phase alone or alongside govWalk and govStill with clamping.
  it("parses optional govCalm phase alongside walk and still phases", () => {
    assert.deepEqual(
      governorReplayFromHash("#govWalk=165,1&govCalm=3,24", ""),
      { walk: { ms: 165, frames: 1 }, calm: { ms: 3, frames: 24 }, still: null },
    );
    assert.deepEqual(
      governorReplayFromHash("#govCalm=0.2,300&govStill=16,5", ""),
      { walk: null, calm: { ms: 1, frames: 120 }, still: { ms: 16, frames: 5 } },
    );
    assert.deepEqual(
      governorReplayFromHash("#govWalk=65,16&govCalm=invalid", ""),
      { walk: { ms: 65, frames: 16 }, still: null },
    );
  });
});

describe("formatLoadStage", () => {
  // Formats every flagship load-stage label, settling-gi frame progress counter, and unknown stage fallback.
  it("formats flagship load stage labels settling progress and fallback values", () => {
    assert.equal(Object.keys(LOAD_STAGE_LABELS).length, 6);
    assert.equal(formatLoadStage("downloading"), "Downloading engine…");
    assert.equal(formatLoadStage("building"), "Building room…");
    assert.equal(formatLoadStage("compiling"), "Compiling shaders…");
    assert.equal(formatLoadStage("first-frame"), "First frame…");
    assert.equal(formatLoadStage("settling-gi"), "Settling GI…");
    assert.equal(formatLoadStage("settling-gi", { completed: 4, total: 16 }), "Settling GI (4/16)…");
    assert.equal(formatLoadStage("ready"), "Ready");
    assert.equal(formatLoadStage("custom-stage"), "custom-stage");
    assert.equal(formatLoadStage(""), "");
  });
});

describe("motionReplayFromHash", () => {
  // Returns null when motionFrames is missing, empty, non-positive, or non-numeric.
  it("returns null when motionFrames is absent or invalid", () => {
    assert.equal(motionReplayFromHash("", ""), null);
    assert.equal(motionReplayFromHash("#preset=noon", ""), null);
    assert.equal(motionReplayFromHash("#motionFrames=0", ""), null);
    assert.equal(motionReplayFromHash("#motionFrames=-3", ""), null);
    assert.equal(motionReplayFromHash("#motionFrames=abc", ""), null);
  });

  // Merges query and hash parameters with hash taking precedence and defaults unspecified axes.
  it("parses motion frames walk axes yaw and dt with hash precedence", () => {
    assert.deepEqual(
      motionReplayFromHash(
        "#motionFrames=4&motionFwd=0.5&motionStr=0.8&motionDt=0.025",
        "?motionFrames=2&motionYaw=6",
      ),
      { frames: 4, fwd: 0.5, str: 0.8, yawDeg: 6, dt: 0.025 },
    );
    const defaults = motionReplayFromHash("#motionFrames=2");
    assert.equal(defaults.frames, 2);
    assert.equal(defaults.fwd, 0);
    assert.equal(defaults.str, 0);
    assert.equal(defaults.yawDeg, 0);
    assert.ok(Math.abs(defaults.dt - 1 / 60) < 1e-9);
  });

  // Clamps out-of-range frames, walk axes, yaw degrees, and timestep to safe limits.
  it("clamps extreme motion replay parameters to safe bounds", () => {
    assert.deepEqual(
      motionReplayFromHash("#motionFrames=99&motionFwd=5&motionStr=-4&motionYaw=120&motionDt=1"),
      { frames: 30, fwd: 1, str: -1, yawDeg: 30, dt: 0.05 },
    );
    assert.deepEqual(
      motionReplayFromHash("#motionFrames=3&motionYaw=-90&motionDt=0.0001"),
      { frames: 3, fwd: 0, str: 0, yawDeg: -30, dt: 0.005 },
    );
  });

  // Falls back to defaults when optional axis values are non-numeric or empty.
  it("falls back to safe defaults for non-numeric optional fields", () => {
    const parsed = motionReplayFromHash("#motionFrames=3&motionFwd=bad&motionStr=&motionYaw=NaN&motionDt=inf");
    assert.equal(parsed.frames, 3);
    assert.equal(parsed.fwd, 0);
    assert.equal(parsed.str, 0);
    assert.equal(parsed.yawDeg, 0);
    assert.ok(Math.abs(parsed.dt - 1 / 60) < 1e-9);
  });
});

describe("lived-in wear state and labels", () => {
  // Formats lived-in Age and Use slider values into readable HUD labels across bounds and invalid inputs.
  it("formats wear age and use labels across bounds and defaults", () => {
    assert.equal(formatWearAgeLabel(0), "New");
    assert.equal(formatWearAgeLabel(1), "1 yr");
    assert.equal(formatWearAgeLabel(40), "40 yrs");
    assert.equal(formatWearAgeLabel(150), "100 yrs");
    assert.equal(formatWearAgeLabel(-5), "New");
    assert.equal(formatWearAgeLabel(NaN), "40 yrs");

    assert.equal(formatWearUseLabel(0), "Shut up (0.00)");
    assert.equal(formatWearUseLabel(0.1), "Shut up (0.10)");
    assert.equal(formatWearUseLabel(0.5), "Lived in (0.50)");
    assert.equal(formatWearUseLabel(1), "Family home (1.00)");
    assert.equal(formatWearUseLabel(2), "Family home (1.00)");
    assert.equal(formatWearUseLabel(NaN), "Lived in (0.50)");
  });

  // Round-trips non-default age and use query/hash parameters and clamps invalid inputs.
  it("parses and serializes age and use hash parameters", () => {
    const s = stateFromHash("#preset=golden&age=100&use=0.10");
    assert.equal(s.age, 100);
    assert.equal(s.use, 0.1);
    const h = hashFromState(s);
    assert.match(h, /age=100/);
    assert.match(h, /use=0\.10/);
    const spotless = stateFromHash("#age=0&use=0");
    assert.equal(spotless.age, 0);
    assert.equal(spotless.use, 0);
  });
});
