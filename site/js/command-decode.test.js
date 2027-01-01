import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  CommandBufferError, F32_UNIFORM_SLOTS, INSTANCE_TRANSFORM_STRIDE, LIGHT_SPECTRAL_STRIDE, LIGHT_STRIDE, MAGIC, MAT4_UNIFORM_SLOTS, MAX_LIGHTS, TARGET_GI_SCENE, UNIFORMS, VERSION, VERTEX_STRIDE,
  decodeCommands, forEachCommand, forEachValidatedCommand, validateCommandStream,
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

describe("decodeCommands lightSpectra", () => {
  const spectra = (n) => {
    const payload = [];
    for (let i = 0; i < n; i++) payload.push(f(i + 0.5), ...Array(LIGHT_SPECTRAL_STRIDE - 1).fill(0));
    return [head(51, n * LIGHT_SPECTRAL_STRIDE), ...payload];
  };

  // Opcode 51 decodes zero, one, and up to MAX_LIGHTS 8-band light spectra.
  it("decodes zero one and eight light spectra", () => {
    assert.deepEqual(decodeCommands(words(spectra(0))).map((c) => c.count), [0]);
    const [one] = decodeCommands(words(spectra(1)));
    assert.equal(one.op, "lightSpectra");
    assert.equal(one.count, 1);
    assert.equal(one.value.length, LIGHT_SPECTRAL_STRIDE);
    assert.equal(one.value[0], 0.5);

    const [eight] = decodeCommands(words(spectra(MAX_LIGHTS)));
    assert.equal(eight.count, 8);
    assert.equal(eight.value[7 * LIGHT_SPECTRAL_STRIDE], 7.5);
  });

  // More than MAX_LIGHTS spectra or a non-multiple-of-8 payload is rejected.
  it("rejects nine light spectra and partial band payloads", () => {
    assert.throws(
      () => decodeCommands(words(spectra(9))),
      (e) => e instanceof CommandBufferError && /9 light spectra at word 2; at most 8/.test(e.message),
    );
    assert.throws(
      () => decodeCommands(words([head(51, 5), 0, 0, 0, 0, 0])),
      /bad length 5 for opcode 51/,
    );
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
  // The irradiance probes, surface, cloud, terrain, atmosphere, transmission,
  // grass, snow, ocean, sky IBL, lighting LUT, contact-shadow, camera, triplanar,
  // shadow-cascade, baked-lighting, reflection-probe, surface-weather, foliage, lod-fade,
  // camera-glare, air-froxel, caustic-map, wear, and spectral slots follow in the exact
  // order Rust numbers them in commands.rs.
  it("lists the indirect surface camera shadow cascade baked reflection probe weather foliage lod fade camera glare air froxel caustic map wear and spectral slots at 32 to 129", () => {
    assert.equal(UNIFORMS.length, 130);
    assert.deepEqual(UNIFORMS.slice(32), [
      "u_probeOrigin", "u_probeSpacing", "u_probeCounts", "u_gi", "u_attenuation", "u_coat", "u_sheen", "u_film", "u_subsurface", "u_parallax",
      "u_cloudLayer", "u_cloudWind", "u_cloudSun", "u_cloudLight", "u_cloudSky", "u_cloudShadow",
      "u_terrainRing", "u_terrainAtlas", "u_terrainHeight",
      "u_atmosRayleigh", "u_atmosAerosol", "u_atmosScale", "u_atmosSun", "u_atmosSunColor", "u_atmosSkyColor",
      "u_impostor", "u_transmissionDiffuse",
      "u_grassBounds", "u_grassParams",
      "u_snow",
      "u_oceanCascade", "u_oceanScale", "u_oceanWater",
      "u_skySh0", "u_skySh1", "u_skySh2", "u_skySh3", "u_skySh4", "u_skySh5", "u_skySh6",
      "u_skyIblParams", "u_lightLutParams", "u_contactShadow",
      "u_cameraDof", "u_cameraMotion", "u_cameraLens", "u_cameraGrade",
      "u_triplanar",
      "u_shadowFrame", "u_shadowCascadeMat1", "u_shadowCascadeMat2", "u_shadowCascadeSplits", "u_shadowCascadeTexels", "u_shadowCascadeDir",
      "u_bakedParams", "u_bakedReflPos", "u_bakedBoxMin", "u_bakedBoxMax",
      "u_bakedVolOrigin", "u_bakedVolSpacing", "u_bakedVolCounts",
      "u_bakedWeight0", "u_bakedWeight1", "u_bakedWeight2", "u_bakedWeight3",
      "u_bakedWeight4", "u_bakedWeight5", "u_bakedWeight6", "u_bakedWeight7",
      "u_cloudCoverage",
      "u_surfaceDetail",
      "u_reflProbeParams",
      "u_reflProbePos0", "u_reflProbePos1", "u_reflProbePos2", "u_reflProbePos3",
      "u_reflProbeMin0", "u_reflProbeMin1", "u_reflProbeMin2", "u_reflProbeMin3",
      "u_reflProbeMax0", "u_reflProbeMax1", "u_reflProbeMax2", "u_reflProbeMax3",
      "u_weatherSurface", "u_weatherSnow", "u_weatherAnim", "u_glassRain", "u_foliage", "u_lodFade", "u_cameraGlare", "u_airFroxel", "u_airTemporal", "u_causticMap",
      "u_wearBare", "u_wearTint",
      "u_spectralLo", "u_spectralHi",
    ]);
  });

  // Decodes mat4 and f32 uniform commands for every shared slot in MAT4_UNIFORM_SLOTS and F32_UNIFORM_SLOTS.
  it("decodes mat4 and f32 uniform commands across every MAT4_UNIFORM_SLOTS and F32_UNIFORM_SLOTS entry", () => {
    assert.equal(Object.isFrozen(MAT4_UNIFORM_SLOTS), true);
    assert.equal(Object.isFrozen(F32_UNIFORM_SLOTS), true);
    const matWords = Array.from({ length: 16 }, (_, i) => f(i + 1));
    const encoded = [
      ...MAT4_UNIFORM_SLOTS.map((slot) => [head(4, 17), slot, ...matWords]),
      ...F32_UNIFORM_SLOTS.map((slot) => [head(6, 2), slot, f(slot + 0.25)]),
    ];
    const decoded = decodeCommands(words(...encoded));
    const decodedMat4Slots = decoded.filter((c) => c.op === "mat4").map((c) => c.slot);
    const decodedF32Slots = decoded.filter((c) => c.op === "f32").map((c) => c.slot);
    assert.deepEqual(decodedMat4Slots, [0, 1, 14, 15, 16, 17, 23, 24, 81, 82, 125]);
    assert.deepEqual(decodedF32Slots, [6, 7, 9, 10, 13, 41, 58, 80]);
    assert.equal(UNIFORMS[decodedMat4Slots.at(-1)], "u_causticMap");
    assert.equal(UNIFORMS[decodedF32Slots[5]], "u_parallax");
    const mat4Set = new Set(decodedMat4Slots);
    for (const s of decodedF32Slots) {
      assert.equal(mat4Set.has(s), false, `slot ${s} cannot be both mat4 and f32`);
    }
    for (const list of [decodedMat4Slots, decodedF32Slots]) {
      for (let i = 0; i < list.length; i++) {
        assert.ok(list[i] >= 0 && list[i] < UNIFORMS.length);
        if (i > 0) assert.ok(list[i] > list[i - 1]);
      }
    }
  });

  // BuildCausticMap opcode 48 and BindCausticMap opcode 49 roundtrip and reject bad lengths.
  it("decodes opcodes 48 and 49 caustic map commands and rejects bad lengths", () => {
    const frameMat = [1, 0, 0, -0.5, 0, 1, 0, -0.5, 0, 1, 0, 3, 1, 512, 2, 2];
    const cmds = decodeCommands(words([
      head(48, 22), 31, 512, 1, 0, 0x55667788, 0x11223344, ...frameMat.map(f),
      head(49, 2), 31, 1,
    ]));
    assert.equal(cmds.length, 2);
    assert.equal(cmds[0].op, "buildCausticMap");
    assert.equal(cmds[0].target, 31);
    assert.equal(cmds[0].resolution, 512);
    assert.equal(cmds[0].photonsPerTexel, 1);
    assert.equal(cmds[0].seed, 0);
    assert.equal(cmds[0].revisionLo, 0x55667788);
    assert.equal(cmds[0].revisionHi, 0x11223344);
    assert.deepEqual(Array.from(cmds[0].frameMat), frameMat);
    assert.deepEqual(cmds[1], { op: "bindCausticMap", target: 31, slot: 1 });
    assert.throws(() => decodeCommands(words([head(48, 21), ...Array(21).fill(0)])), /bad length 21 for opcode 48/);
    assert.throws(() => decodeCommands(words([head(49, 1), 0])), /bad length 1 for opcode 49/);
    assert.throws(() => decodeCommands(words([head(49, 2), 31, 2])), /unknown caustic slot 2/);
  });

  // UploadReflectionProbes opcode 40 carries width, height, and width*height*4 floats.
  it("decodes opcode 40 reflection probe uploads and rejects mismatched lengths", () => {
    const texels = [1, 2, 3, 1, 4, 5, 6, 1];
    const [cmd] = decodeCommands(words([head(40, 10), 2, 1, ...texels.map(f)]));
    assert.equal(cmd.op, "reflProbes");
    assert.equal(cmd.width, 2);
    assert.equal(cmd.height, 1);
    assert.deepEqual(Array.from(cmd.texels), texels);
    assert.throws(() => decodeCommands(words([head(40, 9), 2, 1, ...Array(7).fill(0)])), /bad length 9 for opcode 40/);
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

describe("decodeCommands skyIbl and lightLut", () => {
  // UploadSkyIbl opcode 33 and UploadLightLut opcode 34 carry width, height and width * height * 4 RGBA floats.
  it("decodes sky IBL and light LUT uploads and rejects mismatched float counts", () => {
    const texels = [0.25, 0.5, 0.75, 1, 1.5, 2.5, 3.5, 1];
    const [sky] = decodeCommands(words([head(33, 10), 2, 1, ...texels.map(f)]));
    assert.equal(sky.op, "skyIbl");
    assert.equal(sky.width, 2);
    assert.equal(sky.height, 1);
    assert.deepEqual(Array.from(sky.texels), texels);

    const [lut] = decodeCommands(words([head(34, 10), 1, 2, ...texels.map(f)]));
    assert.equal(lut.op, "lightLut");
    assert.equal(lut.width, 1);
    assert.equal(lut.height, 2);
    assert.deepEqual(Array.from(lut.texels), texels);

    for (const op of [33, 34]) {
      assert.throws(() => decodeCommands(words([head(op, 1), 2])), new RegExp(`bad length 1 for opcode ${op}`));
      assert.throws(() => decodeCommands(words([head(op, 5), 2, 1, 0, 0, 0])), new RegExp(`bad length 5 for opcode ${op}`));
    }
  });
});

describe("decodeCommands gradingLut", () => {
  // UploadGradingLut (opcode 35) carries cube side size and size^3 packed RGBA8 u32 texels.
  it("decodes a 3D grading LUT cube and rejects mismatched texel counts", () => {
    const texels = [1, 2, 3, 4, 5, 6, 7, 8];
    const [c] = decodeCommands(words([head(35, 9), 2, ...texels]));
    assert.equal(c.op, "gradingLut");
    assert.equal(c.size, 2);
    assert.deepEqual(Array.from(c.texels), texels);
    assert.throws(() => decodeCommands(words([head(35, 0)])), /bad length 0 for opcode 35/);
    assert.throws(() => decodeCommands(words([head(35, 5), 2, 1, 2, 3, 4])), /bad length 5 for opcode 35/);
  });
});

describe("decodeCommands viewportRect", () => {
  // ViewportRect opcode 36 carries x, y, width, height sub-viewport coordinates for shadow cascade quadrants.
  it("decodes a sub-viewport rectangle and rejects bad lengths", () => {
    assert.deepEqual(decodeCommands(words([head(36, 4), 1024, 0, 1024, 1024])), [
      { op: "viewportRect", x: 1024, y: 0, width: 1024, height: 1024 },
    ]);
    assert.throws(() => decodeCommands(words([head(36, 3), 0, 0, 1024])), /bad length 3 for opcode 36/);
  });
});

describe("decodeCommands shadowLayer", () => {
  // BindShadowLayer (opcode 37) carries the shadow-array target id and a layer index in 0..4.
  it("decodes a shadow layer bind and rejects out-of-range layers or bad lengths", () => {
    assert.deepEqual(decodeCommands(words([head(37, 2), 20, 0])), [{ op: "shadowLayer", target: 20, layer: 0 }]);
    assert.deepEqual(decodeCommands(words([head(37, 2), 20, 3])), [{ op: "shadowLayer", target: 20, layer: 3 }]);
    assert.throws(() => decodeCommands(words([head(37, 2), 20, 4])), /shadow layer 4/);
    assert.throws(() => decodeCommands(words([head(37, 1), 20])), /bad length 1 for opcode 37/);
    assert.throws(() => decodeCommands(words([head(37, 3), 20, 0, 1])), /bad length 3 for opcode 37/);
  });
});

describe("decodeCommands bakedAtlas", () => {
  // UploadBakedAtlas opcode 38 carries width, height, layers and width * height * layers * 4 RGBA floats.
  it("decodes a baked lighting 2D array atlas and rejects mismatched lengths", () => {
    const texels = [1, 2, 3, 4, 5, 6, 7, 8];
    const [c] = decodeCommands(words([head(38, 11), 1, 1, 2, ...texels.map(f)]));
    assert.equal(c.op, "bakedAtlas");
    assert.equal(c.width, 1);
    assert.equal(c.height, 1);
    assert.equal(c.layers, 2);
    assert.deepEqual(Array.from(c.texels), texels);
    assert.throws(() => decodeCommands(words([head(38, 2), 1, 1])), /bad length 2 for opcode 38/);
    assert.throws(() => decodeCommands(words([head(38, 7), 1, 1, 2, 0, 0, 0, 0])), /bad length 7 for opcode 38/);
  });
});

describe("decodeCommands cloudDetail", () => {
  // UploadCloudDetail opcode 39 carries cube side size and size^3 packed RGBA8 u32 texels.
  it("decodes a 3D cloud detail cube and rejects mismatched texel counts", () => {
    const texels = [0x80808011, 2, 3, 4, 5, 6, 7, 8];
    const [c] = decodeCommands(words([head(39, 9), 2, ...texels]));
    assert.equal(c.op, "cloudDetail");
    assert.equal(c.size, 2);
    assert.deepEqual(Array.from(c.texels), texels);
    assert.throws(() => decodeCommands(words([head(39, 0)])), /bad length 0 for opcode 39/);
    assert.throws(() => decodeCommands(words([head(39, 5), 2, 1, 2, 3, 4])), /bad length 5 for opcode 39/);
  });
});

describe("decodeCommands uploadTexture", () => {
  // UploadTexture opcode 41 carries id, width, height, srgb flag and width * height packed little-endian RGBA8 words.
  it("decodes srgb and linear uploadTexture payloads into RGBA8 byte views", () => {
    const cmds = decodeCommands(words(
      [head(41, 6), 3, 2, 1, 1, 0x44332211, 0xddccbbaa],
      [head(41, 5), 7, 1, 1, 0, 0xff808001],
      [head(14, 3), 3, 7, 0xffffffff],
    ));
    assert.equal(cmds.length, 3);
    assert.equal(cmds[0].op, "uploadTexture");
    assert.equal(cmds[0].id, 3);
    assert.equal(cmds[0].width, 2);
    assert.equal(cmds[0].height, 1);
    assert.equal(cmds[0].srgb, true);
    assert.ok(cmds[0].pixels instanceof Uint8Array);
    assert.deepEqual(Array.from(cmds[0].pixels), [0x11, 0x22, 0x33, 0x44, 0xaa, 0xbb, 0xcc, 0xdd]);

    assert.equal(cmds[1].op, "uploadTexture");
    assert.equal(cmds[1].id, 7);
    assert.equal(cmds[1].width, 1);
    assert.equal(cmds[1].height, 1);
    assert.equal(cmds[1].srgb, false);
    assert.deepEqual(Array.from(cmds[1].pixels), [0x01, 0x80, 0x80, 0xff]);
    assert.deepEqual(cmds[2], { op: "textures", ids: [3, 7, 0xffffffff] });
  });

  // Opcode 41 rejects truncated headers, zero dimensions, mismatched texel counts and srgb values above 1.
  it("rejects uploadTexture payloads with bad length zero dimensions or invalid srgb flag", () => {
    assert.throws(() => decodeCommands(words([head(41, 0)])), /bad length 0 for opcode 41/);
    assert.throws(() => decodeCommands(words([head(41, 3), 0, 1, 1])), /bad length 3 for opcode 41/);
    assert.throws(() => decodeCommands(words([head(41, 4), 0, 0, 1, 1])), /bad length 4 for opcode 41/);
    assert.throws(() => decodeCommands(words([head(41, 4), 0, 1, 0, 0])), /bad length 4 for opcode 41/);
    assert.throws(() => decodeCommands(words([head(41, 5), 0, 2, 1, 1, 0xff0000ff])), /bad length 5 for opcode 41/);
    assert.throws(() => decodeCommands(words([head(41, 7), 0, 2, 1, 0, 1, 2, 3])), /bad length 7 for opcode 41/);
    assert.throws(
      () => decodeCommands(words([head(41, 5), 0, 1, 1, 2, 0xff0000ff])),
      (e) => e instanceof CommandBufferError && /bad srgb flag 2 at word 2/.test(e.message),
    );
  });
});

describe("validateCommandStream forEachCommand and forEachValidatedCommand", () => {
  // Validates headers and payloads without per-command allocations and returns a shared Float32Array view.
  it("validates streams returns shared float view and rejects malformed buffers", () => {
    const buf = words(
      [head(2, 2), 640, 400],
      [head(5, 5), 2, f(0.25), f(0.5), f(0.75), f(1.0)],
      [head(8, 2), 36, 0],
    );
    const collectValidated = (input) => {
      const out = [];
      const view = validateCommandStream(input, (op, w, fl, p, len) => {
        assert.equal(w, input);
        assert.equal(fl.buffer, input.buffer);
        out.push([op, p, len, op === 5 ? fl[p + 1] : w[p]]);
      });
      return { view, out };
    };
    const { view: f32, out: seen } = collectValidated(buf);
    assert.equal(f32.buffer, buf.buffer);
    assert.equal(f32[7], 0.25);
    assert.deepEqual(seen, [[2, 3, 2, 640], [5, 6, 5, 0.25], [8, 12, 2, 36]]);

    // Works without a callback as pure validation.
    const f32Only = validateCommandStream(buf);
    assert.equal(f32Only.length, buf.length);

    // Rejects bad headers, unknown opcodes, wrong lengths, and truncated payloads.
    assert.throws(() => validateCommandStream(Uint32Array.of(MAGIC)), CommandBufferError);
    assert.throws(() => validateCommandStream(words([head(99, 0)])), /unknown opcode 99/);
    assert.throws(() => validateCommandStream(words([head(2, 3), 1, 2, 3])), /bad length 3 for opcode 2/);
    assert.throws(() => validateCommandStream(words([head(1, 4), 0, 0])), /truncated command/);
  });

  // Streams validated commands via forEachCommand and forEachValidatedCommand with zero typed-array slice allocations.
  it("streams commands via forEachCommand and forEachValidatedCommand with zero slices", () => {
    const mat = Array.from({ length: 16 }, (_, i) => f(i + 1));
    const buf = words(
      [head(4, 17), 1, ...mat],
      [head(5, 5), 2, f(1), f(2), f(3), f(4)],
      lights(2),
      [head(8, 2), 12, 6],
    );
    const runStreaming = (input) => {
      const origSlice = Float32Array.prototype.slice;
      let sliceCalls = 0;
      Float32Array.prototype.slice = function patchedSlice(...args) {
        sliceCalls += 1;
        return origSlice.apply(this, args);
      };
      const first = [];
      const second = [];
      try {
        forEachCommand(input, (op, _w, _f, _p, len) => first.push([op, len]));
        const f32 = validateCommandStream(input);
        forEachValidatedCommand(input, f32, (op, _w, _f, _p, len) => second.push([op, len]));
      } finally {
        Float32Array.prototype.slice = origSlice;
      }
      return { sliceCalls, first, second };
    };
    const res = runStreaming(buf);
    assert.equal(res.sliceCalls, 0);
    assert.deepEqual(res.first, [[4, 17], [5, 5], [13, 32], [8, 2]]);
    assert.deepEqual(res.second, res.first);
  });
});

describe("decodeCommands bonePalette", () => {
  // Opcode 42 SetBonePalette carries 16 column-major floats per bone up to 32 bones.
  it("decodes bone palette matrices and validates bone count bounds", () => {
    const idMat = [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 2, 3, 4, 1].map(f);
    const buf = words([head(42, 16), ...idMat]);
    const [cmd] = decodeCommands(buf);
    assert.equal(cmd.op, "bonePalette");
    assert.equal(cmd.count, 1);
    assert.equal(cmd.matrices.length, 16);
    assert.equal(cmd.matrices[12], 2);
    assert.equal(cmd.matrices[13], 3);
    assert.equal(cmd.matrices[14], 4);

    // Rejects zero bones, >32 bones, and non-multiple-of-16 payload lengths.
    assert.throws(() => decodeCommands(words([head(42, 0)])), /bad length 0 for opcode 42/);
    assert.throws(() => decodeCommands(words([head(42, 33 * 16), ...Array(33 * 16).fill(0)])), /33 bones at word 2; at most 32/);
    assert.throws(() => decodeCommands(words([head(42, 15), ...idMat.slice(0, 15)])), /bad length 15 for opcode 42/);
  });
});

describe("decodeCommands static segments and frustum culling", () => {
  // Decodes opcodes 43 through 47 for segment begin end replay frustum cull and draw bounds bit-identically.
  it("decodes static segment and cull opcodes 43 to 47", () => {
    const planes = [
      1, 0, 0, 2.5,
      -1, 0, 0, 2.5,
      0, 1, 0, 1.5,
      0, -1, 0, 3.0,
      0, 0, 1, 0.25,
      0, 0, -1, 50.0,
    ];
    const buf = words(
      [head(46, 25), 7, ...planes.map(f)],
      [head(43, 3), 7, 0x9abcdef0, 0x12345678],
      [head(47, 6), f(-1.5), f(0), f(-2.25), f(1.5), f(2.75), f(2.25)],
      [head(8, 2), 36, 0],
      [head(44, 0)],
      [head(45, 3), 7, 0x9abcdef0, 0x12345678],
    );
    const cmds = decodeCommands(buf);
    assert.equal(cmds.length, 6);
    assert.equal(cmds[0].op, "cullSegment");
    assert.equal(cmds[0].id, 7);
    assert.deepEqual(Array.from(cmds[0].planes), planes);
    assert.deepEqual(cmds[1], { op: "beginSegment", id: 7, hashLo: 0x9abcdef0, hashHi: 0x12345678 });
    assert.deepEqual(cmds[2], { op: "drawBounds", min: [-1.5, 0, -2.25], max: [1.5, 2.75, 2.25] });
    assert.deepEqual(cmds[3], { op: "draw", count: 36, first: 0 });
    assert.deepEqual(cmds[4], { op: "endSegment" });
    assert.deepEqual(cmds[5], { op: "replaySegment", id: 7, hashLo: 0x9abcdef0, hashHi: 0x12345678 });

    // Streaming validator accepts the exact same word buffer and visits every opcode in order.
    const collectStreamOps = (stream) => {
      const seen = [];
      validateCommandStream(stream, (op) => seen.push(op));
      return seen;
    };
    const f32View = validateCommandStream(buf);
    assert.equal(f32View.length, buf.length);
    assert.deepEqual(collectStreamOps(buf), [46, 43, 47, 8, 44, 45]);
  });

  // Rejects malformed payload lengths for opcodes 43 through 47 matching the Rust decoder.
  it("rejects malformed lengths for segment and cull opcodes", () => {
    assert.throws(() => decodeCommands(words([head(43, 2), 0, 0])), /bad length 2 for opcode 43/);
    assert.throws(() => decodeCommands(words([head(44, 1), 0])), /bad length 1 for opcode 44/);
    assert.throws(() => decodeCommands(words([head(45, 4), 0, 0, 0, 0])), /bad length 4 for opcode 45/);
    assert.throws(() => decodeCommands(words([head(46, 24), ...Array(24).fill(0)])), /bad length 24 for opcode 46/);
    assert.throws(() => decodeCommands(words([head(47, 5), 0, 0, 0, 0, 0])), /bad length 5 for opcode 47/);
  });
});

describe("decodeCommands replaceMesh", () => {
  // Decodes opcode 50 ReplaceMesh payloads with variable vertex and index counts and validates stream integrity.
  it("decodes opcode 50 replaceMesh payloads and rejects malformed lengths", () => {
    const verts = [
      0, 0, 0, 0, 1, 0,
      1, 0, 0, 0, 1, 0,
      0, 0, 1, 0, 1, 0,
    ];
    const indices = [0, 1, 2];
    const buf = words(
      [head(50, 2 + verts.length + indices.length), 3, verts.length, ...verts.map(f), ...indices],
      [head(50, 2), 4, 0],
    );
    const cmds = decodeCommands(buf);
    assert.equal(cmds.length, 2);
    assert.equal(cmds[0].op, "replaceMesh");
    assert.equal(cmds[0].id, 3);
    assert.deepEqual(Array.from(cmds[0].vertices), verts);
    assert.deepEqual(Array.from(cmds[0].indices), indices);
    assert.equal(cmds[1].op, "replaceMesh");
    assert.equal(cmds[1].id, 4);
    assert.equal(cmds[1].vertices.length, 0);
    assert.equal(cmds[1].indices.length, 0);

    const collectStreamOps = (stream) => {
      const seen = [];
      validateCommandStream(stream, (op) => seen.push(op));
      return seen;
    };
    assert.deepEqual(collectStreamOps(buf), [50, 50]);

    // Fewer than 2 header words, unaligned vertex stride, vlen overflow, or unaligned index count.
    assert.throws(() => decodeCommands(words([head(50, 1), 3])), /bad length 1 for opcode 50/);
    assert.throws(() => decodeCommands(words([head(50, 5), 3, 3, 0, 0, 0])), /bad length 5 for opcode 50/);
    assert.throws(() => decodeCommands(words([head(50, 2), 3, 6])), /bad length 2 for opcode 50/);
    assert.throws(() => decodeCommands(words([head(50, 4), 3, 0, 0, 1])), /bad length 4 for opcode 50/);
  });
});
