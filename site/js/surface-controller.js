// surface-controller.js — Shared demo controller for progressive CC0 `.sbtex`
// streaming, demand-driven 2K residency streaming, Legacy 64px vs Scanned CC0
// toggling, and `#r-surfaces` DOM status.

import {
  DEFAULT_DESKTOP_BUDGET_BYTES,
  createTextureResidency,
  formatSurfaceReadout,
  residencyOptionsFromHash,
  streamSceneMaterials,
} from "./texture-assets.js";

/** Returns `true` when two parsed surface option objects differ. */
export function surfaceOptionsChanged(a, b) {
  return a.textures !== b.textures || a.maxMip !== b.maxMip || a.slowTex !== b.slowTex;
}

function writeSurfaceDomStatus(doc, text, { ready, tier, format, settled, done, bytes } = {}) {
  const el = doc.getElementById("r-surfaces");
  if (el) el.textContent = text;
  if (ready !== undefined) doc.body.dataset.surfacesReady = ready;
  if (tier !== undefined) doc.body.dataset.surfaceTier = String(tier);
  if (format !== undefined) doc.body.dataset.surfaceFormat = format;
  if (settled !== undefined) doc.body.dataset.surfacesSettled = settled ? "1" : "0";
  if (done !== undefined) doc.body.dataset.surfacesDone = done ? "1" : "0";
  if (bytes !== undefined) doc.body.dataset.surfaceBytes = String(Math.max(0, Math.round(bytes)));
}

function applyResidencyDomStatus(doc, status) {
  writeSurfaceDomStatus(doc, formatSurfaceReadout(status, "scanned"), {
    ready: status.settled || status.done || status.scannedDone ? "done" : "loading",
    tier: status.maxTier || 64,
    format: status.fileFormat || status.formatLabel || "bc3",
    settled: Boolean(status.settled),
    done: Boolean(status.done),
    bytes: status.residentBytes ?? 0,
  });
}

function startResidencyStreamer(cfg, view, bindings, opts) {
  const resOpts = residencyOptionsFromHash(cfg.loc?.hash ?? "", cfg.loc?.search ?? "");
  const residency = cfg.residencyImpl(cfg.exec, bindings, {
    assetsBaseUrl: cfg.assetsBaseUrl,
    wasmUrl: cfg.wasmUrl,
    maxMip: opts.maxMip,
    throttleKbps: opts.slowTex,
    budgetBytes: resOpts.budgetBytes,
    decodeFallback: resOpts.decodeFallback,
    onUpgrade: (status) => {
      applyResidencyDomStatus(cfg.doc, status);
      cfg.onRedraw();
    },
  });
  let customBudget = false;
  if (typeof view.setTextureBudget === "function") {
    const b = residency.recommendedBudget();
    view.setTextureBudget(b.bytes, b.bytesPerTexelX4);
    customBudget = b.bytes !== DEFAULT_DESKTOP_BUDGET_BYTES || b.bytesPerTexelX4 !== 4;
  }
  const initialNeeds = customBudget ? null : view.textureNeeds();
  const st = residency.start(initialNeeds);
  if (customBudget) cfg.onRedraw();
  if (st.settled) applyResidencyDomStatus(cfg.doc, st);
  return residency;
}

function startLegacyStreamer(cfg, bindings, opts) {
  return cfg.streamImpl(cfg.exec, bindings, {
    assetsBaseUrl: cfg.assetsBaseUrl,
    wasmUrl: cfg.wasmUrl,
    maxMip: opts.maxMip,
    throttleKbps: opts.slowTex,
    onUpgrade: (status) => {
      const done = Boolean(status.done || status.scannedDone);
      writeSurfaceDomStatus(cfg.doc, formatSurfaceReadout(status, "scanned"), {
        ready: done ? "done" : "loading",
        tier: status.maxTier || 64,
        format: status.fileFormat || status.formatLabel || "bc3",
        settled: done,
        bytes: status.residentBytes ?? 0,
      });
      cfg.onRedraw();
    },
  });
}

/**
 * Coordinates progressive scanned/procedural surface streaming and
 * Scanned CC0 ↔ Legacy 64px switching for a 3D demo page.
 *
 * When the active view exposes `textureNeeds()` (Rust residency planner),
 * uses `createTextureResidency` so `.hi.sbtex` containers stream strictly on
 * screen-space demand inside the GPU memory budget and sets
 * `data-surfaces-settled` and `data-surface-bytes` on `document.body`.
 */
export function createSurfaceController({
  doc,
  exec,
  getView,
  initialOptions,
  assetsBaseUrl,
  wasmUrl,
  loc = globalThis.location,
  onSyncUi = null,
  onRedraw,
  onImmediateRedraw = null,
  streamImpl = streamSceneMaterials,
  residencyImpl = createTextureResidency,
}) {
  const cfg = {
    doc,
    exec,
    assetsBaseUrl,
    wasmUrl,
    loc,
    onRedraw,
    streamImpl,
    residencyImpl,
  };
  let opts = { ...initialOptions };
  let streamer = null;
  let residency = null;

  function cancel() {
    streamer?.cancel();
    streamer = null;
    residency?.cancel();
    residency = null;
  }

  function start() {
    cancel();
    const view = getView();
    if (opts.textures === "legacy") {
      view.setSurfaceDetail(false);
      writeSurfaceDomStatus(doc, formatSurfaceReadout(null, "legacy"), {
        ready: "done",
        tier: 64,
        format: "legacy",
        settled: true,
        bytes: 0,
      });
      return null;
    }
    view.setSurfaceDetail(true);
    const bindings = view.textureBindings();
    if (!bindings.length) {
      writeSurfaceDomStatus(doc, "Procedural 64px", {
        ready: "done",
        tier: 64,
        format: "procedural",
        settled: true,
        bytes: 0,
      });
      return null;
    }
    writeSurfaceDomStatus(doc, formatSurfaceReadout(null, "scanned"), {
      ready: "loading",
      tier: 64,
      format: "streaming",
      settled: false,
      done: false,
      bytes: 0,
    });

    if (typeof view.textureNeeds === "function" && typeof residencyImpl === "function") {
      residency = startResidencyStreamer(cfg, view, bindings, opts);
      return residency;
    }
    streamer = startLegacyStreamer(cfg, bindings, opts);
    return streamer;
  }

  function onFrame(needs) {
    if (!residency || opts.textures === "legacy") return;
    const st = residency.updateNeeds(needs);
    if (st && doc?.body?.dataset) {
      doc.body.dataset.surfacesSettled = st.settled ? "1" : "0";
      doc.body.dataset.surfaceBytes = String(Math.max(0, Math.round(st.residentBytes ?? 0)));
    }
  }

  async function applyMode(optsOrMode) {
    opts =
      typeof optsOrMode === "string"
        ? { textures: optsOrMode, maxMip: 2048, slowTex: 0 }
        : { ...optsOrMode };
    cancel();
    const view = getView();
    const textures = await view.textures();
    for (const t of textures) {
      exec.uploadTexture(t.id, t.width, t.height, t.pixels, t.srgb);
    }
    view.setSurfaceDetail(opts.textures !== "legacy");
    onSyncUi?.(opts);
    await (onImmediateRedraw ?? onRedraw)();
    start();
  }

  return {
    getOptions: () => opts,
    setOptions: (next) => {
      opts = { ...next };
    },
    isDetailEnabled: () => opts.textures !== "legacy",
    getResidency: () => residency,
    onFrame,
    cancel,
    start,
    applyMode,
  };
}
