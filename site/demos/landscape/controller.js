// controller.js — View-manager and erosion-loop controller extracted from
// site/demos/landscape/demo.js so demo.js stays a thin DOM bootstrapper.

import {
  combinedHash,
  erodedReadoutText,
  erosionStateFromHash,
  syncErosionControls,
} from "./erosion.js";
import { syncControls } from "./controls.js";
import { createSerializedDrawer } from "./draw-queue.js";
import { KEY_TURN_RAD_PER_SEC } from "./input.js";
import { readoutText, writeReadouts } from "./readouts.js";
import { poseFromHash, stateFromHash } from "./state.js";
import { streamTerrainScannedAtlas } from "../../js/terrain-atlas-stream.js";

/** Yields one macrotask so browser rendering stays responsive during setup. */
export const yieldTask = () => new Promise((r) => setTimeout(r, 0));

/** Chooses grid resolution for a given erosion preset. */
export function presetGridSize(preset) {
  return preset === "storm" ? 96 : 128;
}

/** Chooses initial view mode from URL hash and state (`fly` default for erosion). */
export function initialTerrainViewMode(hash, stateView) {
  const hasView = new URLSearchParams((hash || "").replace(/^#/, "")).has("view");
  return hasView ? stateView : "fly";
}

/** Advances a newly constructed `TerrainWorld` to its hash-requested target in chunks. */
export async function advanceInitialErosion(view, erosion, yieldFn = yieldTask) {
  if (erosion.preset === "storm" && erosion.storm > 0) {
    let remaining = erosion.storm;
    while (remaining > 0) {
      const chunk = Math.min(remaining, 24);
      view.stepStorm(chunk);
      remaining -= chunk;
      if (remaining > 0) await yieldFn();
    }
  } else if (erosion.preset !== "storm" && erosion.years > 0) {
    let remaining = erosion.years;
    while (remaining > 0) {
      const chunk = Math.min(remaining, 200_000);
      view.stepYears(chunk);
      remaining -= chunk;
      if (remaining > 0) await yieldFn();
    }
  }
}

async function ensureBaseView(ctx) {
  if (!ctx.baseView) {
    if (!ctx.LandscapeCtor) ctx.LandscapeCtor = await ctx.loadRenderApi();
    ctx.baseView = new ctx.LandscapeCtor(ctx.state);
    if (typeof ctx.loadRockModels === "function" && typeof ctx.baseView.loadRock === "function") {
      const rocks = await ctx.loadRockModels();
      for (const [slot, bytes] of rocks) {
        if (bytes && bytes.byteLength > 0) ctx.baseView.loadRock(slot, bytes);
      }
      ctx.uploadedOwner = null;
    }
    const pose = poseFromHash(ctx.getHash());
    if (pose && typeof ctx.baseView.setPose === "function") {
      ctx.baseView.setPose(pose.x, pose.z, pose.yaw, pose.pitch);
    }
    await ctx.yieldFn();
  }
  return ctx.baseView;
}

function uploadMeshesFor(ctx, owner) {
  if (ctx.uploadedOwner === owner) return;
  if (owner === "terrain" && ctx.terrainView) {
    for (const m of ctx.terrainView.meshes()) {
      ctx.exec.uploadMesh(m.id, m.vertices, m.indices, m.surface);
    }
  } else if (ctx.baseView) {
    for (const m of ctx.baseView.meshes()) {
      ctx.exec.uploadMesh(m.id, m.vertices, m.indices, m.surface);
    }
    for (const t of ctx.baseView.textures()) {
      ctx.exec.uploadTexture(t.id, t.width, t.height, t.pixels, t.srgb);
    }
  }
  ctx.uploadedOwner = owner;
}

function scheduleAtlasUpgrade(ctx) {
  if (ctx.atlasStreamStarted || !ctx.streamAtlas || !ctx.baseView || ctx.erosion.preset) return;
  ctx.atlasStreamStarted = true;
  void ctx.streamAtlas(ctx.exec, {
    albedoId: 0,
    surfaceId: 1,
    detailId: 2,
    onUpgrade: () => {
      if (!ctx.erosion.preset && ctx.baseView) ctx.drawer.schedule();
    },
  });
}

async function ensureTerrainView(ctx, rebuild = false) {
  if (!ctx.erosion.preset) {
    if (ctx.terrainView) {
      ctx.terrainView.free();
      ctx.terrainView = null;
    }
    await ensureBaseView(ctx);
    uploadMeshesFor(ctx, "base");
    return;
  }
  if (!ctx.terrainView || rebuild || ctx.terrainView.preset !== ctx.erosion.preset) {
    if (ctx.terrainView) ctx.terrainView.free();
    if (!ctx.terrainApi) ctx.terrainApi = await ctx.loadTerrainApi();
    const size = presetGridSize(ctx.erosion.preset);
    ctx.terrainView = ctx.terrainApi.world({
      preset: ctx.erosion.preset,
      seed: ctx.erosion.seed,
      size,
    });
    await ctx.yieldFn();
    ctx.terrainView.setView(initialTerrainViewMode(ctx.getHash(), ctx.state.view));
    await advanceInitialErosion(ctx.terrainView, ctx.erosion, ctx.yieldFn);
    ctx.uploadedOwner = null;
  }
  uploadMeshesFor(ctx, "terrain");
}

function applyState(ctx) {
  if (ctx.erosion.preset && ctx.terrainView) {
    ctx.terrainView.setSky(ctx.state.hour, ctx.state.turbidity);
    ctx.terrainView.setDebugRings(ctx.state.rings);
  } else if (ctx.baseView) {
    ctx.baseView.setSky(ctx.state.hour, ctx.state.turbidity);
    if (ctx.state.rain !== undefined && typeof ctx.baseView.setRain === "function") {
      ctx.baseView.setRain(ctx.state.rain);
    }
    ctx.baseView.setView(ctx.state.view);
    ctx.baseView.setWorld(ctx.state.world);
    ctx.baseView.setDebugRings(ctx.state.rings);
    ctx.baseView.setAirEnabled?.(ctx.state.air !== false);
    const pose = poseFromHash(ctx.getHash());
    if (pose && typeof ctx.baseView.setPose === "function") {
      ctx.baseView.setPose(pose.x, pose.z, pose.yaw, pose.pitch);
    }
  }
}

function syncAllUi(ctx) {
  syncControls(ctx.doc, ctx.state);
  syncErosionControls(ctx.doc, ctx.erosion, ctx.eroding);
}

function writeHash(ctx) {
  ctx.replaceHash(combinedHash(ctx.state, ctx.erosion));
}

async function renderViewOnce(ctx) {
  const [w, h] = ctx.measureCanvas();
  if (ctx.canvas.width !== w || ctx.canvas.height !== h) {
    ctx.canvas.width = w;
    ctx.canvas.height = h;
  }
  if (ctx.erosion.preset && ctx.terrainView) {
    uploadMeshesFor(ctx, "terrain");
    await ctx.drawFrame(ctx.exec, ctx.terrainView.frame(w, h), ctx.unsupported);
    writeReadouts(ctx.doc, erodedReadoutText(ctx.terrainView.readouts(), ctx.erosion.preset));
  } else if (ctx.baseView) {
    uploadMeshesFor(ctx, "base");
    await ctx.drawFrame(ctx.exec, ctx.baseView.frame(w, h), ctx.unsupported);
    writeReadouts(ctx.doc, readoutText(ctx.baseView.readouts()));
  }
}

function drawView(ctx) {
  return ctx.drawer.draw();
}

function stopErodeLoop(ctx) {
  ctx.eroding = false;
  if (ctx.rafId) {
    ctx.cancelFrame(ctx.rafId);
    ctx.rafId = 0;
  }
  syncAllUi(ctx);
}

function tickErode(ctx) {
  if (!ctx.eroding || !ctx.terrainView) return;
  if (ctx.erosion.preset === "storm") {
    ctx.terrainView.stepStorm(2.5);
    ctx.erosion = { ...ctx.erosion, storm: Math.round(ctx.terrainView.stormSeconds()) };
  } else {
    ctx.terrainView.stepYears(25_000);
    ctx.erosion = { ...ctx.erosion, years: Math.round(ctx.terrainView.years()) };
  }
  writeHash(ctx);
  ctx.drawer.schedule();
  ctx.rafId = ctx.requestFrame(() => tickErode(ctx));
}

async function selectErosionPreset(ctx, preset) {
  stopErodeLoop(ctx);
  ctx.state = { ...ctx.state, view: "fly", hour: 10.0 };
  ctx.erosion = { preset, years: 0, storm: 0, seed: 42 };
  await ensureTerrainView(ctx, true);
  writeHash(ctx);
  applyState(ctx);
  syncAllUi(ctx);
  await drawView(ctx);
}

async function stepErosion(ctx, amount) {
  if (!ctx.erosion.preset) await selectErosionPreset(ctx, "plateau");
  if (!ctx.terrainView) return;
  if (ctx.erosion.preset === "storm") {
    ctx.terrainView.stepStorm(amount);
    ctx.erosion = { ...ctx.erosion, storm: Math.round(ctx.terrainView.stormSeconds()) };
  } else {
    ctx.terrainView.stepYears(amount);
    ctx.erosion = { ...ctx.erosion, years: Math.round(ctx.terrainView.years()) };
  }
  writeHash(ctx);
  syncAllUi(ctx);
  await drawView(ctx);
}

async function updateBaseState(ctx, patch) {
  if (patch.world) {
    stopErodeLoop(ctx);
    ctx.erosion = { ...ctx.erosion, preset: null, years: 0, storm: 0 };
    await ensureTerrainView(ctx, false);
  }
  ctx.state = { ...ctx.state, ...patch };
  if (ctx.erosion.preset && ctx.terrainView && patch.view) {
    ctx.terrainView.setView(ctx.state.view);
  }
  writeHash(ctx);
  applyState(ctx);
  syncAllUi(ctx);
  await drawView(ctx);
}

async function initializeController(ctx) {
  if (ctx.erosion.preset) {
    const params = new URLSearchParams((ctx.getHash() || "").replace(/^#/, ""));
    if (!params.has("hour")) ctx.state = { ...ctx.state, hour: 10.0 };
    if (!params.has("view")) ctx.state = { ...ctx.state, view: "fly" };
    await ensureTerrainView(ctx, true);
    applyState(ctx);
  } else {
    await ensureBaseView(ctx);
    uploadMeshesFor(ctx, "base");
  }
  syncAllUi(ctx);
  await drawView(ctx);
}

/**
 * Builds the landscape view/erosion controller coordinating base hills,
 * water-carved presets, lazy WASM loaders, and the erosion loop.
 */
export function createLandscapeController({
  doc,
  canvas,
  unsupported,
  exec,
  loadRenderApi,
  loadTerrainApi,
  loadRockModels = null,
  drawFrame,
  measureCanvas,
  getHash = () => location.hash,
  replaceHash = (h) => history.replaceState(null, "", h || location.pathname + location.search),
  requestFrame = (fn) => requestAnimationFrame(fn),
  cancelFrame = (id) => cancelAnimationFrame(id),
  yieldFn = yieldTask,
  streamAtlas = streamTerrainScannedAtlas,
}) {
  const hash = getHash();
  const ctx = {
    doc,
    canvas,
    unsupported,
    exec,
    loadRenderApi,
    loadTerrainApi,
    loadRockModels,
    drawFrame,
    measureCanvas,
    getHash,
    replaceHash,
    requestFrame,
    cancelFrame,
    yieldFn,
    streamAtlas,
    atlasStreamStarted: false,
    state: stateFromHash(hash),
    erosion: erosionStateFromHash(hash),
    eroding: false,
    rafId: 0,
    LandscapeCtor: null,
    terrainApi: null,
    baseView: null,
    terrainView: null,
    uploadedOwner: null,
    drawer: null,
  };
  ctx.drawer = createSerializedDrawer(() => renderViewOnce(ctx));

  return {
    get state() { return ctx.state; },
    get erosion() { return ctx.erosion; },
    get eroding() { return ctx.eroding; },
    initialize: () => initializeController(ctx),
    startAtlasUpgrade: () => scheduleAtlasUpgrade(ctx),
    draw: () => drawView(ctx),
    scheduleDraw: () => ctx.drawer.schedule(),
    updateBaseState: (patch) => updateBaseState(ctx, patch),
    selectErosionPreset: (preset) => selectErosionPreset(ctx, preset),
    stepErosion: (amount) => stepErosion(ctx, amount),
    toggleErode: async () => {
      if (!ctx.erosion.preset) await selectErosionPreset(ctx, "plateau");
      if (ctx.eroding) {
        stopErodeLoop(ctx);
      } else {
        ctx.eroding = true;
        syncAllUi(ctx);
        ctx.rafId = ctx.requestFrame(() => tickErode(ctx));
      }
    },
    resetView: () => {
      stopErodeLoop(ctx);
      if (ctx.erosion.preset && ctx.terrainView) {
        ctx.terrainView.reset();
        ctx.erosion = { ...ctx.erosion, years: 0, storm: 0 };
        writeHash(ctx);
        syncAllUi(ctx);
      } else if (ctx.baseView) {
        ctx.baseView.reset();
      }
      ctx.drawer.schedule();
    },
    look: (dYaw, dPitch) => {
      if (ctx.erosion.preset && ctx.terrainView) ctx.terrainView.look(dYaw, dPitch);
      else if (ctx.baseView) ctx.baseView.look(dYaw, dPitch);
      ctx.drawer.schedule();
    },
    walk: ({ forward, strafe, turn }, dt) => {
      if (ctx.erosion.preset && ctx.terrainView) {
        if (turn !== 0) ctx.terrainView.look(turn * KEY_TURN_RAD_PER_SEC * dt, 0);
        if (forward !== 0 || strafe !== 0) ctx.terrainView.move(forward, strafe, dt);
      } else if (ctx.baseView) {
        if (turn !== 0) ctx.baseView.look(turn * KEY_TURN_RAD_PER_SEC * dt, 0);
        if (forward !== 0 || strafe !== 0) ctx.baseView.step(forward, strafe, dt);
      }
      ctx.drawer.schedule();
    },
    handleHashChange: async () => {
      stopErodeLoop(ctx);
      const nextHash = ctx.getHash();
      ctx.state = stateFromHash(nextHash);
      ctx.erosion = erosionStateFromHash(nextHash);
      await ensureTerrainView(ctx, true);
      applyState(ctx);
      syncAllUi(ctx);
      await drawView(ctx);
      if (!ctx.erosion.preset) scheduleAtlasUpgrade(ctx);
    },
  };
}
