// worker-adapter-shared.js — shared transferable mesh/texture packing,
// FNV-1a texture change detection, and viewport/version tracking helpers used
// by all engine adapters inside `sim-worker.js`.

/** Fast 32-bit FNV-1a hash of a byte array to skip transferring unchanged textures. */
export function hashTextureBytes(u8) {
  let h = 0x811c9dc5;
  for (let i = 0; i < u8.length; i++) {
    h ^= u8[i];
    h = Math.imul(h, 0x01000193) >>> 0;
  }
  return h >>> 0;
}

/** Formats a 64-bit BigInt or number fingerprint as lowercase hex digits. */
export function formatFingerprintHex(fp) {
  if (typeof fp === "bigint") {
    return BigInt.asUintN(64, fp).toString(16).padStart(16, "0");
  }
  if (typeof fp === "number" && Number.isFinite(fp)) {
    return (fp >>> 0).toString(16).padStart(8, "0");
  }
  return "";
}

/** Packs mesh vertex/index/surface/skin arrays into transferable descriptors. */
export function packMeshes(meshes, pool, transfer) {
  return meshes.map((m) => ({
    id: m.id,
    vertices: pool.pack(`mesh_v_${m.id}`, m.vertices, transfer),
    indices: pool.pack(`mesh_i_${m.id}`, m.indices, transfer),
    surface: m.surface ? pool.pack(`mesh_s_${m.id}`, m.surface, transfer) : null,
    skin: m.skin ? pool.pack(`mesh_k_${m.id}`, m.skin, transfer) : null,
  }));
}

/** Packs all textures unconditionally (for static one-shot texture scenes). */
export function packAllTextures(textures, pool, transfer) {
  return textures.map((t) => ({
    id: t.id,
    width: t.width,
    height: t.height,
    srgb: Boolean(t.srgb),
    pixels: pool.pack(`tex_${t.id}`, t.pixels, transfer),
  }));
}

/** Packs only textures whose bytes changed since `texHashes` last saw them. */
export function packDirtyTextures(textures, texHashes, pool, transfer, forceAll = false) {
  const dirty = [];
  for (const t of textures) {
    const h = hashTextureBytes(t.pixels);
    const prev = texHashes.get(t.id);
    if (forceAll || prev !== h) {
      texHashes.set(t.id, h);
      dirty.push({
        id: t.id,
        width: t.width,
        height: t.height,
        srgb: Boolean(t.srgb),
        pixels: pool.pack(`tex_${t.id}`, t.pixels, transfer),
      });
    }
  }
  return dirty;
}

/**
 * Tracks viewport dimensions, mesh/texture version counters, and dirty texture
 * hashes for a 3D scene adapter, encoding commands and packing changed assets.
 */
export function createAssetPacker(
  pool,
  nowMs,
  { defaultWidth = 720, defaultHeight = 450, versionedTextures = true } = {},
) {
  let viewport = { width: defaultWidth, height: defaultHeight };
  let lastMeshVer = -1;
  let lastTexVer = -1;
  let texSent = false;
  const texHashes = new Map();

  return {
    reset() {
      lastMeshVer = -1;
      lastTexVer = -1;
      texSent = false;
      texHashes.clear();
    },
    updateViewport(args) {
      if (args?.width > 0 && args?.height > 0) {
        viewport = { width: args.width | 0, height: args.height | 0 };
      }
    },
    packFrame(scene, buffers, includeFrame, transfer) {
      let encodeMs = 0;
      let meshes = null;
      let textures = null;
      let meshVersion = lastMeshVer;
      let textureVersion = lastTexVer;

      if (includeFrame && viewport.width > 0 && viewport.height > 0) {
        const t0 = nowMs();
        const cmds = scene.frame(viewport.width, viewport.height);
        encodeMs = nowMs() - t0;
        buffers.commands = pool.pack("commands", cmds, transfer);

        meshVersion = scene.meshVersion();
        if (meshVersion !== lastMeshVer) {
          meshes = packMeshes(scene.meshes(), pool, transfer);
          lastMeshVer = meshVersion;
        }
        if (versionedTextures) {
          textureVersion = scene.textureVersion();
          if (textureVersion !== lastTexVer) {
            const firstUpload = lastTexVer === -1;
            textures = packDirtyTextures(scene.textures(), texHashes, pool, transfer, firstUpload);
            lastTexVer = textureVersion;
          }
        } else if (!texSent) {
          textures = packAllTextures(scene.textures(), pool, transfer);
          texSent = true;
        }
      }

      return { encodeMs, meshes, textures, meshVersion, textureVersion };
    },
  };
}
