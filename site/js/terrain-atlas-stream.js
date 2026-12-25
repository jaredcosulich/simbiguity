// terrain-atlas-stream.js — Streams shipped CC0 Poly Haven `.sbtex` scans
// (`plaster.bc3.sbtex`, `fabric.bc3.sbtex`) coarse-to-fine and composites a
// high-resolution 4×2 (1024×512) packed natural terrain material atlas + 256×256
// scanned mineral micro-detail normal map onto the terrain's GPU texture IDs.

import { decodeBc3ToRgba, streamSbtexBundle } from "./texture-assets.js";
import {
  TERRAIN_LAYER_SPECS,
  compositeLayerInto,
  compositeTerrainAtlas,
  meanLuma,
} from "./terrain-atlas-composite.js";

export { TERRAIN_LAYER_SPECS, compositeTerrainAtlas };

function decodeChannelMip(mips) {
  const top = mips[0];
  return {
    width: top.width,
    height: top.height,
    data: decodeBc3ToRgba(top.data, top.width, top.height),
  };
}

const yieldSlice = () => new Promise((r) => setTimeout(r, 0));

/**
 * Asynchronously streams shipped CC0 `.bc3.sbtex` material scans (`plaster`,
 * `fabric`) up to `tileSize × tileSize` per tile, composites one layer per
 * macrotask slice so the main thread never blocks, and upgrades GPU textures
 * `albedoId`, `surfaceId`, and `detailId` in place.
 */
export async function streamTerrainScannedAtlas(exec, {
  albedoId = 0,
  surfaceId = 1,
  detailId = 2,
  baseUrl = new URL("../assets/materials/", import.meta.url),
  tileSize = 128,
  fetchImpl = globalThis.fetch,
  signal = undefined,
  onUpgrade = null,
} = {}) {
  if (typeof fetchImpl !== "function" || typeof exec?.uploadTexture !== "function") {
    return null;
  }
  if (
    fetchImpl === globalThis.fetch
    && baseUrl instanceof URL
    && baseUrl.protocol !== "http:"
    && baseUrl.protocol !== "https:"
  ) {
    return null;
  }
  await yieldSlice();
  const loadSet = async (name) => {
    let latest = null;
    await streamSbtexBundle(new URL(`${name}.bc3.sbtex`, baseUrl), {
      maxMip: tileSize,
      fetchImpl,
      signal,
      onTier: ({ channels }) => {
        latest = channels;
      },
    });
    if (!latest) return null;
    return {
      albedo: decodeChannelMip(latest[0]),
      surface: decodeChannelMip(latest[1]),
      detail: decodeChannelMip(latest[2]),
    };
  };

  try {
    const [plaster, fabric] = await Promise.all([loadSet("plaster"), loadSet("fabric")]);
    if (signal?.aborted || !plaster || !fabric) return null;
    const ts = tileSize;
    const w = ts * 4;
    const h = ts * 2;
    const albedo = new Uint8Array(w * h * 4);
    const surface = new Uint8Array(w * h * 4);
    const invPlaster = 1.0 / meanLuma(plaster.albedo.data);
    const invFabric = 1.0 / meanLuma(fabric.albedo.data);
    const tileHeights = new Float32Array(ts * ts);
    const tileRoughs = new Float32Array(ts * ts);
    const tileAos = new Float32Array(ts * ts);
    const scanNx = new Float32Array(ts * ts);
    const scanNy = new Float32Array(ts * ts);
    const scans = { plaster, fabric };
    for (let layer = 0; layer < TERRAIN_LAYER_SPECS.length; layer++) {
      if (signal?.aborted) return null;
      compositeLayerInto(
        layer, scans, ts, w, albedo, surface, invPlaster, invFabric,
        tileHeights, tileRoughs, tileAos, scanNx, scanNy,
      );
      await yieldSlice();
    }
    if (signal?.aborted) return null;
    const atlas = { width: w, height: h, albedo, surface, detail: plaster.detail };
    exec.uploadTexture(albedoId, atlas.width, atlas.height, atlas.albedo, true);
    exec.uploadTexture(surfaceId, atlas.width, atlas.height, atlas.surface, false);
    exec.uploadTexture(detailId, atlas.detail.width, atlas.detail.height, atlas.detail.data, false);
    if (!exec._scannedTerrainAtlasIds) exec._scannedTerrainAtlasIds = new Set();
    exec._scannedTerrainAtlasIds.add(albedoId);
    exec._scannedTerrainAtlasIds.add(surfaceId);
    exec._scannedTerrainAtlasIds.add(detailId);
    if (onUpgrade) onUpgrade(atlas);
    return atlas;
  } catch {
    // Offline or test-stub environment: keep Rust's deterministic procedural atlas.
    return null;
  }
}

/**
 * Uploads scene textures owned by a WASM demo while preserving any GPU slots
 * already upgraded to streamed CC0 scanned terrain materials.
 * Returns the array of uploaded texture IDs.
 */
export function uploadSceneTexturesPreservingAtlas(sim, exec) {
  const locked = exec?._scannedTerrainAtlasIds;
  const uploadedIds = [];
  for (const t of sim.textures()) {
    if (locked?.has(t.id)) continue;
    exec.uploadTexture(t.id, t.width, t.height, t.pixels, t.srgb);
    uploadedIds.push(t.id);
  }
  return uploadedIds;
}
