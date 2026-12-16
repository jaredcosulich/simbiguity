import assert from "node:assert/strict";
import { describe, it } from "node:test";

import { resizeCanvas, Viewport3D } from "./viewport-3d.js";

function fakeApi(meshVersion = 1) {
  let version = meshVersion;
  return {
    setVersion(v) {
      version = v;
    },
    textureCount: () => 2,
    textureWidth: () => 192,
    textureHeight: () => 144,
    texturePixels: (i) => new Uint8Array([i]),
    textureSrgb: () => true,
    meshVersion: () => version,
    meshCount: () => 3,
    meshVertices: (i) => new Float32Array([i]),
    meshIndices: (i) => new Uint32Array([i]),
    meshSurface: (i) => new Float32Array([i]),
    encode: (w, h) => new Uint32Array([w, h]),
  };
}

describe("resizeCanvas", () => {
  // resizeCanvas clamps devicePixelRatio to 2 and enforces minimum 320x240 bounds
  it("clamps dpr and enforces minimum viewport dimensions", () => {
    const small = { clientWidth: 100, clientHeight: 80, width: 0, height: 0 };
    assert.deepEqual(resizeCanvas(small, 1), [320, 240]);
    assert.equal(small.width, 320);
    assert.equal(small.height, 240);

    const hiDpi = { clientWidth: 500, clientHeight: 400, width: 0, height: 0 };
    assert.deepEqual(resizeCanvas(hiDpi, 4), [1000, 800]);
  });

  // resizeCanvas falls back to 640x480 when client dimensions are zero
  it("uses default fallback dimensions when client size is zero", () => {
    const hidden = { clientWidth: 0, clientHeight: 0, width: 0, height: 0 };
    assert.deepEqual(resizeCanvas(hidden, 1), [640, 480]);
  });
});

describe("Viewport3D", () => {
  // Viewport3D uploads textures every frame and only re-uploads meshes when meshVersion changes or reset is called
  it("uploads textures each render and caches meshes by meshVersion until reset", () => {
    const canvas = { clientWidth: 640, clientHeight: 480, width: 0, height: 0 };
    const api = fakeApi(1);
    const log = { textures: 0, meshes: 0, executes: [] };
    const exec = {
      uploadTexture() {
        log.textures += 1;
      },
      uploadMesh() {
        log.meshes += 1;
      },
      execute(cmds) {
        log.executes.push(Array.from(cmds));
      },
    };

    const vp = new Viewport3D(canvas, api, exec);
    vp.render(1);
    assert.equal(log.textures, 2);
    assert.equal(log.meshes, 3);
    assert.deepEqual(log.executes, [[640, 480]]);

    // Same meshVersion skips mesh re-upload.
    vp.render(1);
    assert.equal(log.textures, 4);
    assert.equal(log.meshes, 3);

    // Bumping meshVersion triggers mesh re-upload.
    api.setVersion(2);
    vp.render(2);
    assert.equal(log.meshes, 6);
    assert.deepEqual(log.executes[2], [1280, 960]);

    // reset forces mesh re-upload even with unchanged version.
    vp.reset();
    vp.render(1);
    assert.equal(log.meshes, 9);
  });
});
