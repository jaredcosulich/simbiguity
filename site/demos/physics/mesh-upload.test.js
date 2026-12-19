import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  createMeshUploader,
  meshRangeToUpload,
  uploadNewMeshes,
  uploadNewTextures,
} from "./mesh-upload.js";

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

  // When a session carries surface UV/tangent data and procedural textures,
  // the uploader forwards surface arrays and uploads each texture once per session.
  it("forwards surface buffers and uploads textures once per session", () => {
    const uploadedMeshes = [];
    const uploadedTextures = [];
    const ex = {
      uploadMesh: (id, v, idx, surf) => uploadedMeshes.push([id, v, idx, surf]),
      uploadTexture: (id, w, h, px, srgb) => uploadedTextures.push([id, w, h, px, srgb]),
    };
    const up = createMeshUploader(ex);
    const s = {
      ...session(2),
      getMeshSurface: (i) => (i === 0 ? "surf0" : null),
      getTextureCount: () => 2,
      getTexture: (i) => ({ id: i, width: 16, height: 16, pixels: `px${i}`, srgb: i === 0 }),
    };
    up.sync(s);
    up.sync(s);
    assert.deepEqual(uploadedMeshes, [
      [0, "v0", "i0", "surf0"],
      [1, "v1", "i1", undefined],
    ]);
    assert.deepEqual(uploadedTextures, [
      [0, 16, 16, "px0", true],
      [1, 16, 16, "px1", false],
    ]);
  });

  // Supports engines/physics.js World sessions exposing property counts and unprefixed mesh/texture readers.
  it("supports engines/physics World property and method API", () => {
    const makeRecorder = () => {
      const meshes = [];
      const textures = [];
      return {
        meshes,
        textures,
        uploadMesh: (id, v, idx, surf) => meshes.push([id, v, idx, surf]),
        uploadTexture: (id, w, h, px, srgb) => textures.push([id, w, h, px, srgb]),
      };
    };
    const ex = makeRecorder();
    const world = {
      meshCount: 2,
      meshVertices: (i) => `wv${i}`,
      meshIndices: (i) => `wi${i}`,
      meshSurface: (i) => (i === 1 ? "wsurf1" : null),
      textureCount: 1,
      texture: (i) => ({ id: i, width: 8, height: 8, pixels: "wpx0", srgb: false }),
    };

    const up = createMeshUploader(ex);
    up.sync(world);
    up.sync(world);
    assert.deepEqual(ex.meshes, [
      [0, "wv0", "wi0", undefined],
      [1, "wv1", "wi1", "wsurf1"],
    ]);
    assert.deepEqual(ex.textures, [[0, 8, 8, "wpx0", false]]);

    const meshExec = makeRecorder();
    uploadNewMeshes(meshExec, world, 1, 2);
    assert.deepEqual(meshExec.meshes, [[1, "wv1", "wi1", "wsurf1"]]);

    const texExec = makeRecorder();
    const nextTex = uploadNewTextures(texExec, world, 0);
    assert.equal(nextTex, 1);
    assert.deepEqual(texExec.textures, [[0, 8, 8, "wpx0", false]]);
  });
});
