/**
 * Keeps the executor's meshes in step with the physics session.
 *
 * Each mesh is uploaded once per session. A deforming one (a cloth) is then
 * rewritten every frame by the UpdateMesh commands in the frame's buffer,
 * so its triangles never cross to the GPU again. Encoding a frame can add
 * meshes (a cloth's mesh is made on its first frame), so call `sync` after
 * `encode` and before `execute`.
 */

/**
 * Which mesh ids still need uploading: from `uploaded` up to `count`, or
 * all of them again when the session changed (a new preset starts at 0).
 * @returns {{from: number, to: number}}
 */
export function meshRangeToUpload(sameSession, uploaded, count) {
  return { from: sameSession ? uploaded : 0, to: count };
}

/** Uploads mesh ids `[from, to)` from either a `World` or a legacy mock session. */
export function uploadNewMeshes(executor, physics, from, to) {
  for (let i = from; i < to; i++) {
    const verts = typeof physics.getMeshVertices === "function" ? physics.getMeshVertices(i) : physics.meshVertices(i);
    const indices = typeof physics.getMeshIndices === "function" ? physics.getMeshIndices(i) : physics.meshIndices(i);
    const surf = typeof physics.getMeshSurface === "function"
      ? physics.getMeshSurface(i)
      : (typeof physics.meshSurface === "function" ? physics.meshSurface(i) : null);
    if (surf) executor.uploadMesh(i, verts, indices, surf);
    else executor.uploadMesh(i, verts, indices);
  }
}

/** Uploads procedural textures starting at `uploadedTex` and returns the new high-water count. */
export function uploadNewTextures(executor, physics, uploadedTex) {
  const tCount = typeof physics.getTextureCount === "function"
    ? physics.getTextureCount()
    : (typeof physics.textureCount === "number" ? physics.textureCount : 0);
  if (tCount <= 0 || typeof executor.uploadTexture !== "function") return uploadedTex;
  for (let i = uploadedTex; i < tCount; i++) {
    const t = typeof physics.getTexture === "function" ? physics.getTexture(i) : physics.texture(i);
    executor.uploadTexture(t.id, t.width, t.height, t.pixels, t.srgb);
  }
  return Math.max(uploadedTex, tCount);
}

/** Uploads each session's meshes and textures once, into `executor`. */
export function createMeshUploader(executor) {
  let session = null;
  let uploaded = 0;
  let uploadedTex = 0;
  return {
    sync(physics) {
      const same = session === physics;
      const meshCount = typeof physics.getMeshCount === "function" ? physics.getMeshCount() : physics.meshCount;
      const { from, to } = meshRangeToUpload(same, uploaded, meshCount);
      if (!same) uploadedTex = 0;
      session = physics;
      uploadNewMeshes(executor, physics, from, to);
      uploaded = Math.max(from, to);
      uploadedTex = uploadNewTextures(executor, physics, uploadedTex);
    },
  };
}
