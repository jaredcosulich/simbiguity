import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { VERTEX_LAYOUT_KIND, vertexBuffersForKind } from "./wgpu-vertex-layouts.js";

describe("vertexBuffersForKind", () => {
  // Verifies every WGSL vertex shader name maps to a known vertex buffer layout kind.
  it("maps every WGSL vertex shader filename to its layout kind", () => {
    assert.equal(VERTEX_LAYOUT_KIND["fullscreen_vert.wgsl"], "fullscreen");
    assert.equal(VERTEX_LAYOUT_KIND["mesh_vert.wgsl"], "mesh");
    assert.equal(VERTEX_LAYOUT_KIND["mesh_skinned_vert.wgsl"], "mesh_skinned");
    assert.equal(VERTEX_LAYOUT_KIND["terrain_vert.wgsl"], "pos_norm");
    assert.equal(VERTEX_LAYOUT_KIND["instanced_xform_vert.wgsl"], "instanced_xform");
  });

  // Verifies mesh carries the 4-byte unorm8x4 wear slot and mesh_skinned carries the 32-byte skinning buffer at locations 9 and 10.
  it("builds mesh_skinned vertex layout with joints and weights attributes", () => {
    const meshSlots = vertexBuffersForKind("mesh");
    const skinnedSlots = vertexBuffersForKind("mesh_skinned");
    assert.equal(meshSlots.length, 4);
    assert.equal(skinnedSlots.length, 4);
    assert.deepEqual(skinnedSlots.slice(0, 3), meshSlots.slice(0, 3));
    assert.deepEqual(meshSlots[3], {
      arrayStride: 4,
      stepMode: "vertex",
      attributes: [{ shaderLocation: 9, offset: 0, format: "unorm8x4" }],
    });
    assert.deepEqual(skinnedSlots[3], {
      arrayStride: 32,
      stepMode: "vertex",
      attributes: [
        { shaderLocation: 9, offset: 0, format: "float32x4" },
        { shaderLocation: 10, offset: 16, format: "float32x4" },
      ],
    });
  });

  // Verifies all other layout kinds return expected slot counts and unknown kinds throw.
  it("returns expected slot counts across all layout kinds and rejects unknown kinds", () => {
    assert.equal(vertexBuffersForKind("fullscreen").length, 0);
    assert.equal(vertexBuffersForKind("pos_norm").length, 1);
    assert.equal(vertexBuffersForKind("instanced").length, 2);
    assert.equal(vertexBuffersForKind("instanced_xform").length, 3);
    assert.equal(vertexBuffersForKind("impostor").length, 3);
    assert.equal(vertexBuffersForKind("instanced_depth").length, 3);
    assert.throws(() => vertexBuffersForKind("bogus"), /Unknown vertex layout kind/);
  });
});
