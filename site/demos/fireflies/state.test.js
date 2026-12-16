import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  FIELD_SIZE,
  NIGHT_MODES,
  SCENES,
  STEP_DT,
  buildEvalArgs,
  buildLiveInitArgs,
  buildLiveStepArgs,
  clampNum,
  effectiveRadius,
  formatHash,
  nightModeFor,
  parseHash,
  stateForScene,
} from "./state.js";

describe("firefliesState", () => {
  // Clamps finite numbers into bounds and falls back on missing or non-finite values.
  it("clamps finite numbers and rejects invalid inputs", () => {
    assert.equal(clampNum("12", 6, 90, 20), 12);
    assert.equal(clampNum("120", 6, 90, 20), 90);
    assert.equal(clampNum("-5", 6, 90, 20), 6);
    assert.equal(clampNum("", 6, 90, 20), 20);
    assert.equal(clampNum(null, 6, 90, 20), 20);
    assert.equal(clampNum("NaN", 6, 90, 20), 20);
  });

  // Converts slider radius >= 88 to all-to-all zero sentinel while preserving finite radii.
  it("maps slider radius to wasm visibility radius", () => {
    assert.equal(effectiveRadius(90), 0.0);
    assert.equal(effectiveRadius(88), 0.0);
    assert.equal(effectiveRadius(12), 12);
  });

  // Parses scene presets, boolean flags, frozen t parameter, and falls back to dusk for unknown scenes.
  it("parses url hashes with presets clamping and play flag defaults", () => {
    const dusk = parseHash("");
    assert.equal(dusk.scene, "dusk");
    assert.equal(dusk.play, true);
    assert.equal(dusk.count, SCENES.dusk.count);

    const waves = parseHash("#scene=waves&t=30&occluder=1&radius=2");
    assert.equal(waves.scene, "waves");
    assert.equal(waves.play, false);
    assert.equal(waves.occluder, true);
    assert.equal(waves.radius, 6);

    const unknown = parseHash("#scene=nope&torch=true&play=1&t=15");
    assert.equal(unknown.scene, "dusk");
    assert.equal(unknown.torch, true);
    assert.equal(unknown.play, true);
  });

  // Round-trips live and frozen states cleanly through formatHash and parseHash.
  it("formats and round-trips state through url hash", () => {
    const frozen = {
      ...stateForScene("torch"),
      occluder: true,
      play: false,
      t: 36.6,
    };
    const hash = formatHash(frozen);
    assert.ok(hash.includes("scene=torch"));
    assert.ok(hash.includes("torch=1"));
    assert.ok(hash.includes("occluder=1"));
    assert.ok(hash.includes("play=0"));

    const parsed = parseHash(hash);
    assert.equal(parsed.scene, "torch");
    assert.equal(parsed.torch, true);
    assert.equal(parsed.occluder, true);
    assert.equal(parsed.play, false);
    assert.equal(parsed.t, 36.6);
  });

  // Builds WASM eval, live-init, and live-step argument payloads from demo state.
  it("builds consistent wasm bridge payloads for eval init and step", () => {
    const st = stateForScene("waves");
    const evalArgs = buildEvalArgs(st);
    assert.equal(evalArgs.n, SCENES.waves.count);
    assert.equal(evalArgs.fieldSize, FIELD_SIZE);
    assert.equal(evalArgs.visibilityRadius, 9);
    assert.equal(evalArgs.dt, STEP_DT);

    const initArgs = buildLiveInitArgs(stateForScene("dusk"));
    assert.equal(initArgs.visibilityRadius, 0.0);
    assert.equal(initArgs.torchEnabled, false);

    const stepArgs = buildLiveStepArgs(stateForScene("torch"), 4);
    assert.equal(stepArgs.torchEnabled, true);
    assert.equal(stepArgs.steps, 4);
    assert.equal(stepArgs.dt, STEP_DT);
  });

  // Resolves valid night phase keys and round-trips eye-level and moon-phase flags in URL hashes.
  it("resolves night modes and round-trips eye level and moon phase hash params", () => {
    assert.equal(nightModeFor("new"), "new");
    assert.equal(nightModeFor("quarter"), "quarter");
    assert.equal(nightModeFor("invalid"), "full");
    assert.ok(NIGHT_MODES.full.jd > 2460000);

    const st = { ...stateForScene("wall"), eyeLevel: true, night: "new", play: false, t: 30 };
    const hash = formatHash(st);
    assert.ok(hash.includes("eye=1"));
    assert.ok(hash.includes("night=new"));
    const parsed = parseHash(hash);
    assert.equal(parsed.eyeLevel, true);
    assert.equal(parsed.night, "new");
  });
});
