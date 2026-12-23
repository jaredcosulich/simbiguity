// stream.js — Resource upload, per-frame streaming slice pacing, and
// post-first-frame scanned terrain/boulder upgrades for the walkable world.

import { fetchScannedModels } from "../../js/scanned-models.js";
import { streamTerrainScannedAtlas } from "../../js/terrain-atlas-stream.js";

/** Maximum main-thread milliseconds spent streaming per animation frame. */
export const STREAM_SLICE_BUDGET_MS = 3.2;

/** Soft stop threshold so the final atomic sub-step stays <= 4 ms. */
export const STREAM_SLICE_SOFT_STOP_MS = 2.2;

const STAGE_KEYS = ["core", "rings", "rocks", "fields", "colliders"];

/** Uploads every mesh and texture currently held by `world` to `exec`. */
export function uploadAllResources(exec, world) {
  let meshes = 0;
  for (const m of world.meshes()) {
    exec.uploadMesh(m.id, m.vertices, m.indices, m.surface);
    meshes += 1;
  }
  let textures = 0;
  for (const t of world.textures()) {
    exec.uploadTexture(t.id, t.width, t.height, t.pixels, t.srgb);
    textures += 1;
  }
  return { meshes, textures };
}

/** Creates an empty browser-side stage timing accumulator (ms). */
export function createBrowserStageTimers(coreMs = 0) {
  return { core: coreMs, rings: 0, rocks: 0, fields: 0, colliders: 0 };
}

/**
 * Advances `world.streamStep` within `budgetMs`, accumulating per-stage times
 * in `stageTimers` and returning `{ sliceMs, done }`. Pure over injected `now`.
 */
export function runStreamSlice(
  world,
  stageTimers,
  {
    budgetMs = STREAM_SLICE_BUDGET_MS,
    softStopMs = STREAM_SLICE_SOFT_STOP_MS,
    now = () => performance.now(),
  } = {},
) {
  if (world.isStreamDone()) return { sliceMs: 0, done: true };
  const sliceStart = now();
  while (!world.isStreamDone() && now() - sliceStart < budgetMs) {
    const beforeStage = world._streamStage || 1;
    const stepStart = now();
    world.streamStep(1.0);
    const key = STAGE_KEYS[Math.min(4, Math.max(1, beforeStage))];
    stageTimers[key] += Math.max(0, now() - stepStart);
    if (now() - sliceStart >= softStopMs) break;
  }
  return { sliceMs: Math.max(0, now() - sliceStart), done: world.isStreamDone() };
}

/** Starts non-blocking scanned terrain atlas and CC0 boulder upgrades. */
export function startPostFirstFrameScans(
  exec,
  world,
  onUpgrade,
  {
    streamAtlas = streamTerrainScannedAtlas,
    loadModels = fetchScannedModels,
  } = {},
) {
  void streamAtlas(exec, {
    albedoId: 0,
    surfaceId: 1,
    detailId: 2,
    onUpgrade,
  });
  return Promise.resolve(
    loadModels(
      [
        [0, "boulder_01.sbmesh"],
        [1, "boulder_02.sbmesh"],
      ],
      new URL("../../models/", import.meta.url),
    ),
  ).then((rocks) => {
    let upgraded = false;
    for (const [slot, bytes] of rocks) {
      if (bytes && bytes.byteLength > 0) {
        world.loadRock(slot, bytes);
        upgraded = true;
      }
    }
    if (upgraded) {
      uploadAllResources(exec, world);
      onUpgrade();
    }
    return upgraded;
  }).catch(() => false);
}
