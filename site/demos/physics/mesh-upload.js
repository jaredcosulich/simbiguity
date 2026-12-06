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

/** Uploads each session's meshes once, into `executor`. */
export function createMeshUploader(executor) {
  let session = null;
  let uploaded = 0;
  return {
    sync(physics) {
      const { from, to } = meshRangeToUpload(session === physics, uploaded, physics.getMeshCount());
      session = physics;
      for (let i = from; i < to; i++) {
        executor.uploadMesh(i, physics.getMeshVertices(i), physics.getMeshIndices(i));
      }
      uploaded = Math.max(from, to);
    },
  };
}
