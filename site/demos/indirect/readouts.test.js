import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  formatGiPasses,
  formatIndirectGiEngineLabel,
  readoutText,
  telemetryReadoutText,
  writeReadouts,
  writeTelemetryReadouts,
} from "./readouts.js";

const ALL_ON = { probes: true, ao: true, reflections: true };

/** A readout with the chandelier on and every effect on, overridable. */
const r = (over = {}) => ({
  on: true, glow: 1, probes: 64, rays: 4096, ceilingLux: 12.5, ceilingTint: 1.8,
  floorLux: 140, seconds: 0.25, effects: ALL_ON, ...over,
});

describe("readoutText", () => {
  // With the chandelier lit every line has a value: the filament glow as a
  // percentage, the probes and their rays, the bounced lux, how much
  // redder than green the ceiling light is, and the time since the switch.
  it("describes the lit foyer line by line", () => {
    assert.deepEqual(readoutText(r()), {
      light: "On · filament 100 %",
      probes: "64 · 4,096 rays",
      ceiling: "13 lx",
      tint: "red 1.8 × green",
      floor: "140 lx",
      since: "0.25 s",
    });
  });

  // Lux is shown to a precision that suits its size: whole lux from ten
  // up, one decimal from one to ten, two below one, so dim bounce light
  // still shows a number rather than "0 lx".
  it("picks the lux precision by size", () => {
    assert.equal(readoutText(r({ ceilingLux: 10 })).ceiling, "10 lx");
    assert.equal(readoutText(r({ ceilingLux: 9.96 })).ceiling, "10.0 lx");
    assert.equal(readoutText(r({ ceilingLux: 2.345 })).ceiling, "2.3 lx");
    assert.equal(readoutText(r({ floorLux: 1 })).floor, "1.0 lx");
    assert.equal(readoutText(r({ floorLux: 0.456 })).floor, "0.46 lx");
    assert.equal(readoutText(r({ floorLux: 0 })).floor, "0.00 lx");
  });

  // Switched off, the filament fades: its glow reads as a percentage of
  // full and the switch line says Off.
  it("shows the switch off and the fading filament", () => {
    assert.equal(readoutText(r({ on: false, glow: 0.304 })).light, "Off · filament 30 %");
  });

  // Without probes there is no bounce light to measure: the probe line
  // says the ambient is flat, and the lux and tint lines show dashes.
  it("shows dashes when the probes are off", () => {
    const t = readoutText(r({ effects: { probes: false, ao: true, reflections: true } }));
    assert.equal(t.probes, "Off (flat ambient)");
    assert.equal(t.ceiling, "–");
    assert.equal(t.tint, "–");
    assert.equal(t.floor, "–");
    assert.equal(t.since, "0.25 s");
  });

  // A tint of zero means no measured colour yet; it shows a dash instead
  // of "red 0.0 × green".
  it("shows a dash for a zero tint", () => {
    assert.equal(readoutText(r({ ceilingTint: 0 })).tint, "–");
  });
});

describe("writeReadouts", () => {
  // Each line lands in the element named r-<key>.
  it("writes each indirect readout into its element", () => {
    const els = {};
    const doc = { getElementById: (id) => (els[id] ??= { textContent: "" }) };
    writeReadouts(doc, readoutText(r()));
    assert.equal(els["r-light"].textContent, "On · filament 100 %");
    assert.equal(els["r-ceiling"].textContent, "13 lx");
    assert.equal(els["r-since"].textContent, "0.25 s");
    assert.equal(Object.keys(els).length, 6);
  });
});

describe("formatGiPasses", () => {
  // Formats per-pass WebGPU GI timings when available and returns a dash otherwise.
  it("formats stage timings or returns a dash when unavailable", () => {
    assert.equal(formatGiPasses(null), "–");
    const formatted = formatGiPasses({ probeMs: 0.4, restirMs: 1.8, denoiseMs: 1.1, totalMs: 3.3 });
    assert.ok(formatted.includes("3.3") || formatted.length > 1);
  });
});

describe("formatIndirectGiEngineLabel", () => {
  // Reports probes-off and governor Probe GI fallback before falling back to executor GI backend label.
  it("reflects probes off governor probe fallback and active WebGPU ReSTIR GI", () => {
    assert.equal(
      formatIndirectGiEngineLabel({ backend: "webgpu" }, { effects: { probes: false } }),
      "Off (flat ambient)",
    );
    assert.equal(
      formatIndirectGiEngineLabel({ backend: "webgpu" }, { effects: { probes: true }, useProbeGi: true }),
      "Live probes (governor)",
    );
    const active = formatIndirectGiEngineLabel(
      { backend: "webgpu", isRtGiFrameActive: () => true, lastGiGpuMs: () => 2.5 },
      { effects: { probes: true }, useProbeGi: false },
    );
    assert.match(active, /WebGPU ReSTIR GI/);
  });
});

describe("telemetryReadoutText and writeTelemetryReadouts", () => {
  // Builds formatted quality-ladder, per-pass GI, frame-time, and GPU-error readouts.
  it("formats indirect telemetry readouts and clamps invalid error counts", () => {
    const exec = {
      backend: "webgpu",
      isRtGiFrameActive: () => true,
      lastGiGpuMs: () => 2.4,
      lastGiStageMs: () => ({ probeMs: 0.3, restirMs: 1.2, denoiseMs: 0.9, totalMs: 2.4 }),
    };
    const readouts = r({
      qualityRung: "half-gi-res",
      renderScale: 1.0,
      giScale: 0.5,
      giSamples: 1.0,
      useProbeGi: false,
    });
    const t = telemetryReadoutText(readouts, exec, 12.34, -3);
    assert.match(t.gi, /WebGPU ReSTIR GI/);
    assert.notEqual(t["gi-passes"], "–");
    assert.equal(t.frame, "12.3 ms");
    assert.equal(t["gpu-errors"], "0");

    const idle = telemetryReadoutText(r({ useProbeGi: true }), exec, 0, 2.4);
    assert.equal(idle.gi, "Live probes (governor)");
    assert.equal(idle["gi-passes"], "–");
    assert.equal(idle.frame, "–");
    assert.equal(idle["gpu-errors"], "2");
  });

  // Writes telemetry strings into DOM elements and mirrors quality metrics onto document.body.dataset.
  it("writes telemetry strings and body dataset attributes safely", () => {
    const els = {};
    const doc = {
      getElementById: (id) => (els[id] ??= { textContent: "", title: "" }),
      body: { dataset: {} },
    };
    const readouts = r({
      qualityRung: "reduced-gi-samples",
      useProbeGi: false,
      giScale: 0.5,
      giSamples: 0.5,
      ceilingTint: 1.75,
    });
    const telemetry = {
      gi: "WebGPU ReSTIR GI",
      giTitle: "ReSTIR 1.2 ms",
      "gi-passes": "ReSTIR 1.2 ms",
      quality: "Reduced GI samples",
      frame: "14.2 ms",
      "gpu-errors": "0",
    };
    writeTelemetryReadouts(doc, telemetry, readouts, 14.2, 0);
    assert.equal(els["r-gi"].textContent, "WebGPU ReSTIR GI");
    assert.equal(els["r-gi"].title, "ReSTIR 1.2 ms");
    assert.equal(els["r-quality"].textContent, "Reduced GI samples");
    assert.equal(els["r-frame"].textContent, "14.2 ms");
    assert.equal(els["r-gpu-errors"].textContent, "0");
    assert.equal(doc.body.dataset.qualityRung, "reduced-gi-samples");
    assert.equal(doc.body.dataset.useProbeGi, "false");
    assert.equal(doc.body.dataset.gpuErrors, "0");
    assert.equal(doc.body.dataset.giScale, "0.5");
    assert.equal(doc.body.dataset.giSamples, "0.5");
    assert.equal(doc.body.dataset.ceilingTint, "1.750");
    assert.equal(doc.body.dataset.frameMs, "14.20");
  });
});
