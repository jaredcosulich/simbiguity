// asset-sync.js — selective GPU mesh and texture upload helpers for the 3D Rivers demo.

/** Uploads PBR textures owned by `api` to `exec`, preserving any GPU-compute or scanned terrain atlas texture slot. */
export function uploadSceneTextures(
  api,
  exec,
  { includeStaticAtlas = true, includeDynamic = true } = {},
) {
  const locked = exec?._scannedTerrainAtlasIds;
  const list = api.textures();
  const hasStaticAtlas = list.length > 3;
  for (const t of list) {
    if (hasStaticAtlas) {
      const isStaticAtlas = t.id < 3;
      if (isStaticAtlas && !includeStaticAtlas) continue;
      if (!isStaticAtlas && !includeDynamic) continue;
    } else if (!includeDynamic && !includeStaticAtlas) {
      continue;
    }
    if (exec.hasExternalTexture?.(t.id) || locked?.has(t.id)) continue;
    exec.uploadTexture(t.id, t.width, t.height, t.pixels, t.srgb);
  }
}

/** Uploads only the scene assets (water mesh, terrain meshes, and textures) whose versions advanced. */
export function syncSceneAssets(api, exec, uploadedVersion) {
  const hasSplit =
    typeof api.waterMeshVersion === "function" &&
    typeof api.terrainVersion === "function" &&
    typeof api.textureVersion === "function";
  if (!hasSplit) {
    const version = api.meshVersion();
    if (version !== uploadedVersion) {
      for (const m of api.meshes()) {
        exec.uploadMesh(m.id, m.vertices, m.indices, m.surface);
      }
      uploadSceneTextures(api, exec);
      return version;
    }
    return uploadedVersion;
  }

  const prev =
    uploadedVersion && typeof uploadedVersion === "object"
      ? uploadedVersion
      : { water: -1, terrain: -1, texture: -1 };
  const water = api.waterMeshVersion();
  const terrain = api.terrainVersion();
  const texture = api.textureVersion();
  if (water === prev.water && terrain === prev.terrain && texture === prev.texture) {
    return prev;
  }

  const terrainChanged = terrain !== prev.terrain;
  const waterChanged = water !== prev.water;
  const textureChanged = texture !== prev.texture;
  const allMeshes = terrainChanged || typeof api.mesh !== "function" ? api.meshes() : null;
  const waterMeshId = allMeshes
    ? (allMeshes.length > 0 ? allMeshes[allMeshes.length - 1].id : -1)
    : (typeof api.waterMeshId === "function" ? api.waterMeshId() : 3);

  if (terrainChanged) {
    for (const m of allMeshes) {
      if (m.id !== waterMeshId) {
        exec.uploadMesh(m.id, m.vertices, m.indices, m.surface);
      }
    }
  }
  if (waterChanged && waterMeshId >= 0) {
    const wm = allMeshes ? allMeshes.find((m) => m.id === waterMeshId) : api.mesh(waterMeshId);
    if (wm) exec.uploadMesh(wm.id, wm.vertices, wm.indices, wm.surface);
  }
  if (textureChanged || terrainChanged) {
    uploadSceneTextures(api, exec, {
      includeStaticAtlas: prev.terrain === -1 || terrainChanged,
      includeDynamic: prev.texture === -1 || textureChanged,
    });
  }
  return { water, terrain, texture };
}
