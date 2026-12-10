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

/** Uploads each session's meshes and textures once, into `executor`. */
export function createMeshUploader(executor) {
  let session = null;
  let uploaded = 0;
  let uploadedTex = 0;
  return {
    sync(physics) {
      const same = session === physics;
      const { from, to } = meshRangeToUpload(same, uploaded, physics.getMeshCount());
      if (!same) uploadedTex = 0;
      session = physics;
      for (let i = from; i < to; i++) {
        const surf = typeof physics.getMeshSurface === "function" ? physics.getMeshSurface(i) : null;
        if (surf) executor.uploadMesh(i, physics.getMeshVertices(i), physics.getMeshIndices(i), surf);
        else executor.uploadMesh(i, physics.getMeshVertices(i), physics.getMeshIndices(i));
      }
      uploaded = Math.max(from, to);
      if (typeof physics.getTextureCount === "function" && typeof executor.uploadTexture === "function") {
        const tCount = physics.getTextureCount();
        for (let i = uploadedTex; i < tCount; i++) {
          const t = physics.getTexture(i);
          executor.uploadTexture(t.id, t.width, t.height, t.pixels, t.srgb);
        }
        uploadedTex = Math.max(uploadedTex, tCount);
      }
    },
  };
}
