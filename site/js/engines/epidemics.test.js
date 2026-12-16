import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { BridgeVersionError } from "./bridge.js";
import {
  ABI_VERSION,
  ENGINE,
  EXPORTS,
  NETWORKS,
  SCENES,
  STRATEGIES,
  epidemicsFromExports,
  loadEpidemics,
} from "./epidemics.js";

const EMPTY_WASM = new Uint8Array([0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00]);

function fakeExports(version, overrides = {}) {
  const memory = new ArrayBuffer(4096);
  const f32 = new Float32Array(memory, 0, 128);
  f32.set([0.1, 0.2, 4.0, -0.3, 0.4, 2.0], 0); // 2 nodes * 3
  const u32 = new Uint32Array(memory, 256, 4);
  u32.set([0, 1]); // 1 edge
  const u8 = new Uint8Array(memory, 512, 8);
  u8.set([2, 0, 4, 0]); // statuses & cmpStatuses
  const hist = new Float32Array(memory, 1024, 16);
  hist.set([0, 0.9, 0.1, 0, 0.9, 0.1, 0, 0.1, 1, 0.8, 0.15, 0.05, 0.8, 0.15, 0.05, 0.08]);
  const ens = new Float32Array(memory, 1536, 4);
  ens.set([0.01, 0.02, 0.01, 0.0]);
  const readouts = new Float64Array(memory, 2048, 24);
  readouts[0] = 5.0; // time
  readouts[1] = 2.5; // r0
  readouts[2] = 0.6; // herdImmunityThreshold
  readouts[23] = 150; // population

  const calls = [];
  const w = { memory: { buffer: memory }, _calls: calls };
  for (const name of EXPORTS) w[name] = () => 0;
  w.epidemics_abi_version = () => version;
  w.epidemics_new = (...args) => {
    calls.push(["new", ...args]);
    return 7;
  };
  w.epidemics_free = (h) => {
    calls.push(["free", h]);
    return 0;
  };
  w.epidemics_step = (h, dt, steps) => {
    calls.push(["step", h, dt, steps]);
    return 0;
  };
  w.epidemics_toggle_person = (h, id, act) => {
    calls.push(["toggle", h, id, act]);
    return 0;
  };
  w.epidemics_node_count = () => 2;
  w.epidemics_edge_count = () => 1;
  w.epidemics_node_positions_ptr = () => 0;
  w.epidemics_edges_ptr = () => 256;
  w.epidemics_statuses_ptr = () => 512;
  w.epidemics_cmp_statuses_ptr = () => 514;
  w.epidemics_history_len = () => 2;
  w.epidemics_history_stride = () => 8;
  w.epidemics_history_ptr = () => 1024;
  w.epidemics_ensemble_runs = () => 2;
  w.epidemics_ensemble_stride = () => 2;
  w.epidemics_ensemble_ptr = () => 1536;
  w.epidemics_readouts_len = () => 24;
  w.epidemics_readouts_ptr = () => 2048;
  return Object.assign(w, overrides);
}

describe("epidemicsFromExports", () => {
  // Verifies ABI metadata, scene handle creation, geometry and snapshot decoding, and idempotent free.
  it("constructs scenes decodes buffers steps toggles and frees cleanly", () => {
    assert.equal(ENGINE, "epidemics");
    assert.equal(ABI_VERSION, 1);
    assert.equal(SCENES.vaccination, 2);
    assert.equal(NETWORKS["scale-free"], 1);
    assert.equal(STRATEGIES.ring, 2);
    assert.ok(EXPORTS.includes("epidemics_abi_version"));
    assert.ok(EXPORTS.includes("epidemics_toggle_person"));

    const raw = fakeExports(ABI_VERSION);
    const api = epidemicsFromExports(raw);
    const scene = api.scene({
      scene: "vaccination",
      network: "scale-free",
      strategy: "ring",
      r0: 2.6,
      vax: 0.2,
      dist: 0.8,
      isolate: 0.1,
      seed: 19,
    });
    assert.equal(scene.handle, 7);
    assert.deepEqual(raw._calls[0], ["new", 2, 1, 2.6, 0.2, 2, 0.8, 0.1, 19]);

    const geom = scene.networkGeometry();
    assert.equal(geom.nodeCount, 2);
    assert.equal(geom.edgeCount, 1);
    assert.equal(geom.positions.length, 6);
    assert.deepEqual(Array.from(geom.edges), [0, 1]);

    scene.step(0.25, 4);
    scene.togglePerson(1, 0);
    const snap = scene.snapshot();
    assert.equal(snap.nodeCount, 2);
    assert.deepEqual(Array.from(snap.statuses), [2, 0]);
    assert.deepEqual(Array.from(snap.cmpStatuses), [4, 0]);
    assert.equal(snap.historyLen, 2);
    assert.equal(snap.readouts.time, 5.0);
    assert.equal(snap.readouts.r0, 2.5);
    assert.equal(snap.readouts.population, 150);

    scene.free();
    scene.free();
    assert.equal(raw._calls.filter((c) => c[0] === "free").length, 1);
  });

  // Rejects mismatched ABI version with BridgeVersionError before calling scene exports.
  it("refuses an unsupported epidemics ABI version", () => {
    assert.throws(
      () => epidemicsFromExports(fakeExports(ABI_VERSION + 1)),
      BridgeVersionError,
    );
  });

  // Surfaces bridge error when epidemics_new returns handle 0 on invalid arguments.
  it("throws when epidemics_new returns handle zero", () => {
    const api = epidemicsFromExports(fakeExports(ABI_VERSION, { epidemics_new: () => 0 }));
    assert.throws(() => api.scene({ r0: -1 }));
  });
});

describe("loadEpidemics", () => {
  // Rejects an empty WebAssembly module lacking epidemics_abi_version.
  it("refuses a wasm binary that is not an epidemics bridge", async () => {
    await assert.rejects(loadEpidemics(EMPTY_WASM), BridgeVersionError);
  });
});
