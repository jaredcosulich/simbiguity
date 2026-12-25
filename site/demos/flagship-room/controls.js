// controls.js — DOM button sync, readout updates, pointer drag look and
// keyboard walk wiring for the Flagship Period Room demo.

import { formatGiBackendLabel, formatGiPerPassSummary, formatGiStageTooltip } from "../../js/wgpu-gi-demo.js";
import { formatLoadStage, formatReadouts, formatWearAgeLabel, formatWearUseLabel, indirectLightLabel, WALK_KEYS } from "./state.js";

/** Pointer look sensitivity in radians per CSS pixel dragged. */
export const LOOK_RAD_PER_PX = 0.005;

/** Updates `aria-pressed` across preset, showcase mode and seed buttons. */
export function syncButtons(doc, state, exec = null, readouts = null) {
  for (const btn of doc.querySelectorAll("button[data-preset]")) {
    btn.setAttribute("aria-pressed", String(btn.dataset.preset === state.preset));
  }
  for (const btn of doc.querySelectorAll("button[data-mode]")) {
    btn.setAttribute("aria-pressed", String(btn.dataset.mode === state.mode));
  }
  for (const btn of doc.querySelectorAll("button[data-seed]")) {
    btn.setAttribute("aria-pressed", String(Number(btn.dataset.seed) === state.seed));
  }
  for (const btn of doc.querySelectorAll("button[data-indirect]")) {
    const want = btn.dataset.indirect === "baked";
    btn.setAttribute("aria-pressed", String(Boolean(state.baked) === want));
  }
  const activeTex = state.textures === "legacy" ? "legacy" : "scanned";
  for (const btn of doc.querySelectorAll("button[data-textures]")) {
    btn.setAttribute("aria-pressed", String(btn.dataset.textures === activeTex));
  }
  const lampOnlyBtn = doc.getElementById("lamp-only-toggle");
  lampOnlyBtn?.setAttribute("aria-pressed", String(Boolean(state.lampOnly)));
  const airBtn = doc.getElementById("air-toggle");
  airBtn?.setAttribute("aria-pressed", String(state.air !== false));
  const dimmer = doc.getElementById("lamp-dimmer");
  const dimmerVal = doc.getElementById("lamp-dimmer-val");
  if (dimmer) dimmer.value = String(Math.round((state.lamp ?? 1) * 100));
  if (dimmerVal) dimmerVal.textContent = `${Math.round((state.lamp ?? 1) * 100)}%`;
  const carry = doc.getElementById("carry-box");
  const carryVal = doc.getElementById("carry-box-val");
  const carryPct = Math.round((state.carry ?? 0) * 100);
  if (carry) carry.value = String(carryPct);
  if (carryVal) {
    carryVal.textContent = carryPct <= 5 ? "Desk" : carryPct >= 95 ? "Bookcase" : `${carryPct}%`;
  }
  const wearAge = doc.getElementById("wear-age");
  const wearAgeVal = doc.getElementById("wear-age-val");
  const ageYrs = Math.max(0, Math.min(100, Math.round(state.age ?? 40)));
  if (wearAge) wearAge.value = String(ageYrs);
  if (wearAgeVal) wearAgeVal.textContent = formatWearAgeLabel(ageYrs);
  const wearUse = doc.getElementById("wear-use");
  const wearUseVal = doc.getElementById("wear-use-val");
  const useLevel = Math.max(0, Math.min(1, Number(state.use ?? 0.5)));
  if (wearUse) wearUse.value = String(Math.round(useLevel * 100));
  if (wearUseVal) wearUseVal.textContent = formatWearUseLabel(useLevel);
  syncIndirectReadout(doc, state, exec, readouts);
}

/** Updates the Indirect lighting HUD readout with live GI GPU milliseconds and per-pass breakdown. */
export function syncIndirectReadout(doc, state, exec = null, readouts = null) {
  const indReadout = doc?.getElementById?.("r-indirect");
  const rawPassReadout = doc?.getElementById?.("r-gi-passes");
  const passReadout = rawPassReadout && rawPassReadout !== indReadout ? rawPassReadout : null;
  if (!indReadout) return;
  if (state?.baked || readouts?.useProbeGi) {
    indReadout.textContent = indirectLightLabel(state, exec, readouts);
    if ("title" in indReadout) indReadout.title = "";
    if (passReadout) passReadout.textContent = "–";
    return;
  }
  if (exec?.isRtGiFrameActive?.()) {
    indReadout.textContent = formatGiBackendLabel(exec);
    const stages = exec.lastGiStageMs?.();
    if ("title" in indReadout) {
      indReadout.title = formatGiStageTooltip(stages);
    }
    if (passReadout) {
      passReadout.textContent = formatGiPerPassSummary(stages);
    }
    if (doc?.body?.dataset && stages) {
      if (typeof stages.totalMs === "number" && Number.isFinite(stages.totalMs)) {
        doc.body.dataset.giGpuMs = stages.totalMs.toFixed(2);
      }
      if (stages.perPassMs) {
        doc.body.dataset.giPerPassMs = JSON.stringify(stages.perPassMs);
      }
    }
    return;
  }
  indReadout.textContent = indirectLightLabel(state, exec, readouts);
  if ("title" in indReadout) indReadout.title = "";
  if (passReadout) passReadout.textContent = "–";
}

/** Updates the load-stage status line (`#load-status`) and `body.dataset.loadStage`. */
export function setLoadStage(doc, stage, detail = null) {
  const text = formatLoadStage(stage, detail);
  const textEl = doc?.getElementById?.("load-status-text");
  const rowEl = doc?.getElementById?.("load-status");
  if (textEl) textEl.textContent = text;
  else if (rowEl) rowEl.textContent = text;
  if (rowEl?.dataset) rowEl.dataset.stage = stage;
  if (doc?.body?.dataset) doc.body.dataset.loadStage = stage;
  return text;
}

/** Writes the live WebGPU uncaptured-error count to `#r-gpu-errors` and `body.dataset.gpuErrors`. */
export function syncGpuErrorsReadout(doc, count = 0) {
  const n = Math.max(0, Math.round(Number(count) || 0));
  const el = doc?.getElementById?.("r-gpu-errors");
  if (el) el.textContent = String(n);
  if (doc?.body?.dataset) doc.body.dataset.gpuErrors = String(n);
  return n;
}

/** Updates the `#r-caustics` HUD line and records caustic rebuild telemetry on `body.dataset`. */
export function syncCausticsReadout(doc, exec, _view = null, state = null) {
  const el = doc?.getElementById?.("r-caustics");
  const isWebGpu = exec?.backend === "webgpu";
  const stats = exec?.causticStats?.() ?? null;
  const presetHasSun = !state || state.mode !== "room"
    ? false
    : (state.preset === "noon" || state.preset === "golden" || state.preset === "moonlight");
  const active = Boolean(stats?.active || presetHasSun);
  const res = stats?.resolution || (isWebGpu ? 512 : 256);
  const rebuildMs = typeof stats?.lastRebuildGpuMs === "number" && Number.isFinite(stats.lastRebuildGpuMs)
    ? stats.lastRebuildGpuMs
    : -1;
  if (doc?.body?.dataset && stats) {
    doc.body.dataset.causticRebuilds = String(stats.rebuildCount ?? 0);
    if (rebuildMs >= 0) doc.body.dataset.causticRebuildMs = rebuildMs.toFixed(2);
  }
  if (!el) return;
  if (!active) {
    el.textContent = "Caustics: off";
  } else if (isWebGpu) {
    el.textContent = rebuildMs >= 0
      ? `Caustics: live · WebGPU ${res}² · rebuilt ${rebuildMs.toFixed(1)} ms`
      : `Caustics: live · WebGPU ${res}²`;
  } else {
    el.textContent = `Caustics: CPU (WebGL2) · ${res}²`;
  }
}

/** Writes formatted readout values into the side-panel `<dd>` elements. */
export function writeReadouts(doc, readouts, frameMs = 0) {
  const texts = formatReadouts(readouts, frameMs);
  for (const [id, text] of Object.entries(texts)) {
    const el = doc.getElementById(id);
    if (el) el.textContent = text;
  }
  if (doc?.body?.dataset) {
    doc.body.dataset.qualityRung = readouts?.qualityRung ?? "full";
    doc.body.dataset.useProbeGi = String(Boolean(readouts?.useProbeGi));
    if (frameMs > 0) doc.body.dataset.frameMs = frameMs.toFixed(2);
  }
}

/** Wires preset, mode, seed, baked-light, dimmer, carry, lived-in wear, breeze, photo and reset controls. */
export function bindFlagshipControls(
  doc,
  {
    onRebuild,
    onToggleBreeze,
    onToggleAir,
    onToggleSound,
    onTogglePhoto,
    onReset,
    onSetBaked,
    onSetTextures,
    onToggleLampOnly,
    onLampDimmer,
    onCarryBox,
    onLivedIn,
  },
) {
  for (const btn of doc.querySelectorAll("button[data-preset]")) {
    btn.addEventListener("click", () => {
      onRebuild({ preset: btn.dataset.preset, mode: "room" });
    });
  }
  for (const btn of doc.querySelectorAll("button[data-mode]")) {
    btn.addEventListener("click", () => {
      onRebuild({ mode: btn.dataset.mode });
    });
  }
  for (const btn of doc.querySelectorAll("button[data-seed]")) {
    btn.addEventListener("click", () => {
      onRebuild({ seed: Number(btn.dataset.seed) });
    });
  }
  for (const btn of doc.querySelectorAll("button[data-indirect]")) {
    btn.addEventListener("click", () => {
      onSetBaked?.(btn.dataset.indirect === "baked");
    });
  }
  for (const btn of doc.querySelectorAll("button[data-textures]")) {
    btn.addEventListener("click", () => {
      onSetTextures?.(btn.dataset.textures === "legacy" ? "legacy" : "scanned");
    });
  }
  doc.getElementById("lamp-only-toggle")?.addEventListener("click", () => {
    onToggleLampOnly?.();
  });
  const dimmer = doc.getElementById("lamp-dimmer");
  dimmer?.addEventListener("input", () => {
    onLampDimmer?.(Number(dimmer.value) / 100);
  });
  const carry = doc.getElementById("carry-box");
  carry?.addEventListener("input", () => {
    onCarryBox?.(Number(carry.value) / 100);
  });
  const soundBtn = doc.getElementById("sound-toggle");
  soundBtn?.addEventListener("click", () => {
    void Promise.resolve(onToggleSound?.()).then((active) => {
      if (typeof active === "boolean") {
        soundBtn.setAttribute("aria-pressed", String(active));
      }
    });
  });
  const wearAge = doc.getElementById("wear-age");
  const wearUse = doc.getElementById("wear-use");
  const emitLivedIn = () => {
    const age = wearAge ? Number(wearAge.value) : 40;
    const use = wearUse ? Number(wearUse.value) / 100 : 0.5;
    onLivedIn?.(age, use);
  };
  wearAge?.addEventListener("input", emitLivedIn);
  wearUse?.addEventListener("input", emitLivedIn);
  const breezeBtn = doc.getElementById("breeze-toggle");
  breezeBtn?.addEventListener("click", () => {
    const active = onToggleBreeze();
    breezeBtn.setAttribute("aria-pressed", String(Boolean(active)));
  });
  const airBtn = doc.getElementById("air-toggle");
  airBtn?.addEventListener("click", () => {
    const active = onToggleAir?.();
    if (typeof active === "boolean") airBtn.setAttribute("aria-pressed", String(active));
  });
  const photoBtn = doc.getElementById("photo-toggle");
  photoBtn?.addEventListener("click", () => {
    onTogglePhoto?.();
  });
  doc.getElementById("reset")?.addEventListener("click", () => {
    onReset();
  });
}

/** Wires pointer-drag first-person look on the demo canvas. */
export function bindPointerLook(canvas, onLook, onPointerDown = null, onInput = null) {
  let dragging = false;
  let prevX = 0;
  let prevY = 0;
  canvas.addEventListener("pointerdown", (e) => {
    if (e.pointerType === "touch") return;
    onInput?.(e);
    onPointerDown?.(e);
    dragging = true;
    prevX = e.clientX;
    prevY = e.clientY;
    canvas.setPointerCapture?.(e.pointerId);
  });
  canvas.addEventListener("pointermove", (e) => {
    if (!dragging || e.pointerType === "touch") return;
    onInput?.(e);
    const dx = e.clientX - prevX;
    const dy = e.clientY - prevY;
    prevX = e.clientX;
    prevY = e.clientY;
    onLook(-dx * LOOK_RAD_PER_PX, -dy * LOOK_RAD_PER_PX);
  });
  const endDrag = (e) => {
    if (e?.pointerType === "touch") return;
    dragging = false;
  };
  canvas.addEventListener("pointerup", endDrag);
  canvas.addEventListener("pointercancel", endDrag);
}

/** Tracks WASD / arrow walk keys on `win` and calls `onStartWalk` on the first key down. */
export function bindWalkKeys(win, keys, onStartWalk, onInput = null) {
  win.addEventListener("keydown", (e) => {
    if (WALK_KEYS.has(e.code)) {
      onInput?.(e);
      const wasEmpty = keys.size === 0;
      keys.add(e.code);
      if (wasEmpty) onStartWalk();
    }
  });
  win.addEventListener("keyup", (e) => {
    keys.delete(e.code);
  });
}

/**
 * Resolves `img[data-ref]` reference images relative to `baseUrl` and wires the
 * `#compare-toggle` button to toggle the `show-compare` layout class on `doc.body`.
 */
export function initComparePanel(doc, baseUrl, initialOpen, onToggle) {
  for (const img of doc.querySelectorAll("img[data-ref]")) {
    img.src = new URL(img.dataset.ref, baseUrl).href;
  }
  let open = Boolean(initialOpen);
  const compareBtn = doc.getElementById("compare-toggle");
  const sync = () => {
    doc.body?.classList?.toggle("show-compare", open);
    compareBtn?.setAttribute("aria-pressed", String(open));
  };
  sync();
  compareBtn?.addEventListener("click", () => {
    open = !open;
    sync();
    onToggle?.(open);
  });
  return {
    isOpen: () => open,
    setOpen(next) {
      open = Boolean(next);
      sync();
    },
  };
}
