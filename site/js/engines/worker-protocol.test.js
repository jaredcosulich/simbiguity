// Unit tests for site/js/engines/worker-protocol.js: TransferPool ping-pong
// buffer reuse, TypedArray packing/unpacking, 2-slot WorkerStateBuffer ring,
// and op-30/op-9 command-buffer interpolation.

import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { INSTANCE_TRANSFORM_STRIDE, MAGIC, VERSION } from "../command-decode.js";
import {
  TransferPool,
  WorkerStateBuffer,
  collectTransferables,
  dtypeOf,
  interpolateCommandBuffer,
  interpolateNumericFields,
  unpackBufferMap,
  unpackTypedArray,
} from "./worker-protocol.js";

function makeXformCmdBuffer(instances, offsets = null) {
  const words = [MAGIC, VERSION];
  const xPayloadLen = 1 + instances.length * INSTANCE_TRANSFORM_STRIDE;
  words.push((xPayloadLen << 8) | 30);
  words.push(instances.length);
  const f32 = new Float32Array(INSTANCE_TRANSFORM_STRIDE);
  const u32 = new Uint32Array(f32.buffer);
  for (const inst of instances) {
    f32.set(inst);
    for (let i = 0; i < INSTANCE_TRANSFORM_STRIDE; i++) words.push(u32[i]);
  }
  if (offsets) {
    const oPayloadLen = 1 + offsets.length;
    words.push((oPayloadLen << 8) | 9);
    words.push(offsets.length / 3);
    const of = new Float32Array(offsets);
    const ou = new Uint32Array(of.buffer);
    for (let i = 0; i < ou.length; i++) words.push(ou[i]);
  }
  return new Uint32Array(words);
}

describe("dtypeOf and typed array codec", () => {
  // Maps every supported TypedArray view to its protocol tag and rejects unsupported inputs.
  it("maps supported typed arrays to dtype tags and rejects invalid views", () => {
    assert.equal(dtypeOf(new Float32Array(1)), "f32");
    assert.equal(dtypeOf(new Float64Array(1)), "f64");
    assert.equal(dtypeOf(new Uint32Array(1)), "u32");
    assert.equal(dtypeOf(new Uint16Array(1)), "u16");
    assert.equal(dtypeOf(new Uint8ClampedArray(1)), "u8c");
    assert.equal(dtypeOf(new Uint8Array(1)), "u8");
    assert.throws(() => dtypeOf(new Int16Array(1)), /unsupported typed array/);
    assert.throws(() => dtypeOf(null), /unsupported typed array/);
  });

  // Unpacks valid descriptors, handles null/empty descriptors, and rejects unknown dtypes.
  it("unpacks descriptors without copying and handles empty and invalid dtypes", () => {
    assert.equal(unpackTypedArray(null), null);
    const empty = unpackTypedArray({ dtype: "f32", length: 0, buffer: null });
    assert.ok(empty instanceof Float32Array && empty.length === 0);

    const buf = new ArrayBuffer(16);
    new Float32Array(buf, 0, 3).set([1.5, -2.5, 3.25]);
    const view = unpackTypedArray({ dtype: "f32", length: 3, buffer: buf });
    assert.equal(view.buffer, buf);
    assert.deepEqual(Array.from(view), [1.5, -2.5, 3.25]);
    const u16Buf = new ArrayBuffer(8);
    new Uint16Array(u16Buf, 0, 4).set([0x3c00, 0x4000, 0xbc00, 0x0000]);
    const u16View = unpackTypedArray({ dtype: "u16", length: 4, buffer: u16Buf });
    assert.ok(u16View instanceof Uint16Array);
    assert.deepEqual(Array.from(u16View), [0x3c00, 0x4000, 0xbc00, 0x0000]);
    assert.throws(() => unpackTypedArray({ dtype: "i64", length: 1, buffer: buf }), /unknown packed dtype/);
  });

  // Unpacks buffer maps into views and owned transferable entries and deduplicates transfer lists.
  it("unpacks buffer maps and deduplicates transferable ArrayBuffers", () => {
    assert.deepEqual(unpackBufferMap(null), { views: {}, owned: [] });
    const a = new ArrayBuffer(8);
    const b = new ArrayBuffer(16);
    const emptyBuf = new ArrayBuffer(0);
    const { views, owned } = unpackBufferMap({
      cmds: { channel: "commands", dtype: "u32", length: 2, buffer: a },
      skip: null,
      zero: { channel: "zero", dtype: "u8", length: 0, buffer: emptyBuf },
    });
    assert.ok(views.cmds instanceof Uint32Array);
    assert.equal(views.skip, null);
    assert.equal(views.zero.length, 0);
    assert.equal(owned.length, 1);
    assert.equal(owned[0].channel, "commands");

    const xfer = collectTransferables([a, { buffer: a }, { buffer: b }, emptyBuf, null, "bad"]);
    assert.deepEqual(xfer, [a, b]);
    assert.deepEqual(collectTransferables(null), []);
  });
});

describe("TransferPool", () => {
  // Packs views into power-of-two ArrayBuffers, recycles them in ping-pong fashion, and drops undersized buffers.
  it("packs recycles and grows buffers per channel while tracking stats", () => {
    const pool = new TransferPool(2);
    const transfer = [];
    const src = new Float32Array([1, 2, 3, 4]);
    const packed = pool.pack("instances", src, transfer);
    assert.equal(packed.length, 4);
    assert.equal(packed.byteLength, 16);
    assert.equal(packed.buffer.byteLength, 256);
    assert.equal(transfer.length, 1);

    const emptyPacked = pool.pack("empty", new Uint8Array(0), transfer);
    assert.equal(emptyPacked.buffer, null);
    assert.equal(emptyPacked.length, 0);

    // Recycle buffer and verify zero new allocations on reuse.
    pool.recycle([{ channel: "instances", buffer: packed.buffer }, null, { channel: "x", buffer: new ArrayBuffer(0) }]);
    const transfer2 = [];
    const reused = pool.pack("instances", new Float32Array([9, 8, 7, 6]), transfer2);
    assert.equal(reused.buffer, packed.buffer);
    assert.equal(pool.stats().allocated, 1);
    assert.equal(pool.stats().reused, 1);
    assert.equal(pool.stats().recycledCount, 1);

    // Request larger payload than pooled 256B -> drops undersized buffer and allocates power-of-two capacity.
    pool.recycle([{ channel: "instances", buffer: reused.buffer }]);
    const big = pool.pack("instances", new Uint8Array(400), []);
    assert.equal(big.buffer.byteLength, 512);
    assert.equal(pool.stats().allocated, 2);

    // Respects maxPerChannel cap on recycle.
    pool.recycle([
      { channel: "cap", buffer: new ArrayBuffer(256) },
      { channel: "cap", buffer: new ArrayBuffer(256) },
      { channel: "cap", buffer: new ArrayBuffer(256) },
    ]);
    assert.equal(pool.stats().pooled, 2);
  });
});

describe("interpolateCommandBuffer and interpolateNumericFields", () => {
  // Blends op-30 pos/scale/shortest-path quat/tint and op-9 offsets using reusable scratch without mutating inputs.
  it("blends op 30 transforms and op 9 offsets with shortest-path quaternions", () => {
    const a = makeXformCmdBuffer(
      [[0, 0, 0, 1, 0, 0, 0, 1, 0.2, 0.4, 0.6, 1.0]],
      [0, 10, 20],
    );
    // Antipodal quaternion (-w) represents the same orientation; shortest-path blend must keep positive unit length.
    const b = makeXformCmdBuffer(
      [[10, 20, 30, 3, 0, 0, 0, -1, 0.8, 0.6, 0.2, 1.0]],
      [10, 30, 60],
    );
    const scratch = new Uint32Array(b.length);
    const mid = interpolateCommandBuffer(a, b, 0.5, scratch);
    assert.equal(mid.buffer, scratch.buffer);

    const midF = new Float32Array(mid.buffer, mid.byteOffset, mid.length);
    // op 30 payload starts at word 4 (magic, ver, hdr, count).
    assert.ok(Math.abs(midF[4] - 5) < 1e-5);
    assert.ok(Math.abs(midF[5] - 10) < 1e-5);
    assert.ok(Math.abs(midF[6] - 15) < 1e-5);
    assert.ok(Math.abs(midF[7] - 2) < 1e-5);
    const qLen = Math.hypot(midF[8], midF[9], midF[10], midF[11]);
    assert.ok(Math.abs(qLen - 1) < 1e-5);
    assert.ok(Math.abs(midF[12] - 0.5) < 1e-5);
    assert.ok(Math.abs(midF[13] - 0.5) < 1e-5);
    assert.ok(Math.abs(midF[14] - 0.4) < 1e-5);

    // op 9 payload starts after op 30 (4 + 12 = 16 -> hdr at 16, count at 17, xyz at 18..20).
    assert.ok(Math.abs(midF[18] - 5) < 1e-5);
    assert.ok(Math.abs(midF[19] - 20) < 1e-5);
    assert.ok(Math.abs(midF[20] - 40) < 1e-5);

    // Boundary alphas and mismatched topology return exact endpoints without blending.
    assert.equal(interpolateCommandBuffer(a, b, 1), b);
    assert.equal(interpolateCommandBuffer(a, b, 0), a);
    const shorter = makeXformCmdBuffer([]);
    assert.equal(interpolateCommandBuffer(shorter, b, 0.5), b);
    const badMagic = new Uint32Array(b);
    badMagic[0] = 0;
    assert.equal(interpolateCommandBuffer(a, badMagic, 0.5), badMagic);
  });

  // Linearly interpolates finite numeric object keys and ignores non-numeric fields.
  it("interpolates finite numeric fields and preserves non-numeric properties", () => {
    const prev = { x: 0, y: 10, label: "a", bad: NaN };
    const curr = { x: 10, y: 20, label: "b", bad: 5 };
    const mid = interpolateNumericFields(prev, curr, 0.25, ["x", "y", "label", "bad"]);
    assert.equal(mid.x, 2.5);
    assert.equal(mid.y, 12.5);
    assert.equal(mid.label, "b");
    assert.equal(mid.bad, 5);
    assert.equal(interpolateNumericFields(prev, curr, 0, ["x"]), prev);
    assert.equal(interpolateNumericFields(prev, curr, 1, ["x"]), curr);
  });
});

describe("WorkerStateBuffer", () => {
  // Maintains a 2-slot ring, interpolates between states at display rate, and recycles evicted buffers.
  it("retires old states with recycle callbacks and interpolates display samples", () => {
    const recycled = [];
    const ring = new WorkerStateBuffer({
      stepDurationMs: 100,
      onRecycle: (entries) => recycled.push(...entries),
    });
    assert.equal(ring.sample(0), null);
    assert.equal(ring.alpha(0), 1);

    const b1 = new ArrayBuffer(256);
    const b2 = new ArrayBuffer(256);
    const b3 = new ArrayBuffer(256);
    const cmd1 = makeXformCmdBuffer([[0, 0, 0, 1, 0, 0, 0, 1, 1, 1, 1, 1]]);
    const cmd2 = makeXformCmdBuffer([[20, 0, 0, 1, 0, 0, 0, 1, 1, 1, 1, 1]]);

    ring.push({ seq: 1, commands: cmd1, ownedBuffers: [{ channel: "commands", buffer: b1 }] }, 1000);
    assert.equal(recycled.length, 0);
    assert.equal(ring.sample(1050).alpha, 1);

    ring.push({ seq: 2, commands: cmd2, ownedBuffers: [{ channel: "commands", buffer: b2 }] }, 1100);
    assert.equal(recycled.length, 0);
    const sMid = ring.sample(1150, { interpolate: true });
    assert.ok(sMid.alpha > 0.45 && sMid.alpha < 0.55);
    const midX = new Float32Array(sMid.commands.buffer, sMid.commands.byteOffset, sMid.commands.length)[4];
    assert.ok(Math.abs(midX - 10) < 1e-4);

    // Pushing a 3rd state evicts state 1 and recycles b1 immediately.
    ring.push({ seq: 3, commands: cmd2, ownedBuffers: [{ channel: "commands", buffer: b3 }] }, 1200);
    assert.equal(recycled.length, 1);
    assert.equal(recycled[0].buffer, b1);

    // Clearing recycles both remaining slots.
    ring.clear();
    assert.equal(recycled.length, 3);
    assert.equal(ring.sample(1250), null);
  });
});
