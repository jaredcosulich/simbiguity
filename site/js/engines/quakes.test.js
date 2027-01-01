import assert from "node:assert/strict";
import { describe, it } from "node:test";

import { BridgeVersionError } from "./bridge.js";
import {
  ABI_VERSION,
  decodeReadouts,
  ENGINE,
  EXPORTS,
  loadQuakes,
  quakesFromExports,
  readQuakesSnapshot,
  SCENE_CODES,
  sceneCodeFor,
} from "./quakes.js";

const EMPTY_WASM = new Uint8Array([0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00]);

function fakeExports(version, overrides = {}) {
  const mem = new ArrayBuffer(8192);
  const readouts = new Float64Array(mem, 128, 24);
  readouts[0] = 0;
  readouts[1] = 40;
  readouts[2] = 2.0;
  readouts[3] = 1;
  readouts[5] = 1.75;
  readouts[6] = 2.4;

  const blocks = new Float64Array(mem, 512, 5);
  blocks.set([0.2, 0.0, 1.75, 2.4, 0.0]);

  const calls = [];
  const w = { memory: { buffer: mem }, calls };
  for (const name of EXPORTS) w[name] = () => 0;
  w.quakes_abi_version = () => version;
  w.quakes_readouts_len = () => 24;
  w.quakes_readouts_ptr = () => 128;
  w.quakes_blocks_count = () => 1;
  w.quakes_blocks_ptr = () => 512;
  w.quakes_seismogram_samples = () => 240;
  w.quakes_fingerprint = () => 987654321n;
  w.quakes_new = (...args) => {
    calls.push(["new", ...args]);
    return 0;
  };
  w.quakes_step = (...args) => {
    calls.push(["step", ...args]);
    return 0;
  };
  w.quakes_set_params = (...args) => {
    calls.push(["params", ...args]);
    return 0;
  };
  w.quakes_drag_driver = (...args) => {
    calls.push(["drag", ...args]);
    return 0;
  };
  w.quakes_trigger_quake = (...args) => {
    calls.push(["trigger", ...args]);
    return 0;
  };
  w.quakes_set_station = (...args) => {
    calls.push(["station", ...args]);
    return 0;
  };
  return Object.assign(w, overrides);
}

describe("sceneCodeFor", () => {
  // Maps valid quakes scene slugs and numeric codes and rejects unknown scenes
  it("resolves valid quakes scenes and rejects unknown inputs", () => {
    assert.equal(sceneCodeFor("block"), SCENE_CODES.block);
    assert.equal(sceneCodeFor("ofc"), 1);
    assert.equal(sceneCodeFor("triangulate"), 2);
    assert.equal(sceneCodeFor("waves"), 3);
    assert.equal(sceneCodeFor("town"), 4);
    assert.equal(sceneCodeFor(4), 4);
    assert.equal(sceneCodeFor(1), 1);
    assert.throws(() => sceneCodeFor("unknown"), /unknown quakes scene/);
    assert.throws(() => sceneCodeFor(7), /unknown quakes scene/);
  });
});

describe("decodeReadouts", () => {
  // Decodes single-block and Burridge-Knopoff chain readouts for scene code 0
  it("decodes single-block and chain readouts for scene code 0", () => {
    const singleBuf = new Float64Array(24);
    singleBuf[0] = 0;
    singleBuf[1] = 160;
    singleBuf[2] = 8.0;
    singleBuf[3] = 1;
    singleBuf[5] = 2.1;
    singleBuf[10] = 3;
    singleBuf[11] = 2.5;
    singleBuf[12] = 2.5;
    singleBuf[13] = 1.0;
    singleBuf[15] = 1.0;
    const single = decodeReadouts(singleBuf);
    assert.equal(single.blockCount, 1);
    assert.equal(single.slipCount, 3);
    assert.equal(single.periodRatio, 1.0);
    assert.equal(single.slipping, true);

    const chainBuf = new Float64Array(24);
    chainBuf[0] = 0;
    chainBuf[3] = 12;
    chainBuf[5] = 2.0;
    chainBuf[10] = 9;
    chainBuf[11] = 4.6;
    chainBuf[12] = 5;
    const chain = decodeReadouts(chainBuf);
    assert.equal(chain.blockCount, 12);
    assert.equal(chain.eventCount, 9);
    assert.equal(chain.lastRuptureBlocks, 5);
  });

  // Decodes OFC, triangulate, and waves readouts for scene codes 1, 2, and 3
  it("decodes OFC, triangulate, and waves readouts cleanly", () => {
    const ofcBuf = new Float64Array(24);
    ofcBuf[0] = 1;
    ofcBuf[2] = 2400;
    ofcBuf[4] = 8500;
    ofcBuf[5] = 0.2;
    ofcBuf[6] = 1.02;
    ofcBuf[10] = 0.991;
    const ofc = decodeReadouts(ofcBuf);
    assert.equal(ofc.sceneCode, 1);
    assert.equal(ofc.catalogSize, 8500);
    assert.equal(ofc.akiB, 1.02);

    const triBuf = new Float64Array(24);
    triBuf[0] = 2;
    triBuf[3] = 18;
    triBuf[4] = -12;
    triBuf[8] = 18.0;
    triBuf[9] = -12.0;
    triBuf[10] = 0.001;
    const tri = decodeReadouts(triBuf);
    assert.equal(tri.trueX, 18);
    assert.equal(tri.estY, -12);
    assert.equal(tri.rmsKm, 0.001);

    const waveBuf = new Float64Array(24);
    waveBuf[0] = 3;
    waveBuf[3] = 6.5;
    waveBuf[7] = 7.08e18;
    const waves = decodeReadouts(waveBuf);
    assert.equal(waves.sceneCode, 3);
    assert.equal(waves.magnitude, 6.5);
    assert.equal(waves.momentNm, 7.08e18);

    const townBuf = new Float64Array(24);
    townBuf[0] = 4;
    townBuf[2] = 5.5;
    townBuf[3] = 6.0;
    townBuf[11] = 1.6;
    townBuf[12] = 0.002;
    townBuf[13] = 0.009;
    townBuf[14] = 0.003;
    const town = decodeReadouts(townBuf);
    assert.equal(town.sceneCode, 4);
    assert.equal(town.sFreqHz, 1.6);
    assert.equal(town.peakDrift6, 0.009);
  });
});

describe("quakesFromExports", () => {
  // Validates ABI contract, invokes every scene command, and reads typed snapshot buffers
  it("wraps WASM exports and dispatches all quakes commands", () => {
    assert.equal(ENGINE, "quakes");
    assert.equal(ABI_VERSION, 1);
    const raw = fakeExports(ABI_VERSION);
    const api = quakesFromExports(raw);

    const snap = api.createScene({ scene: "block", paramA: 1, paramB: 0.28, seed: 42 });
    assert.equal(snap.blocksCount, 1);
    assert.equal(snap.blocks.length, 5);
    assert.equal(snap.readouts.steps, 40);
    assert.equal(snap.fingerprint, 987654321n);

    api.step(10, 0.05);
    api.setParams(0.4, 0.9, 5.0);
    api.dragDriver(0.2, true);
    api.triggerQuake(12, -8, 6.4);
    api.setStation(1, 55, 30);

    assert.deepEqual(raw.calls[0], ["new", 0, 1, 0.28, 42]);
    assert.deepEqual(raw.calls[1], ["step", 10, 0.05]);
    assert.deepEqual(raw.calls[2], ["params", 0.4, 0.9, 5.0]);
    assert.deepEqual(raw.calls[3], ["drag", 0.2, 1]);
    assert.deepEqual(raw.calls[4], ["trigger", 12, -8, 6.4]);
    assert.deepEqual(raw.calls[5], ["station", 1, 55, 30]);

    const directSnap = readQuakesSnapshot(api.bridge, raw, api.view);
    assert.equal(directSnap.readouts.steps, 40);
    assert.equal(directSnap.blocksCount, 1);
    assert.equal(api.meshItemVersion(0), 0);
    assert.equal(api.textureItemVersion(0), 0);
    assert.deepEqual(api.changedMeshes(new Map()), []);
    assert.deepEqual(api.changedTextures(new Map()), []);
  });

  // Refuses mismatched ABI versions before running any calls
  it("refuses an unsupported ABI version", () => {
    assert.throws(() => quakesFromExports(fakeExports(ABI_VERSION + 1)), BridgeVersionError);
  });
});

describe("loadQuakes", () => {
  // Rejects an empty WASM binary lacking quakes_abi_version
  it("refuses a wasm binary without quakes exports", async () => {
    await assert.rejects(loadQuakes(EMPTY_WASM), BridgeVersionError);
  });
});
