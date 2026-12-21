// surface-controller.js — Shared demo controller for progressive CC0 `.sbtex`
// streaming, Legacy 64px vs Scanned CC0 toggling, and `#r-surfaces` DOM status.

import { formatSurfaceReadout, streamSceneMaterials } from "./texture-assets.js";

/** Returns `true` when two parsed surface option objects differ. */
export function surfaceOptionsChanged(a, b) {
  return a.textures !== b.textures || a.maxMip !== b.maxMip || a.slowTex !== b.slowTex;
}

/**
 * Coordinates progressive scanned/procedural surface streaming and
 * Scanned CC0 ↔ Legacy 64px switching for a 3D demo page.
 */
export function createSurfaceController({
  doc,
  exec,
  getView,
  initialOptions,
  assetsBaseUrl,
  wasmUrl,
  onSyncUi = null,
  onRedraw,
  onImmediateRedraw = null,
  streamImpl = streamSceneMaterials,
}) {
  let opts = { ...initialOptions };
  let streamer = null;

  function setStatus(text, { ready, tier, format } = {}) {
    const el = doc.getElementById("r-surfaces");
    if (el) el.textContent = text;
    if (ready !== undefined) doc.body.dataset.surfacesReady = ready;
    if (tier !== undefined) doc.body.dataset.surfaceTier = String(tier);
    if (format !== undefined) doc.body.dataset.surfaceFormat = format;
  }

  function cancel() {
    streamer?.cancel();
    streamer = null;
  }

  function start() {
    cancel();
    const view = getView();
    if (opts.textures === "legacy") {
      view.setSurfaceDetail(false);
      setStatus(formatSurfaceReadout(null, "legacy"), {
        ready: "done",
        tier: 64,
        format: "legacy",
      });
      return null;
    }
    view.setSurfaceDetail(true);
    const bindings = view.textureBindings();
    if (!bindings.length) {
      setStatus("Procedural 64px", { ready: "done", tier: 64, format: "procedural" });
      return null;
    }
    setStatus(formatSurfaceReadout(null, "scanned"), {
      ready: "loading",
      tier: 64,
      format: "streaming",
    });
    streamer = streamImpl(exec, bindings, {
      assetsBaseUrl,
      wasmUrl,
      maxMip: opts.maxMip,
      throttleKbps: opts.slowTex,
      onUpgrade: (status) => {
        setStatus(formatSurfaceReadout(status, "scanned"), {
          ready: status.done || status.scannedDone ? "done" : "loading",
          tier: status.maxTier || 64,
          format: status.fileFormat || status.formatLabel || "bc3",
        });
        onRedraw();
      },
    });
    return streamer;
  }

  async function applyMode(optsOrMode) {
    opts =
      typeof optsOrMode === "string"
        ? { textures: optsOrMode, maxMip: 1024, slowTex: 0 }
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
    setOptions: (next) => { opts = { ...next }; },
    isDetailEnabled: () => opts.textures !== "legacy",
    cancel,
    start,
    applyMode,
  };
}
