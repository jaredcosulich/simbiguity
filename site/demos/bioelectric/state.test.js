import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  DEFAULT_STATE,
  dipoleFromHeadControls,
  parseHash,
  serializeHash,
} from "./state.js";

describe("parseHash", () => {
  // Empty or missing hash falls back to DEFAULT_STATE values.
  it("returns default state for empty hash", () => {
    assert.deepEqual(parseHash(""), { ...DEFAULT_STATE });
    assert.deepEqual(parseHash("#"), { ...DEFAULT_STATE });
  });

  // Valid head parameters parse cleanly from the URL hash.
  it("parses valid head parameters from hash", () => {
    const s = parseHash("#view=head&model=sphere&reference=ears&angle=0&depth=35&posAngle=-45");
    assert.equal(s.view, "head");
    assert.equal(s.model, "sphere");
    assert.equal(s.reference, "ears");
    assert.equal(s.angle, 0);
    assert.equal(s.depth, 35);
    assert.equal(s.posAngle, -45);
  });

  // Valid heart parameters including swap and mislabel flag parse cleanly.
  it("parses heart axis swap and mislabel parameters", () => {
    const s = parseHash("#view=heart&axis=-45&swap=ra-la&mislabel=1");
    assert.equal(s.view, "heart");
    assert.equal(s.axis, -45);
    assert.equal(s.swap, "ra-la");
    assert.equal(s.mislabel, true);
  });

  // Out-of-range numeric values clamp and unknown enums fall back to defaults.
  it("clamps numeric bounds and ignores invalid enum values", () => {
    const s = parseHash("#view=bogus&model=none&reference=xyz&swap=bad&angle=999&depth=-5&axis=300&trueIdx=99&silentAmp=10");
    assert.equal(s.view, DEFAULT_STATE.view);
    assert.equal(s.model, DEFAULT_STATE.model);
    assert.equal(s.reference, DEFAULT_STATE.reference);
    assert.equal(s.swap, DEFAULT_STATE.swap);
    assert.equal(s.angle, 180);
    assert.equal(s.depth, 0);
    assert.equal(s.axis, 180);
    assert.equal(s.trueIdx, 17);
    assert.equal(s.silentAmp, 2.5);
  });

  // Non-numeric strings fall back to default numeric values without producing NaN.
  it("falls back safely when numeric params are non-finite", () => {
    const s = parseHash("#angle=abc&depth=NaN&silentAmp=Infinity");
    assert.equal(s.angle, DEFAULT_STATE.angle);
    assert.equal(s.depth, DEFAULT_STATE.depth);
    assert.equal(s.silentAmp, DEFAULT_STATE.silentAmp);
  });
});

describe("serializeHash", () => {
  // Serializing head, heart, and silent states round-trips through parseHash.
  it("round-trips head heart and silent views through parseHash", () => {
    const headHash = serializeHash({ ...DEFAULT_STATE, view: "head", model: "infinite", reference: "cz", angle: 45, depth: 50, posAngle: -30 });
    const headParsed = parseHash(headHash);
    assert.equal(headParsed.model, "infinite");
    assert.equal(headParsed.reference, "cz");
    assert.equal(headParsed.angle, 45);

    const heartHash = serializeHash({ ...DEFAULT_STATE, view: "heart", axis: 135, swap: "ra-ll", mislabel: true });
    const heartParsed = parseHash(heartHash);
    assert.equal(heartParsed.view, "heart");
    assert.equal(heartParsed.axis, 135);
    assert.equal(heartParsed.swap, "ra-ll");
    assert.equal(heartParsed.mislabel, true);

    const silentHash = serializeHash({ ...DEFAULT_STATE, view: "silent", trueIdx: 10, silentAmp: 1.5 });
    const silentParsed = parseHash(silentHash);
    assert.equal(silentParsed.view, "silent");
    assert.equal(silentParsed.trueIdx, 10);
    assert.equal(silentParsed.silentAmp, 1.5);
  });
});

describe("dipoleFromHeadControls", () => {
  // Purely radial orientation at nonzero depth aligns moment with position vector.
  it("produces radial dipole moment parallel to position at angle zero", () => {
    const d = dipoleFromHeadControls({ ...DEFAULT_STATE, angle: 0, depth: 60, posAngle: 30 });
    const r = Math.hypot(d.posX, d.posY, d.posZ);
    const m = Math.hypot(d.momX, d.momY, d.momZ);
    assert.ok(Math.abs(r - 0.06) < 1e-9);
    assert.ok(Math.abs(m - 10e-9) < 1e-18);
    const cosAngle = (d.posX * d.momX + d.posY * d.momY + d.posZ * d.momZ) / (r * m);
    assert.ok(Math.abs(cosAngle - 1) < 1e-9);
  });

  // Purely tangential orientation at 90 degrees is orthogonal to position vector.
  it("produces tangential dipole moment orthogonal to position at angle 90", () => {
    const d = dipoleFromHeadControls({ ...DEFAULT_STATE, angle: 90, depth: 62, posAngle: 20 });
    const dot = d.posX * d.momX + d.posY * d.momY + d.posZ * d.momZ;
    assert.ok(Math.abs(dot) < 1e-20);
  });

  // Zero depth places the dipole at the exact origin with a valid 10 nA m moment.
  it("places dipole at origin when depth is zero", () => {
    const d = dipoleFromHeadControls({ ...DEFAULT_STATE, depth: 0, angle: 90 });
    assert.equal(d.posX, 0);
    assert.equal(d.posY, 0);
    assert.equal(d.posZ, 0);
    assert.ok(Math.abs(Math.hypot(d.momX, d.momY, d.momZ) - 10e-9) < 1e-18);
  });
});
