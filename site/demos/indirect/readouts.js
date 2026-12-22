// readouts.js — the text beside the indirect light picture: the switch, the
// probes' work, how much light has bounced onto the ceiling and floor, plus
// quality-ladder rung and per-pass WebGPU GI telemetry.
// Pure apart from `writeReadouts` / `writeTelemetryReadouts`, so it is tested in Node.

import { formatGiBackendLabel, formatGiStageTooltip } from "../../js/wgpu-gi-demo.js";
import { formatQualityRung } from "../flagship-room/state.js";

export { formatQualityRung };

/** A lux figure to a sensible precision. */
function lux(x) {
  if (x >= 10) return `${x.toFixed(0)} lx`;
  if (x >= 1) return `${x.toFixed(1)} lx`;
  return `${x.toFixed(2)} lx`;
}

/**
 * The readout lines for `r` (from `Indirect.readouts()`). Pure.
 * @param {{ on: boolean, glow: number, probes: number, rays: number, ceilingLux: number,
 *   ceilingTint: number, floorLux: number, seconds: number, effects: Record<string, boolean> }} r
 */
export function readoutText(r) {
  const probesOn = r.effects.probes;
  return {
    light: `${r.on ? "On" : "Off"} · filament ${(r.glow * 100).toFixed(0)} %`,
    probes: probesOn ? `${r.probes} · ${r.rays.toLocaleString("en-GB")} rays` : "Off (flat ambient)",
    ceiling: probesOn ? lux(r.ceilingLux) : "–",
    tint: probesOn && r.ceilingTint > 0 ? `red ${r.ceilingTint.toFixed(1)} × green` : "–",
    floor: probesOn ? lux(r.floorLux) : "–",
    since: `${r.seconds.toFixed(2)} s`,
  };
}

/** Formats per-pass WebGPU ReSTIR GI millisecond timings for `#r-gi-passes`. Pure. */
export function formatGiPasses(stages) {
  const tooltip = formatGiStageTooltip(stages);
  return tooltip || "–";
}

/** Formats the GI engine label for `#r-gi`, reflecting probes-off and governor Probe GI fallback. Pure. */
export function formatIndirectGiEngineLabel(exec, readouts = null) {
  if (readouts?.effects && !readouts.effects.probes) return "Off (flat ambient)";
  if (readouts?.useProbeGi) return "Live probes (governor)";
  return formatGiBackendLabel(exec);
}

/**
 * Formats quality-ladder rung, per-pass GI timings, frame time, and GPU validation error
 * readouts for the Indirect demo side panel. Pure.
 */
export function telemetryReadoutText(readouts, exec = null, frameMs = 0, gpuErrors = 0) {
  const stages = exec?.isRtGiFrameActive?.() && !readouts?.useProbeGi
    ? exec.lastGiStageMs?.() ?? null
    : null;
  const errCount = Math.max(0, Math.round(Number(gpuErrors) || 0));
  return {
    gi: formatIndirectGiEngineLabel(exec, readouts),
    giTitle: formatGiStageTooltip(stages),
    "gi-passes": formatGiPasses(stages),
    quality: formatQualityRung(readouts),
    frame: Number.isFinite(frameMs) && frameMs > 0 ? `${frameMs.toFixed(1)} ms` : "–",
    "gpu-errors": String(errCount),
  };
}

/** Writes each `readoutText` entry into the element `r-<key>` of `doc`. */
export function writeReadouts(doc, text) {
  for (const [key, value] of Object.entries(text)) {
    const el = doc.getElementById(`r-${key}`);
    if (el) el.textContent = value;
  }
}

/** Writes quality-ladder and per-pass GI telemetry into the panel and `doc.body.dataset`. */
export function writeTelemetryReadouts(doc, telemetry, readouts = null, frameMs = 0, gpuErrors = 0) {
  for (const key of ["gi", "gi-passes", "quality", "frame", "gpu-errors"]) {
    const el = doc?.getElementById?.(`r-${key}`);
    if (el && telemetry[key] !== undefined) el.textContent = telemetry[key];
  }
  const giEl = doc?.getElementById?.("r-gi");
  if (giEl && "title" in giEl) giEl.title = telemetry.giTitle ?? "";
  if (doc?.body?.dataset) {
    doc.body.dataset.qualityRung = readouts?.qualityRung ?? "full";
    doc.body.dataset.useProbeGi = String(Boolean(readouts?.useProbeGi));
    doc.body.dataset.gpuErrors = String(Math.max(0, Math.round(Number(gpuErrors) || 0)));
    if (Number.isFinite(readouts?.giScale)) doc.body.dataset.giScale = String(readouts.giScale);
    if (Number.isFinite(readouts?.giSamples)) doc.body.dataset.giSamples = String(readouts.giSamples);
    if (Number.isFinite(readouts?.ceilingTint)) doc.body.dataset.ceilingTint = readouts.ceilingTint.toFixed(3);
    if (Number.isFinite(frameMs) && frameMs > 0) doc.body.dataset.frameMs = frameMs.toFixed(2);
  }
}
