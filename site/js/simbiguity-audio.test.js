import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { AcousticsBridge, AudioBridgeError, BANDS_HZ, WORLD_EVENT } from "./simbiguity-audio.js";
import {
  buildAcousticsWorldMethods,
  unpackWorldEvents,
} from "./simbiguity-audio-world.js";

/**
 * A stand-in for the WASM exports: 64 KB of memory holding an error message
 * at byte 0, two material ids at bytes 64 and 80, a 19-number `heard` array
 * at byte 1024 and three samples at byte 2048. Every call is recorded.
 */
function fakeBridge(overrides = {}) {
  const memory = new WebAssembly.Memory({ initial: 1 });
  const bytes = new Uint8Array(memory.buffer);
  const enc = new TextEncoder();
  const message = enc.encode("invalid parameter: room length");
  bytes.set(message, 0);
  const ids = ["brick", "wool-carpet"].map((id, i) => {
    const b = enc.encode(id);
    bytes.set(b, 64 + 16 * i);
    return b;
  });
  const heard = new Float64Array(memory.buffer, 1024, 19);
  heard.set([21.6, 0.25, -0.5, 707, 10, 4, 30, 29, 25, 20, 15, 10, 4.5, 4.4, 4.3, 3.9, 3.0, 2.1, 1]);
  new Float32Array(memory.buffer, 2048, 3).set([0.5, -0.25, 0.125]);
  const worldEvents = new Float64Array(memory.buffer, 4096, WORLD_EVENT.stride);
  worldEvents.set([2, 128, 0.5, 0.8, 0.6, 1, 2400, 0.0005, 0, 0.4, -0.2, -0.8, 1.8, -1.6, -0.8, 1]);
  const calls = [];
  const log = (name, value) => (...args) => {
    calls.push([name, ...args]);
    return typeof value === "function" ? value(...args) : value;
  };
  const w = {
    memory,
    audio_last_error_ptr: () => 0,
    audio_last_error_len: () => message.length,
    audio_material_count: () => 2,
    audio_material_id_ptr: (i) => 64 + 16 * i,
    audio_material_id_len: (i) => ids[i].length,
    audio_load_layout: log("audio_load_layout", 0),
    audio_room_count: () => 10,
    audio_portal_count: () => 11,
    audio_set_portal: log("audio_set_portal", 0),
    audio_set_compare_rooms: log("audio_set_compare_rooms", 0),
    audio_set_room: log("audio_set_room", 0),
    audio_set_door: log("audio_set_door", 0),
    audio_set_listener: log("audio_set_listener", 1),
    audio_set_source: log("audio_set_source", 0),
    audio_hear: log("audio_hear", 0),
    audio_heard_ptr: () => 1024,
    audio_rt60: log("audio_rt60", 1.25),
    audio_sample_rate: () => 44100,
    audio_impulse: log("audio_impulse", 3),
    audio_impact: log("audio_impact", 3),
    audio_impact_impulse: log("audio_impact_impulse", 3),
    audio_contact_drop: log("audio_contact_drop", 3),
    audio_contact_latch: log("audio_contact_latch", 3),
    audio_contact_tick: log("audio_contact_tick", 3),
    audio_contact_strike: log("audio_contact_strike", 3),
    audio_contact_slide: log("audio_contact_slide", 3),
    audio_contact_roll: log("audio_contact_roll", 3),
    audio_contact_roll_end: () => 0.25,
    audio_samples_ptr: () => 2048,
    audio_world_layout_buf: log("audio_world_layout_buf", 3072),
    audio_world_load: log("audio_world_load", 0),
    audio_world_step: log("audio_world_step", 1),
    audio_world_set_portal: log("audio_world_set_portal", 0),
    audio_world_events_ptr: () => 4096,
    audio_world_bank_count: () => 1,
    audio_world_bank_len: log("audio_world_bank_len", 3),
    audio_world_bank_ptr: () => 2048,
    audio_world_ir_count: () => 1,
    audio_world_ir_len: log("audio_world_ir_len", 3),
    audio_world_ir_ptr: () => 2048,
    ...overrides,
  };
  return { w, calls };
}

describe("AcousticsBridge", () => {
  // The material pickers are filled from ids Rust publishes as pointer and
  // length pairs into WASM memory; the bridge decodes them once, in order.
  it("decodes the material ids the bridge publishes", () => {
    const { w } = fakeBridge();
    assert.deepEqual(new AcousticsBridge(w).materials(), ["brick", "wool-carpet"]);
  });

  // Rooms are set by material id on the JS side but by index across the
  // boundary: wool-carpet is index 1, brick index 0.
  it("passes materials across as indices", () => {
    const { w, calls } = fakeBridge();
    new AcousticsBridge(w).setRoom(1, { length: 8, width: 8, height: 3, floor: "wool-carpet", walls: "brick", ceiling: "brick" });
    assert.deepEqual(calls[0], ["audio_set_room", 1, 8, 8, 3, 1, 0, 0]);
  });

  // Whole-house plan methods stage the encoded layout, query counts, toggle portals, and choose compared rooms.
  it("forwards loadLayout, roomCount, portalCount, setPortal, and setCompareRooms", () => {
    const { w, calls } = fakeBridge();
    const bridge = new AcousticsBridge(w);
    const layout = new Float64Array([1, 10, 0, 11, 0, 1]);
    assert.equal(bridge.loadLayout(layout), 0);
    assert.deepEqual(Array.from(new Float64Array(w.memory.buffer, 3072, 6)), [1, 10, 0, 11, 0, 1]);
    assert.equal(bridge.roomCount(), 10);
    assert.equal(bridge.portalCount(), 11);
    assert.equal(bridge.setPortal(4, 0.75), 0);
    assert.equal(bridge.setCompareRooms(0, 3), 0);
    assert.deepEqual(calls, [
      ["audio_world_layout_buf", 6],
      ["audio_load_layout", 6],
      ["audio_set_portal", 4, 0.75],
      ["audio_set_compare_rooms", 0, 3],
    ]);

    const nullBuf = fakeBridge({ audio_world_layout_buf: () => 0 });
    assert.throws(() => new AcousticsBridge(nullBuf.w).loadLayout(layout), AudioBridgeError);
    const badLoad = fakeBridge({ audio_load_layout: () => -2 });
    assert.throws(() => new AcousticsBridge(badLoad.w).loadLayout(layout), AudioBridgeError);
  });

  // A negative code means Rust refused; the bridge throws with Rust's own
  // words so the page can show them.
  it("throws the engine's reason when a call is refused", () => {
    const { w } = fakeBridge({ audio_set_door: () => -2 });
    assert.throws(() => new AcousticsBridge(w).setDoor(2), (e) => e instanceof AudioBridgeError && e.message === "invalid parameter: room length");
  });

  // hear() unpacks the shared array into named numbers with the same layout
  // as the Rust `heard` module: level, how direct, pan, cutoff, origin, six
  // band levels, six T60s and the room.
  it("unpacks what the listener hears", () => {
    const { w } = fakeBridge();
    const h = new AcousticsBridge(w).hear();
    assert.equal(h.broadbandDb, 21.6);
    assert.equal(h.direct, 0.25);
    assert.equal(h.pan, -0.5);
    assert.equal(h.cutoffHz, 707);
    assert.deepEqual(h.from, [10, 4]);
    assert.deepEqual(h.levels, [30, 29, 25, 20, 15, 10]);
    assert.equal(h.rt60.length, 6);
    assert.equal(h.room, 1);
  });

  // Samples are copied out of WASM memory, so a later call that overwrites
  // the buffer cannot change a sound already handed to WebAudio.
  it("copies samples out of WASM memory", () => {
    const { w } = fakeBridge();
    const bridge = new AcousticsBridge(w);
    const s = bridge.impulse(0, 7);
    new Float32Array(w.memory.buffer, 2048, 3).fill(0);
    assert.deepEqual(Array.from(s), [0.5, -0.25, 0.125]);
    assert.equal(bridge.impact(1, 1, 1).length, 3);
  });

  // impactImpulse forwards room, mass, and rigid-body normal impulse to WASM,
  // returns a copied sample slice, and throws AudioBridgeError on refusal.
  it("forwards impactImpulse and throws on refusal", () => {
    const { w, calls } = fakeBridge();
    const bridge = new AcousticsBridge(w);
    const samples = bridge.impactImpulse(1, 1.0, 4.4);
    new Float32Array(w.memory.buffer, 2048, 3).fill(0);
    assert.deepEqual(Array.from(samples), [0.5, -0.25, 0.125]);
    assert.deepEqual(calls, [["audio_impact_impulse", 1, 1.0, 4.4]]);

    const refused = fakeBridge({ audio_impact_impulse: () => -2 });
    assert.throws(() => new AcousticsBridge(refused.w).impactImpulse(1, 1.0, 0), AudioBridgeError);
  });

  // The contact sounds pass their numbers straight to Rust and come back as
  // copied samples; rolling also reports where the ball stopped, read from
  // its own export after the sound is made.
  it("forwards the contact sounds and the ball's resting place", () => {
    const { w, calls } = fakeBridge();
    const bridge = new AcousticsBridge(w);
    assert.deepEqual(Array.from(bridge.contactDrop(0, 2, 0.5)), [0.5, -0.25, 0.125]);
    assert.equal(bridge.contactLatch().length, 3);
    assert.equal(bridge.contactTick().length, 3);
    assert.equal(bridge.contactSlide(1, 11).length, 3);
    const roll = bridge.contactRoll(-8, 11);
    assert.equal(roll.samples.length, 3);
    assert.equal(roll.end, 0.25);
    assert.deepEqual(calls, [["audio_contact_drop", 0, 2, 0.5], ["audio_contact_latch"], ["audio_contact_tick"], ["audio_contact_slide", 1, 11], ["audio_contact_roll", -8, 11]]);
  });

  // A refused contact sound (a negative count) throws Rust's reason.
  it("throws when a contact sound is refused", () => {
    const { w } = fakeBridge({ audio_contact_drop: () => -2 });
    assert.throws(() => new AcousticsBridge(w).contactDrop(9, 0, 0.5), AudioBridgeError);
  });

  // contactStrike resolves material ids or numeric indices to WASM indices and throws on refusal.
  it("forwards contactStrike with material names or indices and throws on error", () => {
    const { w, calls } = fakeBridge();
    const bridge = new AcousticsBridge(w);
    assert.deepEqual(Array.from(bridge.contactStrike("brick", "wool-carpet", 1.0, 0.1, 2.5)), [0.5, -0.25, 0.125]);
    assert.equal(bridge.contactStrike(0, 1, 0.5, 0.05, 1.2).length, 3);
    assert.deepEqual(calls, [
      ["audio_contact_strike", 0, 1, 1.0, 0.1, 2.5],
      ["audio_contact_strike", 0, 1, 0.5, 0.05, 1.2],
    ]);

    const failing = fakeBridge({ audio_contact_strike: () => -2 });
    assert.throws(() => new AcousticsBridge(failing.w).contactStrike("brick", "brick", 1, 0.1, 0), AudioBridgeError);
  });

  // rt60 asks for Sabine by default and Eyring when told; 1 and 0 cross the
  // boundary because WASM has no booleans.
  it("asks for Sabine or Eyring", () => {
    const { w, calls } = fakeBridge();
    const bridge = new AcousticsBridge(w);
    bridge.rt60(0, 2);
    bridge.rt60(0, 2, true);
    assert.deepEqual(calls.map((c) => c[3]), [0, 1]);
  });

  // The six octave bands match the engine's: 125 Hz to 4 kHz.
  it("lists the six octave bands", () => {
    assert.deepEqual(BANDS_HZ, [125, 250, 500, 1000, 2000, 4000]);
  });

  // World soundscape helpers copy layouts into WASM staging memory, unpack
  // binaural events verbatim, toggle portals, and copy banks and room IRs.
  it("forwards world soundscape load, step, portal, bank and IR calls", () => {
    const { w, calls } = fakeBridge();
    const bridge = new AcousticsBridge(w);
    const layout = new Float64Array([1, 1, 0, 0, 0, 0]);
    bridge.worldLoad(layout, 9);
    assert.deepEqual(Array.from(new Float64Array(w.memory.buffer, 3072, 6)), [1, 1, 0, 0, 0, 0]);
    assert.deepEqual(calls[0], ["audio_world_layout_buf", 6]);
    assert.deepEqual(calls[1], ["audio_world_load", 6, 9]);

    const events = bridge.worldStep(1, 1.6, -2, 45, true, 0.3);
    assert.equal(events.length, 1);
    assert.equal(events[0].bank, 2);
    assert.equal(events[0].offsetSamples, 128);
    assert.equal(events[0].cutoffHz, 2400);
    assert.deepEqual(events[0].lFeedforward, [0.4, -0.2]);
    assert.deepEqual(events[0].lFeedback, [1, -0.8]);
    assert.deepEqual(events[0].rFeedforward, [1.8, -1.6]);
    assert.deepEqual(events[0].rFeedback, [1, -0.8]);
    assert.equal(events[0].kind, 1);

    bridge.worldSetPortal(0, 0.5);
    assert.deepEqual(calls[calls.length - 1], ["audio_world_set_portal", 0, 0.5]);

    const banks = bridge.worldBanks();
    const irs = bridge.worldImpulseResponses();
    assert.equal(banks.length, 1);
    assert.deepEqual(Array.from(banks[0]), [0.5, -0.25, 0.125]);
    assert.equal(irs.length, 1);
    assert.deepEqual(Array.from(irs[0]), [0.5, -0.25, 0.125]);
  });

  // unpackWorldEvents and buildAcousticsWorldMethods expose the low-level event decoder
  // and bridge mixin directly.
  it("unpackWorldEvents and buildAcousticsWorldMethods decode and attach world helpers", () => {
    const raw = new Float64Array([
      3, 64, 0.7, 0.85, 0.25, 0, 1800, 0.0004, 0.0,
      0.5, -0.3, -0.7, 1.6, -1.4, -0.7, 1,
    ]);
    assert.equal(raw.length, WORLD_EVENT.stride);
    const events = unpackWorldEvents(raw, 1);
    assert.equal(events.length, 1);
    assert.equal(events[0].bank, 3);
    assert.equal(events[0].offsetSamples, 64);
    assert.equal(events[0].cutoffHz, 1800);
    assert.equal(events[0].kind, 1);
    assert.deepEqual(events[0].lFeedforward, [0.5, -0.3]);
    assert.deepEqual(events[0].lFeedback, [1, -0.7]);

    const methods = buildAcousticsWorldMethods(AudioBridgeError);
    assert.equal(typeof methods.worldLoad, "function");
    assert.equal(typeof methods.worldStep, "function");
    assert.equal(typeof methods.worldSetPortal, "function");
    assert.equal(typeof methods.worldBanks, "function");
    assert.equal(typeof methods.worldImpulseResponses, "function");
  });
});
