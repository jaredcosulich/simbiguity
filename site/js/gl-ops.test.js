import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  createCompressedTexture, createMesh, createMeshVao, createMipChainTexture, createTexture, drawInstanced,
  drawInstancedTransforms, probeGlCompressedFormats, replaceMeshGeometry, setBlend, setCull, setDepth, setSurfaceDefaults,
  updateMeshVertices, uploadCloudDetailTexture, uploadGradingLutTexture, uploadGrassTexture,
  uploadHalfFloatTexture, uploadTerrainTexture, uploadVolumeTexture,
} from "./gl-ops.js";
import { uploadBakedArrayTexture } from "./gl-setup.js";
import { BAKED_ATLAS_UNIT, uploadBakedArrayAtlas } from "./gl-bindings.js";

/** A fake WebGL2 context that records every call as [name, ...args]. */
function recordingGl() {
  const calls = [];
  const consts = {
    BLEND: "BLEND", DEPTH_TEST: "DEPTH_TEST", CULL_FACE: "CULL_FACE", BACK: "BACK", FRONT: "FRONT",
    SRC_ALPHA: "SRC_ALPHA", ONE_MINUS_SRC_ALPHA: "1-SRC_ALPHA", ONE: "ONE",
    ARRAY_BUFFER: "ARRAY", ELEMENT_ARRAY_BUFFER: "ELEMENTS", STATIC_DRAW: "STATIC", DYNAMIC_DRAW: "DYNAMIC",
    FLOAT: "FLOAT", TRIANGLES: "TRIANGLES", UNSIGNED_INT: "U32",
    TEXTURE_2D: "TEXTURE_2D", SRGB8_ALPHA8: "SRGB8_ALPHA8", RGBA8: "RGBA8", RGBA16F: "RGBA16F",
    RGBA: "RGBA", UNSIGNED_BYTE: "U8", HALF_FLOAT: "HALF_FLOAT",
    UNPACK_ALIGNMENT: "UNPACK_ALIGNMENT", TEXTURE_MIN_FILTER: "MIN", TEXTURE_MAG_FILTER: "MAG",
    LINEAR_MIPMAP_LINEAR: "LINEAR_MIPMAP_LINEAR", LINEAR: "LINEAR",
    TEXTURE_WRAP_S: "WRAP_S", TEXTURE_WRAP_T: "WRAP_T", REPEAT: "REPEAT",
    TEXTURE_3D: "TEXTURE_3D", R8: "R8", RED: "RED", TEXTURE_WRAP_R: "WRAP_R", CLAMP_TO_EDGE: "CLAMP",
    NEAREST: "NEAREST",
  };
  const gl = new Proxy(consts, {
    get(target, name) {
      if (name in target) return target[name];
      return (...args) => {
        calls.push([name, ...args]);
        return name === "createVertexArray" ? { vao: true } : {};
      };
    },
  });
  return { gl, calls };
}

describe("setBlend", () => {
  // Mode 0 turns blending off: opaque surfaces overwrite what is behind them.
  it("turns blending off for mode 0", () => {
    const { gl, calls } = recordingGl();
    setBlend(gl, 0);
    assert.deepEqual(calls, [["disable", "BLEND"]]);
  });

  // Mode 1 is ordinary transparency: new colour × alpha over the old colour × (1 − alpha).
  it("uses alpha blending for mode 1", () => {
    const { gl, calls } = recordingGl();
    setBlend(gl, 1);
    assert.deepEqual(calls, [["enable", "BLEND"], ["blendFunc", "SRC_ALPHA", "1-SRC_ALPHA"]]);
  });

  // Mode 2 adds light to light, the way glows and sparks brighten what is behind them.
  it("adds colours for mode 2", () => {
    const { gl, calls } = recordingGl();
    setBlend(gl, 2);
    assert.deepEqual(calls, [["enable", "BLEND"], ["blendFunc", "ONE", "ONE"]]);
  });
});

describe("setDepth", () => {
  // Depth testing and depth writing are separate switches, so glass can be tested against solids without hiding what is behind it.
  it("sets test and write independently", () => {
    const { gl, calls } = recordingGl();
    setDepth(gl, true, false);
    setDepth(gl, false, true);
    assert.deepEqual(calls, [
      ["enable", "DEPTH_TEST"], ["depthMask", false],
      ["disable", "DEPTH_TEST"], ["depthMask", true],
    ]);
  });
});

describe("createMeshVao", () => {
  // Positions and normals share one buffer with a 24-byte stride: three floats of position, then three of normal.
  it("interleaves position and normal attributes", () => {
    const { gl, calls } = recordingGl();
    const vao = createMeshVao(gl, new Float32Array(6), new Uint32Array(3));
    assert.deepEqual(vao, { vao: true });
    const pointers = calls.filter((c) => c[0] === "vertexAttribPointer");
    assert.deepEqual(pointers, [
      ["vertexAttribPointer", 0, 3, "FLOAT", false, 24, 0],
      ["vertexAttribPointer", 1, 3, "FLOAT", false, 24, 12],
    ]);
    assert.deepEqual(calls.at(-1), ["bindVertexArray", null]);
  });
});

describe("drawInstanced", () => {
  // Two xyz offsets draw the mesh twice in one call, and the per-instance attribute is switched off again afterwards.
  it("draws once per offset", () => {
    const { gl, calls } = recordingGl();
    drawInstanced(gl, {}, { count: 36, offsets: Float32Array.of(1, 0, 0, 0, 1, 0) });
    assert.ok(calls.some((c) => c[0] === "drawElementsInstanced" && c[1] === "TRIANGLES" && c[2] === 36 && c[5] === 2));
    assert.deepEqual(calls.at(-1), ["disableVertexAttribArray", 2]);
  });
});

describe("createMeshVao surface", () => {
  // A mesh with UVs and tangents gets a second buffer feeding attribute 3
  // (uv: 2 floats at byte 0) and 4 (tangent: 4 floats at byte 8), both with
  // the 24-byte stride of six floats per vertex.
  it("wires uv and tangent attributes when given a surface", () => {
    const { gl, calls } = recordingGl();
    createMeshVao(gl, new Float32Array(18), Uint32Array.of(0, 1, 2), new Float32Array(18));
    const pointers = calls.filter((c) => c[0] === "vertexAttribPointer");
    assert.deepEqual(pointers.slice(2), [
      ["vertexAttribPointer", 3, 2, "FLOAT", false, 24, 0],
      ["vertexAttribPointer", 4, 4, "FLOAT", false, 24, 8],
    ]);
    assert.equal(calls.filter((c) => c[0] === "createBuffer").length, 3);
  });

  // Without a surface (or with an empty one) attributes 3 and 4 stay off,
  // so the mesh reads the constant defaults instead.
  it("leaves uv and tangent off without a surface", () => {
    for (const surface of [undefined, new Float32Array(0)]) {
      const { gl, calls } = recordingGl();
      createMeshVao(gl, new Float32Array(18), Uint32Array.of(0, 1, 2), surface);
      assert.ok(!calls.some((c) => c[0] === "enableVertexAttribArray" && (c[1] === 3 || c[1] === 4)));
      assert.equal(calls.filter((c) => c[0] === "createBuffer").length, 2);
    }
  });
});

describe("setSurfaceDefaults", () => {
  // A mesh with no UVs reads uv (0, 0), a tangent along +x with sign +1, and lightmap uv (-1, -1) sentinel.
  it("sets the constant uv and tangent", () => {
    const { gl, calls } = recordingGl();
    setSurfaceDefaults(gl);
    assert.deepEqual(calls, [
      ["vertexAttrib2f", 3, 0, 0],
      ["vertexAttrib4f", 4, 1, 0, 0, 1],
      ["vertexAttrib2f", 8, -1, -1],
      ["vertexAttrib4f", 9, 0, 0, 0, 0],
      ["vertexAttrib4f", 10, 1, 0, 0, 0],
    ]);
  });
});

describe("createTexture", () => {
  // Colour textures are stored as SRGB8_ALPHA8, so the GPU converts them to
  // linear light when the shader samples them; data textures (normals,
  // roughness) are plain RGBA8 and must not be converted.
  it("picks sRGB storage only for colour", () => {
    for (const [srgb, format] of [[true, "SRGB8_ALPHA8"], [false, "RGBA8"]]) {
      const { gl, calls } = recordingGl();
      createTexture(gl, 2, 1, new Uint8Array(8), srgb);
      const upload = calls.find((c) => c[0] === "texImage2D");
      assert.equal(upload[3], format);
      assert.deepEqual([upload[4], upload[5]], [2, 1]);
    }
  });

  // Textures repeat both ways (so tiles tile) and get mipmaps (so a floor
  // seen at a grazing angle does not shimmer); the binding is left clear.
  it("repeats, builds mipmaps and unbinds", () => {
    const { gl, calls } = recordingGl();
    createTexture(gl, 1, 1, new Uint8Array(4), false);
    assert.ok(calls.some((c) => c[0] === "generateMipmap"));
    assert.equal(calls.filter((c) => c[0] === "texParameteri" && c[3] === "REPEAT").length, 2);
    assert.ok(calls.some((c) => c[0] === "texParameteri" && c[3] === "LINEAR_MIPMAP_LINEAR"));
    assert.deepEqual(calls.at(-1), ["bindTexture", "TEXTURE_2D", null]);
  });
});

describe("createMesh and updateMeshVertices", () => {
  const twoVertices = () => Float32Array.of(0, 0, 0, 0, 1, 0, 1, 0, 0, 0, 1, 0);

  // A mesh keeps its vertex buffer and float count, so a deforming mesh
  // can be rewritten later; createMeshVao still hands back just the VAO.
  it("remembers the vertex buffer and its size", () => {
    const { gl } = recordingGl();
    const m = createMesh(gl, twoVertices(), Uint32Array.of(0, 1, 0));
    assert.deepEqual(m.vao, { vao: true });
    assert.equal(m.floats, 12);
    assert.deepEqual(createMeshVao(gl, twoVertices(), Uint32Array.of(0, 1, 0)), { vao: true });
  });

  // An UpdateMesh rewrites the whole vertex buffer in place, from offset 0,
  // without touching the triangles.
  it("overwrites the vertex buffer in place", () => {
    const { gl, calls } = recordingGl();
    const m = createMesh(gl, twoVertices(), Uint32Array.of(0, 1, 0));
    calls.length = 0;
    const moved = twoVertices().map((x) => x + 1);
    assert.equal(updateMeshVertices(gl, m, moved), true);
    assert.deepEqual(calls, [["bindBuffer", "ARRAY", m.vbo], ["bufferSubData", "ARRAY", 0, moved]]);
  });

  // A different vertex count would draw garbage or overrun the buffer, so
  // the update is refused and no GL call is made.
  it("refuses a vertex count that does not match", () => {
    const { gl, calls } = recordingGl();
    const m = createMesh(gl, twoVertices(), Uint32Array.of(0, 1, 0));
    calls.length = 0;
    assert.equal(updateMeshVertices(gl, m, new Float32Array(6)), false);
    assert.deepEqual(calls, []);
  });
});

describe("uploadVolumeTexture", () => {
  // A new smoke volume is one byte per cell (R8), smoothly interpolated and clamped at the box edges.
  it("creates a single-channel 3D texture", () => {
    const { gl, calls } = recordingGl();
    uploadVolumeTexture(gl, 4, 5, 6, new Uint8Array(120));
    const upload = calls.find((c) => c[0] === "texImage3D");
    assert.deepEqual(upload.slice(1, 8), ["TEXTURE_3D", 0, "R8", 4, 5, 6, 0]);
    assert.equal(calls.filter((c) => c[0] === "texParameteri" && c[3] === "CLAMP").length, 3);
    assert.deepEqual(calls.at(-1), ["bindTexture", "TEXTURE_3D", null]);
  });

  // Byte rows are not padded to four, so unpack alignment is set to 1 before uploading 24-wide rows.
  it("sets byte alignment first", () => {
    const { gl, calls } = recordingGl();
    uploadVolumeTexture(gl, 3, 3, 3, new Uint8Array(27));
    assert.deepEqual(calls[0], ["pixelStorei", "UNPACK_ALIGNMENT", 1]);
  });

  // An existing texture of the same size is refilled in place with texSubImage3D, not reallocated every frame.
  it("refills an existing texture in place", () => {
    const { gl, calls } = recordingGl();
    const tex = { existing: true };
    assert.equal(uploadVolumeTexture(gl, 2, 2, 2, new Uint8Array(8), tex), tex);
    assert.ok(calls.some((c) => c[0] === "texSubImage3D"));
    assert.ok(!calls.some((c) => c[0] === "texImage3D" || c[0] === "createTexture"));
  });

  // Passing repeat=true wraps all three axes with REPEAT so tileable 3D cloud noise tiles seamlessly.
  it("uses REPEAT wrap mode when repeat is true", () => {
    const { gl, calls } = recordingGl();
    uploadVolumeTexture(gl, 4, 4, 4, new Uint8Array(64), null, true);
    assert.equal(calls.filter((c) => c[0] === "texParameteri" && c[3] === "REPEAT").length, 3);
  });
});

describe("setCull", () => {
  // Mode 0 culls back faces, mode 1 culls front faces (thickness pass), and mode 2 disables culling.
  it("switches between back front and disabled face culling", () => {
    const { gl, calls } = recordingGl();
    setCull(gl, 0);
    setCull(gl, 1);
    setCull(gl, 2);
    assert.deepEqual(calls, [
      ["enable", "CULL_FACE"], ["cullFace", "BACK"],
      ["enable", "CULL_FACE"], ["cullFace", "FRONT"],
      ["disable", "CULL_FACE"],
    ]);
  });
});

describe("drawInstancedTransforms", () => {
  // Sets attributes 5, 6 and 7 with 48-byte stride and divisor 1, draws instances, then resets divisors.
  it("draws per-instance transforms and resets attribute divisors", () => {
    const { gl, calls } = recordingGl();
    drawInstancedTransforms(gl, {}, { count: 18, transforms: new Float32Array(24) });
    assert.ok(calls.some((c) => c[0] === "drawElementsInstanced" && c[2] === 18 && c[5] === 2));
    assert.deepEqual(
      calls.filter((c) => c[0] === "vertexAttribPointer"),
      [
        ["vertexAttribPointer", 5, 4, "FLOAT", false, 48, 0],
        ["vertexAttribPointer", 6, 4, "FLOAT", false, 48, 16],
        ["vertexAttribPointer", 7, 4, "FLOAT", false, 48, 32],
      ],
    );
    assert.deepEqual(
      calls.filter((c) => c[0] === "disableVertexAttribArray"),
      [["disableVertexAttribArray", 5], ["disableVertexAttribArray", 6], ["disableVertexAttribArray", 7]],
    );
  });

  // Skips GL calls when the instance transform array is empty.
  it("skips empty instance transform arrays", () => {
    const { gl, calls } = recordingGl();
    drawInstancedTransforms(gl, {}, { count: 18, transforms: new Float32Array(0) });
    assert.deepEqual(calls, []);
  });
});

describe("uploadTerrainTexture", () => {
  // Creates a NEAREST CLAMP_TO_EDGE RGBA8 texture and updates same-sized atlases with texSubImage2D.
  it("allocates nearest RGBA8 terrain atlas and refills same-sized atlas in place", () => {
    const { gl, calls } = recordingGl();
    const tex = uploadTerrainTexture(gl, 4, 2, new Uint32Array(8));
    assert.ok(calls.some((c) => c[0] === "texImage2D" && c[3] === "RGBA8" && c[4] === 4 && c[5] === 2));
    assert.equal(calls.filter((c) => c[0] === "texParameteri" && c[3] === "NEAREST").length, 2);
    calls.length = 0;
    assert.equal(uploadTerrainTexture(gl, 4, 2, new Uint32Array(8), tex, true), tex);
    assert.ok(calls.some((c) => c[0] === "texSubImage2D"));
    assert.ok(!calls.some((c) => c[0] === "texImage2D"));
  });
});

describe("uploadGrassTexture", () => {
  // Creates a LINEAR CLAMP_TO_EDGE RGBA8 texture and updates same-sized grass bend grids in place.
  it("allocates linear RGBA8 grass bend texture and updates same-sized grids in place", () => {
    const { gl, calls } = recordingGl();
    const tex = uploadGrassTexture(gl, 4, 4, new Uint32Array(16));
    assert.ok(calls.some((c) => c[0] === "texImage2D" && c[3] === "RGBA8" && c[4] === 4 && c[5] === 4));
    assert.equal(calls.filter((c) => c[0] === "texParameteri" && c[3] === "LINEAR").length, 2);
    assert.equal(calls.filter((c) => c[0] === "texParameteri" && c[3] === "CLAMP").length, 2);
    calls.length = 0;
    assert.equal(uploadGrassTexture(gl, 4, 4, new Uint32Array(16), tex, true), tex);
    assert.ok(calls.some((c) => c[0] === "texSubImage2D"));
    assert.ok(!calls.some((c) => c[0] === "texImage2D"));
  });
});

describe("uploadGradingLutTexture", () => {
  // Creates a LINEAR CLAMP_TO_EDGE RGBA8 3D texture and refills same-sized grading cubes in place.
  it("allocates linear RGBA8 3D grading LUT texture and updates same-sized cubes in place", () => {
    const { gl, calls } = recordingGl();
    const tex = uploadGradingLutTexture(gl, 2, new Uint32Array(8));
    assert.ok(calls.some((c) => c[0] === "texImage3D" && c[3] === "RGBA8" && c[4] === 2 && c[5] === 2 && c[6] === 2));
    assert.equal(calls.filter((c) => c[0] === "texParameteri" && c[3] === "LINEAR").length, 2);
    assert.equal(calls.filter((c) => c[0] === "texParameteri" && c[3] === "CLAMP").length, 3);
    calls.length = 0;
    assert.equal(uploadGradingLutTexture(gl, 2, new Uint32Array(8), tex, true), tex);
    assert.ok(calls.some((c) => c[0] === "texSubImage3D"));
    assert.ok(!calls.some((c) => c[0] === "texImage3D"));

    // Direct uploadBakedArrayTexture and uploadBakedArrayAtlas allocate RGBA16F TEXTURE_2D_ARRAY and update in place.
    const arrCalls = [];
    const arrGl = new Proxy({
      TEXTURE0: 0, TEXTURE_2D_ARRAY: "ARRAY2D", RGBA16F: "RGBA16F", RGBA: "RGBA", FLOAT: "FLOAT",
      TEXTURE_MIN_FILTER: "MIN", TEXTURE_MAG_FILTER: "MAG", LINEAR: "LINEAR",
      TEXTURE_WRAP_S: "WRAP_S", TEXTURE_WRAP_T: "WRAP_T", CLAMP_TO_EDGE: "CLAMP",
      createTexture: () => ({ id: arrCalls.length }),
    }, {
      get(t, p) {
        if (p in t) return t[p];
        return (...a) => { arrCalls.push([p, ...a]); };
      },
    });
    const bTex = uploadBakedArrayTexture(arrGl, 2, 2, 2, new Float32Array(32));
    assert.ok(arrCalls.some((c) => c[0] === "texImage3D" && c[1] === "ARRAY2D" && c[3] === "RGBA16F"));
    assert.equal(uploadBakedArrayTexture(arrGl, 2, 2, 2, new Float32Array(32), bTex, true), bTex);
    assert.ok(arrCalls.some((c) => c[0] === "texSubImage3D" && c[1] === "ARRAY2D"));
    const firstAtlas = uploadBakedArrayAtlas(arrGl, null, { width: 2, height: 2, layers: 2, texels: new Float32Array(32) }, BAKED_ATLAS_UNIT);
    const sameAtlas = uploadBakedArrayAtlas(arrGl, firstAtlas, { width: 2, height: 2, layers: 2, texels: new Float32Array(32) }, BAKED_ATLAS_UNIT);
    assert.equal(sameAtlas.tex, firstAtlas.tex);
  });
});

describe("uploadCloudDetailTexture", () => {
  // Creates a LINEAR REPEAT RGBA8 3D texture for tileable cloud Worley erosion plus curl noise and refills in place.
  it("allocates linear repeating RGBA8 3D cloud detail texture and updates in place", () => {
    const { gl, calls } = recordingGl();
    const tex = uploadCloudDetailTexture(gl, 2, new Uint32Array(8));
    assert.ok(calls.some((c) => c[0] === "texImage3D" && c[3] === "RGBA8" && c[4] === 2 && c[5] === 2 && c[6] === 2));
    assert.equal(calls.filter((c) => c[0] === "texParameteri" && c[3] === "LINEAR").length, 2);
    assert.equal(calls.filter((c) => c[0] === "texParameteri" && c[3] === "REPEAT").length, 3);
    calls.length = 0;
    assert.equal(uploadCloudDetailTexture(gl, 2, new Uint32Array(8), tex, true), tex);
    assert.ok(calls.some((c) => c[0] === "texSubImage3D"));
    assert.ok(!calls.some((c) => c[0] === "texImage3D"));
  });
});

describe("createMipChainTexture probeGlCompressedFormats and createCompressedTexture", () => {
  // Uploads explicit RGBA8 mip levels and compressed BC3/ETC2/ASTC mip chains with TEXTURE_MAX_LEVEL clamping.
  it("uploads explicit RGBA8 mip chains probes compressed formats and uploads compressed mips", () => {
    const extMap = {
      WEBGL_compressed_texture_s3tc: { COMPRESSED_RGBA_S3TC_DXT5_EXT: 0x83f3 },
      WEBGL_compressed_texture_s3tc_srgb: { COMPRESSED_SRGB_ALPHA_S3TC_DXT5_EXT: 0x8c4f },
      WEBGL_compressed_texture_etc: { COMPRESSED_RGBA8_ETC2_EAC: 0x9278, COMPRESSED_SRGB8_ALPHA8_ETC2_EAC: 0x9279 },
      WEBGL_compressed_texture_astc: { COMPRESSED_RGBA_ASTC_4x4_KHR: 0x93b0, COMPRESSED_SRGB8_ALPHA8_ASTC_4x4_KHR: 0x93d0 },
      EXT_texture_filter_anisotropic: { TEXTURE_MAX_ANISOTROPY_EXT: 0x84fe },
    };
    const calls = [];
    const gl = new Proxy({
      TEXTURE_2D: "TEXTURE_2D", SRGB8_ALPHA8: "SRGB8_ALPHA8", RGBA8: "RGBA8", RGBA16F: "RGBA16F",
    RGBA: "RGBA", UNSIGNED_BYTE: "U8", HALF_FLOAT: "HALF_FLOAT",
      UNPACK_ALIGNMENT: "UNPACK_ALIGNMENT", TEXTURE_BASE_LEVEL: "BASE", TEXTURE_MAX_LEVEL: "MAX",
      TEXTURE_MIN_FILTER: "MIN", TEXTURE_MAG_FILTER: "MAG", LINEAR_MIPMAP_LINEAR: "LML", LINEAR: "LIN",
      TEXTURE_WRAP_S: "WS", TEXTURE_WRAP_T: "WT", REPEAT: "REP",
      getExtension: (name) => extMap[name] ?? null,
    }, {
      get(t, p) {
        if (p in t) return t[p];
        return (...a) => { calls.push([p, ...a]); return {}; };
      },
    });

    const probed = probeGlCompressedFormats(gl);
    assert.equal(probed.bc3, true);
    assert.equal(probed.etc2, true);
    assert.equal(probed.astc, true);

    createMipChainTexture(gl, [
      { width: 8, height: 8, data: new Uint8Array(256) },
      { width: 4, height: 4, data: new Uint8Array(64) },
    ], true);
    assert.equal(calls.filter((c) => c[0] === "texImage2D").length, 2);
    assert.ok(calls.some((c) => c[0] === "texParameteri" && c[2] === "MAX" && c[3] === 1));

    calls.length = 0;
    createCompressedTexture(gl, [
      { width: 8, height: 8, data: new Uint8Array(64) },
      { width: 4, height: 4, data: new Uint8Array(16) },
    ], "bc3", true);
    createCompressedTexture(gl, [{ width: 4, height: 4, data: new Uint8Array(16) }], "etc2", false);
    createCompressedTexture(gl, [{ width: 4, height: 4, data: new Uint8Array(16) }], "astc", false);
    assert.equal(calls.filter((c) => c[0] === "compressedTexImage2D").length, 4);
    assert.throws(
      () => createCompressedTexture(gl, [{ width: 4, height: 4, data: new Uint8Array(16) }], "unknown", false),
      /unsupported/,
    );
  });
});

describe("uploadHalfFloatTexture", () => {
  // Allocates a linear clamped RGBA16F texture on first call and updates via texSubImage2D when sameSize is true.
  it("allocates RGBA16F texture and refreshes in place with texSubImage2D", () => {
    const { gl, calls } = recordingGl();
    const pixels = new Uint16Array(4 * 2 * 4);
    const tex = uploadHalfFloatTexture(gl, 4, 2, pixels);
    assert.ok(calls.some((c) => c[0] === "texImage2D" && c[3] === "RGBA16F" && c[8] === "HALF_FLOAT"));
    assert.equal(calls.filter((c) => c[0] === "texParameteri" && c[3] === "LINEAR").length, 2);
    assert.equal(calls.filter((c) => c[0] === "texParameteri" && c[3] === "CLAMP").length, 2);

    calls.length = 0;
    const same = uploadHalfFloatTexture(gl, 4, 2, pixels, tex, true);
    assert.equal(same, tex);
    assert.ok(calls.some((c) => c[0] === "texSubImage2D" && c[5] === 4 && c[6] === 2 && c[8] === "HALF_FLOAT"));
    assert.ok(!calls.some((c) => c[0] === "texImage2D"));
  });
});

describe("replaceMeshGeometry", () => {
  // Replaces both vertex and index buffers with new topology sizes via DYNAMIC_DRAW and rejects invalid strides.
  it("replaces vertex and index buffers for variable topology and rejects bad counts", () => {
    const { gl, calls } = recordingGl();
    const m = createMesh(gl, new Float32Array(18), Uint32Array.of(0, 1, 2));
    assert.equal(m.indexCount, 3);
    assert.ok(m.ibo);
    calls.length = 0;

    const verts = new Float32Array(24);
    const indices = Uint32Array.of(0, 1, 2, 1, 3, 2);
    assert.equal(replaceMeshGeometry(gl, m, verts, indices), true);
    assert.equal(m.floats, 24);
    assert.equal(m.indexCount, 6);
    assert.deepEqual(calls, [
      ["bindVertexArray", m.vao],
      ["bindBuffer", "ARRAY", m.vbo],
      ["bufferData", "ARRAY", verts, "DYNAMIC"],
      ["bindBuffer", "ELEMENTS", m.ibo],
      ["bufferData", "ELEMENTS", indices, "DYNAMIC"],
      ["bindVertexArray", null],
    ]);

    calls.length = 0;
    assert.equal(replaceMeshGeometry(gl, null, verts, indices), false);
    assert.equal(replaceMeshGeometry(gl, m, new Float32Array(5), indices), false);
    assert.equal(replaceMeshGeometry(gl, m, verts, Uint32Array.of(0, 1)), false);
    assert.deepEqual(calls, []);
  });
});
