// Unit tests for site/js/webgpu-photo-caustics.js: WGPT caustic frame fitting,
// neutral binding fallback, photo caustic engine creation, bind-group entries,
// and progressive caustic pass dispatch.

import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  buildPhotoBindGroupEntries,
  createNeutralCausticBinding,
  createPhotoCausticEngine,
  fitCausticFrameFromWgpt,
  stepPhotoCausticPass,
} from "./webgpu-photo-caustics.js";
import {
  PARAMS_BYTE_LENGTH,
  SCENE_BIN_MAGIC,
  SCENE_BIN_VERSION,
  buildParamsUniformBuffer,
  combineLutSections,
  parseSceneBinHeader,
} from "./webgpu-photo-layout.js";

function makeWgptWithSunAndGlass({ includeSun = true, includeGlass = true } = {}) {
  const bvhOff = 96;
  const triOff = 128;
  const matOff = 240;
  const lightOff = 368;
  const areaOff = 448;
  const fresnelOff = 464;
  const essOff = 480;
  const iesOff = 496;
  const totalBytes = 512;

  const buf = new ArrayBuffer(totalBytes);
  const hdr = new Uint32Array(buf, 0, 24);
  hdr[0] = SCENE_BIN_MAGIC;
  hdr[1] = SCENE_BIN_VERSION;
  hdr[2] = 1;
  hdr[3] = 1;
  hdr[4] = 1;
  hdr[5] = includeSun ? 1 : 0;
  hdr[6] = 0;
  hdr[7] = 1;
  hdr[8] = 4;
  hdr[9] = 1;
  hdr[10] = bvhOff;
  hdr[11] = triOff;
  hdr[12] = matOff;
  hdr[13] = lightOff;
  hdr[14] = areaOff;
  hdr[15] = fresnelOff;
  hdr[16] = essOff;
  hdr[17] = iesOff;
  hdr[18] = totalBytes;
  hdr[19] = totalBytes;

  const dv = new DataView(buf);
  // One dielectric triangle at y = 0.2 spanning x in [-0.1, 0.1], z in [-0.1, 0.1].
  dv.setFloat32(triOff + 0, -0.1, true);
  dv.setFloat32(triOff + 4, 0.2, true);
  dv.setFloat32(triOff + 8, -0.1, true);
  dv.setUint32(triOff + 12, 0, true);
  dv.setFloat32(triOff + 16, 0.2, true);
  dv.setFloat32(triOff + 20, 0.0, true);
  dv.setFloat32(triOff + 24, 0.0, true);
  dv.setFloat32(triOff + 32, 0.0, true);
  dv.setFloat32(triOff + 36, 0.0, true);
  dv.setFloat32(triOff + 40, 0.2, true);

  // Material 0: kind = 2 (Dielectric) when includeGlass, else 0 (Diffuse).
  dv.setFloat32(matOff + 0, includeGlass ? 2.0 : 0.0, true);

  // Light 0: kind = 0 (Sun) pointing up (0, 1, 0), intensity = 50000.
  if (includeSun) {
    dv.setFloat32(lightOff + 0, 0.0, true);
    dv.setFloat32(lightOff + 4, 1.0, true);
    dv.setFloat32(lightOff + 8, 0.0, true);
    dv.setFloat32(lightOff + 12, 0.0, true);
    dv.setFloat32(lightOff + 28, 50000.0, true);
  }
  return new Uint8Array(buf);
}

describe("fitCausticFrameFromWgpt", () => {
  // Fits an orthonormal light-space frame matrix matching Rust CausticFrame::fit_trace.
  it("fits square padded light-space frame matrix from sun and dielectric triangles", () => {
    const bytes = makeWgptWithSunAndGlass();
    const header = parseSceneBinHeader(bytes);
    const mat = fitCausticFrameFromWgpt(bytes, header, 512);
    assert.ok(mat instanceof Float32Array);
    assert.equal(mat.length, 16);
    assert.equal(mat[12], 1.0);
    assert.equal(mat[13], 512);
    assert.ok(mat[14] > 0.2 && Math.abs(mat[14] - mat[15]) < 1e-6);
    assert.ok(Math.abs(mat[9] - 1.0) < 1e-6);
    assert.ok(mat[11] > 0.29);

    // Packing into 240-byte Params places causticMat at f32[44..60].
    const luts = combineLutSections(bytes, header);
    const { raw, f32 } = buildParamsUniformBuffer({
      width: 32,
      height: 20,
      header,
      meta: {
        eye: [0, 1, 2],
        fallbackDir: [0, 0, -1],
        exposureScale: 1,
        ev100: 10,
        sky: [0.2, 0.3, 0.4],
        invVp: new Array(16).fill(0),
      },
      lutOffsets: luts,
      causticMat: mat,
    });
    assert.equal(raw.byteLength, PARAMS_BYTE_LENGTH);
    assert.equal(f32[44 + 12], 1.0);
    assert.equal(f32[44 + 13], 512);
  });

  // Returns null when sun, dielectric geometry, or buffer is absent.
  it("returns null when sun or dielectric geometry is absent", () => {
    const noSun = makeWgptWithSunAndGlass({ includeSun: false, includeGlass: true });
    assert.equal(fitCausticFrameFromWgpt(noSun, parseSceneBinHeader(noSun), 256), null);

    const noGlass = makeWgptWithSunAndGlass({ includeSun: true, includeGlass: false });
    assert.equal(fitCausticFrameFromWgpt(noGlass, parseSceneBinHeader(noGlass), 256), null);

    assert.equal(fitCausticFrameFromWgpt(null, null, 256), null);
  });
});

describe("photo caustic bindings and progressive pass helper", () => {
  // Builds neutral fallback texture and sampler safely across capable and mock devices.
  it("creates neutral binding on capable device and returns nulls on minimal mock", () => {
    assert.deepEqual(createNeutralCausticBinding({}), { texture: null, view: null, sampler: null });
    globalThis.GPUTextureUsage = { TEXTURE_BINDING: 4, COPY_DST: 2 };
    let wrote = false;
    const device = {
      createTexture: () => ({ createView: () => ({ kind: "neutralView" }) }),
      createSampler: () => ({ kind: "neutralSampler" }),
      queue: { writeTexture: () => { wrote = true; } },
    };
    const neutral = createNeutralCausticBinding(device);
    assert.equal(wrote, true);
    assert.equal(neutral.view.kind, "neutralView");
    assert.equal(neutral.sampler.kind, "neutralSampler");
  });

  // Builds 9 entries without caustics and 11 entries with caustic view and sampler.
  it("builds photo bind group entries with optional bindings 9 and 10", () => {
    const b = { id: "buf" };
    const sceneBufs = { bvh: b, tri: b, mat: b, light: b, area: b, lut: b };
    assert.equal(buildPhotoBindGroupEntries(b, sceneBufs, b, b, null, null).length, 9);
    const full = buildPhotoBindGroupEntries(b, sceneBufs, b, b, { v: 1 }, { s: 1 });
    assert.equal(full.length, 11);
    assert.equal(full[9].binding, 9);
    assert.equal(full[10].binding, 10);
  });

  // Steps progressive photon passes up to targetPasses and rebinds ratioView once.
  it("steps progressive photo caustic passes and rebinds ratioView on first pass", async () => {
    assert.equal(await createPhotoCausticEngine({}), null);

    const dispatched = [];
    let rebinds = 0;
    const ratioView = { kind: "liveRatioView" };
    const exec = {
      device: {
        createCommandEncoder: () => ({ finish: () => ({ kind: "cmd" }) }),
        queue: { submit: () => {} },
        createBindGroup: (desc) => { rebinds += 1; return desc; },
      },
      pipeline: { getBindGroupLayout: () => ({ kind: "bgl" }) },
      _sceneBufs: { bvh: {}, tri: {}, mat: {}, light: {}, area: {}, lut: {} },
      _frame: { paramsBuf: {}, accumBuf: {}, outBuf: {}, boundCausticView: null, bindGroup: null },
      _neutralCaustic: { sampler: { kind: "sampler" } },
      _causticEngine: {
        ratioView,
        dispatch: (_enc, opts) => dispatched.push(opts),
      },
      _causticFrameMat: new Float32Array(16),
      _causticResolution: 128,
      _causticTargetPasses: 2,
      _causticPassesDone: 0,
      _seed: 7,
    };

    stepPhotoCausticPass(exec);
    stepPhotoCausticPass(exec);
    stepPhotoCausticPass(exec);
    assert.equal(dispatched.length, 2);
    assert.equal(dispatched[0].clear, true);
    assert.equal(dispatched[0].passIndex, 0);
    assert.equal(dispatched[1].clear, false);
    assert.equal(dispatched[1].passIndex, 1);
    assert.equal(rebinds, 1);
    assert.equal(exec._frame.boundCausticView, ratioView);
  });
});
