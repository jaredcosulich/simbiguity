import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { createMeshUploader, meshRangeToUpload } from "./mesh-upload.js";

/** A fake physics session with `count` meshes, and a fake executor recording uploads. */
const session = (count) => ({
  count,
  getMeshCount() { return this.count; },
  getMeshVertices: (i) => `v${i}`,
  getMeshIndices: (i) => `i${i}`,
});
const recorder = () => {
  const ids = [];
  return { ids, uploadMesh: (id) => ids.push(id) };
};

describe("meshRangeToUpload", () => {
  // In the same session only the meshes added since last time are new.
  it("uploads only new meshes in the same session", () => {
    assert.deepEqual(meshRangeToUpload(true, 5, 6), { from: 5, to: 6 });
    assert.deepEqual(meshRangeToUpload(true, 6, 6), { from: 6, to: 6 });
  });

  // A new session (another preset) has its own meshes, so start again.
  it("starts over for a new session", () => {
    assert.deepEqual(meshRangeToUpload(false, 6, 4), { from: 0, to: 4 });
  });
});

describe("createMeshUploader", () => {
  // The first frame uploads every mesh; later frames upload nothing,
  // because a cloth's changes arrive as UpdateMesh commands instead.
  it("uploads each mesh once per session", () => {
    const ex = recorder();
    const up = createMeshUploader(ex);
    const s = session(3);
    up.sync(s);
    up.sync(s);
    assert.deepEqual(ex.ids, [0, 1, 2]);
  });

  // A cloth's mesh is made on its first encoded frame, so the count can
  // grow within a session: only the new mesh is uploaded.
  it("uploads a mesh added during the session", () => {
    const ex = recorder();
    const up = createMeshUploader(ex);
    const s = session(2);
    up.sync(s);
    s.count = 3;
    up.sync(s);
    assert.deepEqual(ex.ids, [0, 1, 2]);
  });

  // Switching preset gives a new session whose mesh ids reuse 0, 1, …;
  // they are uploaded again, replacing the old session's meshes.
  it("re-uploads everything for a new session", () => {
    const ex = recorder();
    const up = createMeshUploader(ex);
    up.sync(session(2));
    up.sync(session(2));
    assert.deepEqual(ex.ids, [0, 1, 0, 1]);
  });
});
