import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  CommandBufferError, INSTANCE_TRANSFORM_STRIDE, LIGHT_STRIDE, MAGIC, MAX_LIGHTS, TARGET_GI_SCENE, UNIFORMS, VERSION, VERTEX_STRIDE, decodeCommands,
} from "./command-decode.js";

const head = (op, len) => op | (len << 8);
const f = (x) => new Uint32Array(Float32Array.of(x).buffer)[0];
const words = (...cmds) => Uint32Array.from([MAGIC, VERSION, ...cmds.flat()]);

/** A SetLights command (opcode 13) carrying `n` lights whose first float is its index. */
const lights = (n) => {
  const payload = [];
  for (let i = 0; i < n; i++) payload.push(f(i), ...Array(LIGHT_STRIDE - 1).fill(0));
  return [head(13, n * LIGHT_STRIDE), ...payload];
};

describe("decodeCommands lights", () => {
  // One light decodes to a lights command with count 1 and its sixteen floats, as Rust packed them.
  it("decodes one light", () => {
    const [c] = decodeCommands(words(lights(1)));
    assert.equal(c.op, "lights");
    assert.equal(c.count, 1);
    assert.equal(c.value.length, LIGHT_STRIDE);
  });

  // Eight lights, the most the PBR shader holds, decode in order.
  it("decodes eight lights", () => {
    const [c] = decodeCommands(words(lights(MAX_LIGHTS)));
    assert.equal(c.count, 8);
    assert.equal(c.value[7 * LIGHT_STRIDE], 7);
  });

  // An empty light array is valid: a PBR frame lit only by ambient light.
  it("decodes zero lights", () => {
    assert.deepEqual(decodeCommands(words(lights(0))).map((c) => c.count), [0]);
  });

  // A ninth light is refused rather than silently dropped on the GPU, matching the Rust decoder.
  it("rejects a ninth light", () => {
    assert.throws(
      () => decodeCommands(words(lights(9))),
      (e) => e instanceof CommandBufferError && /9 lights at word 2; at most 8/.test(e.message),
    );
  });

  // A payload that is not a whole number of lights is refused as a bad length.
  it("rejects a partial light", () => {
    assert.throws(() => decodeCommands(words([head(13, 5), 0, 0, 0, 0, 0])), /bad length 5 for opcode 13/);
  });
});

describe("decodeCommands updateMesh", () => {
  // Opcode 21 carries a mesh id then whole vertices of six floats
  // (position and normal), decoded bit for bit as Rust wrote them.
  it("decodes a mesh id and its vertices", () => {
    const v = [0.5, -1.25, 2, 0, 1, 0];
    const [c] = decodeCommands(words([head(21, 1 + VERTEX_STRIDE), 4, ...v.map(f)]));
    assert.equal(c.op, "updateMesh");
    assert.equal(c.id, 4);
    assert.deepEqual(Array.from(c.vertices), v);
  });

  // Seven floats is not a whole vertex, and a missing mesh id is no
  // update at all: both are length errors, matching the Rust decoder.
  it("rejects partial vertices and a missing mesh id", () => {
    assert.throws(() => decodeCommands(words([head(21, 8), 4, ...Array(7).fill(0)])), /bad length 8 for opcode 21/);
    assert.throws(() => decodeCommands(words([head(21, 0)])), /bad length 0 for opcode 21/);
  });
});

describe("decodeCommands volume", () => {
  // BindVolume (opcode 22) carries one word, the id of the smoke volume the ray-marching shader samples.
  it("decodes a volume bind", () => {
    assert.deepEqual(decodeCommands(words([head(22, 1), 3])), [{ op: "volume", id: 3 }]);
  });

  // A volume bind without its id is refused, as the Rust decoder refuses it.
  it("rejects a volume bind with no id", () => {
    assert.throws(() => decodeCommands(words([head(22, 0)])), /bad length 0 for opcode 22/);
  });
});

describe("decodeCommands projector", () => {
  // BindProjector (opcode 23) carries one word, the id of the texture a
  // projector light throws, like the garden picture a camera obscura's
  // hole paints on its screen.
  it("decodes a projector bind", () => {
    assert.deepEqual(decodeCommands(words([head(23, 1), 0])), [{ op: "projector", id: 0 }]);
    assert.deepEqual(decodeCommands(words([head(23, 1), 7])), [{ op: "projector", id: 7 }]);
  });

  // A projector bind without its texture id, or with extra words, is
  // refused, as the Rust decoder refuses it.
  it("rejects a projector bind of the wrong length", () => {
    assert.throws(() => decodeCommands(words([head(23, 0)])), /bad length 0 for opcode 23/);
    assert.throws(() => decodeCommands(words([head(23, 2), 1, 2])), /bad length 2 for opcode 23/);
  });
});

describe("UNIFORMS indirect light slots", () => {
  // The irradiance probes add four uniform slots after the night-vision
  // stage's, in the order Rust numbers them (ProbeOrigin = 32 … Gi = 35 in
  // commands.rs): where the probe grid starts, how far apart its probes
  // are, how many there are per axis, and the screen-space passes'
  // settings.
  it("lists the probe GI surface cloud terrain atmosphere transmission and grass slots at 32 to 60", () => {
    assert.equal(UNIFORMS.length, 61);
    assert.deepEqual(UNIFORMS.slice(32), [
      "u_probeOrigin", "u_probeSpacing", "u_probeCounts", "u_gi", "u_attenuation", "u_coat", "u_sheen", "u_film", "u_subsurface", "u_parallax",
      "u_cloudLayer", "u_cloudWind", "u_cloudSun", "u_cloudLight", "u_cloudSky", "u_cloudShadow",
      "u_terrainRing", "u_terrainAtlas", "u_terrainHeight",
      "u_atmosRayleigh", "u_atmosAerosol", "u_atmosScale", "u_atmosSun", "u_atmosSunColor", "u_atmosSkyColor",
      "u_impostor", "u_transmissionDiffuse",
      "u_grassBounds", "u_grassParams",
    ]);
  });
});

describe("decodeCommands probes", () => {
  // UploadProbes, opcode 24, is width and height then width · height
  // RGBA floats, laid out as push_upload_probes writes them. A 2×1 atlas
  // carries 2 · 1 · 4 = 8 floats, so the payload is 2 + 8 = 10 words.
  it("decodes a probe atlas upload", () => {
    const texels = [0.5, 0.25, 0.125, 1, 2, 4, 8, 0];
    const [c] = decodeCommands(words([head(24, 10), 2, 1, ...texels.map(f)]));
    assert.equal(c.op, "probes");
    assert.equal(c.width, 2);
    assert.equal(c.height, 1);
    assert.deepEqual(Array.from(c.texels), texels);
  });

  // An upload is variable-sized and may sit between other commands: the
  // decoder steps over exactly its payload to reach the next command.
  it("decodes the command after a probe upload", () => {
    const cmds = decodeCommands(words([head(24, 6), 1, 1, f(1), f(2), f(3), f(4)], [head(22, 1), 7]));
    assert.deepEqual(cmds.map((c) => c.op), ["probes", "volume"]);
    assert.equal(cmds[1].id, 7);
  });

  // The texel count must match width × height × 4 exactly, and the size
  // words themselves must be there: anything else is a bad length,
  // matching the Rust decoder rather than reading past the atlas.
  it("rejects a probe upload whose texels do not fit its size", () => {
    assert.throws(() => decodeCommands(words([head(24, 9), 2, 1, ...Array(7).fill(0)])), /bad length 9 for opcode 24/);
    assert.throws(() => decodeCommands(words([head(24, 11), 2, 1, ...Array(9).fill(0)])), /bad length 11 for opcode 24/);
    assert.throws(() => decodeCommands(words([head(24, 1), 0])), /bad length 1 for opcode 24/);
    assert.throws(() => decodeCommands(words([head(24, 0)])), /bad length 0 for opcode 24/);
  });

  // A zero-sized atlas is just its two size words; it decodes to no
  // texels rather than being refused.
  it("decodes an empty atlas", () => {
    const [c] = decodeCommands(words([head(24, 2), 0, 0]));
    assert.equal(c.texels.length, 0);
  });
});

describe("decodeCommands GI scene target", () => {
  // Format 4 is a scene target that also keeps a surface image and an
  // indirect light image for the screen-space passes; format 5 does not
  // exist and is refused by name.
  it("accepts the GI scene format and refuses the next one", () => {
    assert.equal(TARGET_GI_SCENE, 4);
    assert.deepEqual(decodeCommands(words([head(15, 4), 0, 64, 32, 4])), [
      { op: "target", id: 0, width: 64, height: 32, format: TARGET_GI_SCENE },
    ]);
    assert.throws(() => decodeCommands(words([head(15, 4), 0, 1, 1, 5])), /unknown target format 5/);
  });
});

describe("decodeCommands cull", () => {
  // SetCull (opcode 25) carries one mode word: 0 = back, 1 = front, 2 = none.
  it("decodes back front and disabled culling modes", () => {
    assert.deepEqual(
      decodeCommands(words([head(25, 1), 0], [head(25, 1), 1], [head(25, 1), 2])),
      [{ op: "cull", mode: 0 }, { op: "cull", mode: 1 }, { op: "cull", mode: 2 }],
    );
  });

  // Invalid culling modes and wrong payload lengths are refused, matching Rust.
  it("rejects unknown cull mode and wrong payload length", () => {
    assert.throws(() => decodeCommands(words([head(25, 1), 3])), /unknown cull mode 3/);
    assert.throws(() => decodeCommands(words([head(25, 0)])), /bad length 0 for opcode 25/);
  });
});

describe("decodeCommands lut", () => {
  // BindLut (opcode 26) carries one word, the texture id of the 32x32 multiscatter E_ss LUT.
  it("decodes a LUT bind and rejects bad lengths", () => {
    assert.deepEqual(decodeCommands(words([head(26, 1), 0])), [{ op: "lut", id: 0 }]);
    assert.deepEqual(decodeCommands(words([head(26, 1), 5])), [{ op: "lut", id: 5 }]);
    assert.throws(() => decodeCommands(words([head(26, 0)])), /bad length 0 for opcode 26/);
    assert.throws(() => decodeCommands(words([head(26, 2), 1, 2])), /bad length 2 for opcode 26/);
  });
});

describe("decodeCommands fresnelLut", () => {
  // BindFresnelLut (opcode 27) carries one word, the texture id of a spectral metal or thin-film LUT.
  it("decodes a Fresnel LUT bind and rejects bad lengths", () => {
    assert.deepEqual(decodeCommands(words([head(27, 1), 0])), [{ op: "fresnelLut", id: 0 }]);
    assert.deepEqual(decodeCommands(words([head(27, 1), 3])), [{ op: "fresnelLut", id: 3 }]);
    assert.throws(() => decodeCommands(words([head(27, 0)])), /bad length 0 for opcode 27/);
    assert.throws(() => decodeCommands(words([head(27, 2), 1, 2])), /bad length 2 for opcode 27/);
  });
});

describe("decodeCommands heightMap", () => {
  // BindHeightMap (opcode 28) carries one word, the texture id of a linear height map for parallax occlusion mapping.
  it("decodes a height map bind and rejects bad lengths", () => {
    assert.deepEqual(decodeCommands(words([head(28, 1), 0])), [{ op: "heightMap", id: 0 }]);
    assert.deepEqual(decodeCommands(words([head(28, 1), 6])), [{ op: "heightMap", id: 6 }]);
    assert.throws(() => decodeCommands(words([head(28, 0)])), /bad length 0 for opcode 28/);
    assert.throws(() => decodeCommands(words([head(28, 2), 1, 2])), /bad length 2 for opcode 28/);
  });
});

describe("decodeCommands cloudShadow", () => {
  // BindCloudShadow (opcode 29) carries one word, the render target id of the 2D cloud shadow transmittance map.
  it("decodes a cloud shadow target bind and rejects bad lengths", () => {
    assert.deepEqual(decodeCommands(words([head(29, 1), 34])), [{ op: "cloudShadow", target: 34 }]);
    assert.throws(() => decodeCommands(words([head(29, 0)])), /bad length 0 for opcode 29/);
    assert.throws(() => decodeCommands(words([head(29, 2), 1, 2])), /bad length 2 for opcode 29/);
  });
});

describe("decodeCommands instancedXform", () => {
  // DrawInstancedTransforms (opcode 30) carries index count then 12 floats per instance transform.
  it("decodes per-instance transforms and rejects partial strides", () => {
    const xform = [1, 2, 3, 1.5, 0, 0, 0, 1, 0.75, 0.5, 0.25, 1];
    assert.equal(xform.length, INSTANCE_TRANSFORM_STRIDE);
    const [c] = decodeCommands(words([head(30, 1 + INSTANCE_TRANSFORM_STRIDE), 24, ...xform.map(f)]));
    assert.equal(c.op, "instancedXform");
    assert.equal(c.count, 24);
    assert.deepEqual(Array.from(c.transforms), xform);
    assert.throws(() => decodeCommands(words([head(30, 0)])), /bad length 0 for opcode 30/);
    assert.throws(() => decodeCommands(words([head(30, 6), 24, 0, 0, 0, 0, 0])), /bad length 6 for opcode 30/);
  });
});

describe("decodeCommands terrain", () => {
  // UploadTerrain (opcode 31) carries width, height and width * height packed RGBA8 u32 texels.
  it("decodes a terrain height atlas and rejects mismatched texel counts", () => {
    const texels = [0xff000012, 0xff000034, 0xff000056, 0xff000078];
    const [c] = decodeCommands(words([head(31, 6), 2, 2, ...texels]));
    assert.equal(c.op, "terrain");
    assert.equal(c.width, 2);
    assert.equal(c.height, 2);
    assert.deepEqual(Array.from(c.texels), texels);
    assert.throws(() => decodeCommands(words([head(31, 1), 2])), /bad length 1 for opcode 31/);
    assert.throws(() => decodeCommands(words([head(31, 5), 2, 2, 1, 2, 3])), /bad length 5 for opcode 31/);
  });
});

describe("decodeCommands grass", () => {
  // UploadGrass (opcode 32) carries width, height and width * height packed RGBA8 u32 bend texels.
  it("decodes a grass bend atlas and rejects mismatched texel counts", () => {
    const texels = [0xff008080, 0xff209080, 0xff40a080, 0xff60b080];
    const [c] = decodeCommands(words([head(32, 6), 2, 2, ...texels]));
    assert.equal(c.op, "grass");
    assert.equal(c.width, 2);
    assert.equal(c.height, 2);
    assert.deepEqual(Array.from(c.texels), texels);
    assert.throws(() => decodeCommands(words([head(32, 1), 2])), /bad length 1 for opcode 32/);
    assert.throws(() => decodeCommands(words([head(32, 5), 2, 2, 1, 2, 3])), /bad length 5 for opcode 32/);
  });
});
