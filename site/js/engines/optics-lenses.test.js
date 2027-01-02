import assert from "node:assert/strict";
import { describe, it } from "node:test";

import {
  ANAMORPHIC_MIRRORS,
  LENS_BENCHES,
  LENS_FORMS,
  createLensesBench,
  decodeLensesEval,
} from "./optics-lenses.js";
import { ABI_VERSION, EXPORTS, opticsFromExports } from "./optics.js";

function makeFakeOpticsExports(overrides = {}) {
  const buffer = new ArrayBuffer(4096);
  const exports = { memory: { buffer } };
  for (const name of EXPORTS) {
    exports[name] = () => 0;
  }
  exports.optics_abi_version = () => ABI_VERSION;
  exports.optics_lenses_new = () => 1;
  return Object.assign(exports, overrides);
}

describe("decodeLensesEval", () => {
  // Decodes the 24-float header, ray segments, and markers into named fields.
  it("decodes header metrics segments and markers for magnifier bench", () => {
    const raw = Float64Array.from([
      0, 0.05, 0.04, -0.2, 5.0, 0, 0, 0, 20, 0, 5, 6, 0.25, 0, 0,
      -0.3, 0.2, -0.1, 0.1, 2, 2, 1, 1, 1,
      -0.04, 0, -0.04, 0.018, 2, 2,
      -0.05, 0, 0, 0.05,
    ]);
    const res = decodeLensesEval(raw);
    assert.equal(res.bench, "magnifier");
    assert.equal(res.focalLengthM, 0.05);
    assert.equal(res.objectDistanceM, 0.04);
    assert.equal(res.imageDistanceM, -0.2);
    assert.equal(res.magnification, 5.0);
    assert.equal(res.isReal, false);
    assert.equal(res.isInverted, false);
    assert.equal(res.atInfinity, false);
    assert.equal(res.powerDioptres, 20);
    assert.equal(res.magRelaxed, 5);
    assert.equal(res.magNearPoint, 6);
    assert.deepEqual(res.bounds, { xMin: -0.3, xMax: 0.2, yMin: -0.1, yMax: 0.1 });
    assert.equal(res.viewWidth, 2);
    assert.equal(res.viewHeight, 2);
    assert.equal(res.viewCount, 1);
    assert.deepEqual(res.segments, [{ x1: -0.04, y1: 0, x2: -0.04, y2: 0.018, kind: 2, style: 2 }]);
    assert.deepEqual(res.markers, [{ x: -0.05, y: 0, kind: 0, value: 0.05 }]);
  });

  // Falls back to magnifier when an out-of-range bench index is decoded.
  it("falls back to magnifier for unknown bench code", () => {
    const raw = new Float64Array(24);
    raw[0] = 99;
    raw[5] = 1;
    raw[6] = 1;
    raw[7] = 1;
    raw[13] = 1;
    const res = decodeLensesEval(raw);
    assert.equal(res.bench, LENS_BENCHES[0]);
    assert.equal(res.isReal, true);
    assert.equal(res.isInverted, true);
    assert.equal(res.atInfinity, true);
    assert.equal(res.worn, true);
    assert.deepEqual(res.segments, []);
    assert.deepEqual(res.markers, []);
  });

  // Decodes edge-ray spherical-aberration header slots, lens form marker, and Seidel coefficient.
  it("decodes edge-ray aberration metrics and lens form from marginal marker", () => {
    const raw = Float64Array.from([
      0, 0.1, 0.04, 0.105, 1.0, 1, 0, 0, 10, 0.004582, 2.5, 3.5,
      0.01, 0.004582, 0.0045,
      -0.03, 0.125, -0.0165, 0.0165, 2, 2, 1, 0, 2,
      0.0025, 0, 2, 1,
      0.100418, 0, 8, 11.667,
    ]);
    const res = decodeLensesEval(raw);
    assert.equal(res.edgeRays, true);
    assert.equal(res.lensForm, LENS_FORMS[1]);
    assert.equal(res.rayHeightM, 0.01);
    assert.equal(res.lsaM, 0.004582);
    assert.equal(res.seidelLsaM, 0.0045);
    assert.equal(res.seidelCoeff, 11.667);
  });

  // Decodes paraxial magnifier focusNearM and focusAccommM slots and zeroes them in edge-ray or other benches.
  it("decodes focusNearM and focusAccommM only for paraxial magnifier evaluations", () => {
    const uNear = 1 / 24;
    const uAccomm = 0.05 * 0.16 / 0.21;
    const paraxial = Float64Array.from([
      0, 0.05, 0.042, -0.2625, 6.25, 0, 0, 0, 20, 0, 5, 6, 0.25, uNear, uAccomm,
      -0.3, 0.2, -0.1, 0.1, 2, 2, 1, 0, 0,
    ]);
    const p = decodeLensesEval(paraxial);
    assert.equal(p.focusNearM, uNear);
    assert.equal(p.focusAccommM, uAccomm);

    const edge = Float64Array.from([
      0, 0.1, 0.04, 0.105, 1.0, 1, 0, 0, 10, 0.004582, 2.5, 3.5,
      0.01, 0.004582, 0.0045,
      -0.03, 0.125, -0.0165, 0.0165, 2, 2, 1, 0, 1,
      0.100418, 0, 8, 45,
    ]);
    const e = decodeLensesEval(edge);
    assert.equal(e.focusNearM, 0);
    assert.equal(e.focusAccommM, 0);

    const spec = Float64Array.from([
      1, 0.333, 0.25, -1.0, 4.0, 0, 0, 0, 3.0, 0, 0, 0, 1.0, 1.0, 0.0,
      -1.12, 1.48, -0.58, 0.58, 2, 2, 1, 0, 0,
    ]);
    const s = decodeLensesEval(spec);
    assert.equal(s.focusNearM, 0);
    assert.equal(s.focusAccommM, 0);
  });

  // Decodes Descartes rainbow primary, secondary, and Alexander band metrics for the raindrop bench.
  it("decodes raindrop rainbow angles and reflection count from header", () => {
    const raw = Float64Array.from([
      3, 42.3698, 41.7882, 41.0710, 50.3651, 51.4136, 52.7088, 9.6255,
      41.7882, 51.4136, 0.8598, 0.9499, 42.0297, 2, 1.2988,
      -2.45, 1.45, -1.45, 1.45, 256, 192, 1, 0, 0,
    ]);
    const res = decodeLensesEval(raw);
    assert.equal(res.bench, "raindrop");
    assert.equal(res.primaryRedDeg, 42.3698);
    assert.equal(res.primaryGreenDeg, 41.7882);
    assert.equal(res.primaryBlueDeg, 41.0710);
    assert.equal(res.secondaryGreenDeg, 51.4136);
    assert.equal(res.alexanderBandDeg, 9.6255);
    assert.equal(res.descartesPrimaryDeg, 41.7882);
    assert.equal(res.descartesSecondaryDeg, 51.4136);
    assert.equal(res.textbookPrimaryDeg, 42.0297);
    assert.equal(res.internalReflections, 2);
    assert.equal(res.primarySpreadDeg, 1.2988);
  });

  // Decodes anamorphic cylinder and cone mirror mode and half-angle slots from header.
  it("decodes anamorphic cylinder and cone mirror mode and angle from header", () => {
    const cylRaw = new Float64Array(24);
    cylRaw[0] = 2;
    cylRaw[1] = 0.04;
    cylRaw[11] = 0;
    const cyl = decodeLensesEval(cylRaw);
    assert.equal(cyl.bench, "anamorphic");
    assert.equal(cyl.anamorphicMirror, ANAMORPHIC_MIRRORS[0]);
    assert.equal(cyl.coneHalfAngleDeg, 0);

    const coneRaw = new Float64Array(24);
    coneRaw[0] = 2;
    coneRaw[1] = 0.069;
    coneRaw[10] = 30;
    coneRaw[11] = 1;
    const cone = decodeLensesEval(coneRaw);
    assert.equal(cone.bench, "anamorphic");
    assert.equal(cone.anamorphicMirror, ANAMORPHIC_MIRRORS[1]);
    assert.equal(cone.coneHalfAngleDeg, 30);
  });
});

describe("createLensesBench", () => {
  // Wraps all lenses C-ABI setters, eval RGBA splitting, and idempotent free.
  it("delegates bench setters eval multi-view RGBA buffers and free", () => {
    const state = { bench: 0, f: 0.05, u: 0.04, edge: 0, form: 0, mode: 0, eyePoint: 1.0, worn: 0, radius: 0.04, mirrorKind: 0, coneAngleRad: 0, raindropK: 1, freeCount: 0 };
    const exports = makeFakeOpticsExports({
      optics_lenses_set_bench: (_h, b) => { state.bench = b; return 0; },
      optics_lenses_set_magnifier: (_h, f, u) => { state.f = f; state.u = u; return 0; },
      optics_lenses_set_aberration: (_h, e, fm) => { state.edge = e; state.form = fm; return 0; },
      optics_lenses_set_spectacles: (_h, m, e, w) => { state.mode = m; state.eyePoint = e; state.worn = w; return 0; },
      optics_lenses_set_anamorphic: (_h, r) => { state.radius = r; return 0; },
      optics_lenses_set_anamorphic_mirror: (_h, k, a) => { state.mirrorKind = k; state.coneAngleRad = a; return 0; },
      optics_lenses_set_raindrop: (_h, k) => { state.raindropK = k; return 0; },
      optics_lenses_free: () => { state.freeCount += 1; return 0; },
      optics_lenses_eval: () => {
        const f64 = new Float64Array(exports.memory.buffer, 64, 24);
        f64.set([
          state.bench, state.f, state.u, 0.05, 1.8, 0, 0, 0, 0, 0, 0, 0,
          state.eyePoint, state.worn, state.mode,
          -0.1, 0.5, -0.02, 0.4, 2, 2, state.bench === 2 ? 2 : 1, 0, 0,
        ]);
        const rgba = new Uint8Array(exports.memory.buffer, 512, 32);
        rgba.fill(33, 0, 16);
        rgba.fill(199, 16, 32);
        return 0;
      },
      optics_out_ptr: () => 64,
      optics_out_len: () => 24,
      optics_rgba_ptr: () => 512,
      optics_rgba_len: () => (state.bench === 2 ? 32 : 16),
    });

    const api = opticsFromExports(exports);
    const bench = new api.LensesBench();
    bench.setBench("unknown");
    bench.setMagnifier({ focalLengthM: 0.08, objectDistanceM: 0.06, apertureM: 0.03 });
    bench.setAberration({ edgeRays: true, lensForm: "best-form" });
    assert.equal(state.edge, 1);
    assert.equal(state.form, 2);
    bench.setAberration({ edgeRays: false, lensForm: "unknown" });
    assert.equal(state.edge, 0);
    assert.equal(state.form, 0);
    const magEv = bench.eval();
    assert.equal(magEv.bench, "magnifier");
    assert.equal(magEv.focalLengthM, 0.08);
    assert.equal(magEv.objectDistanceM, 0.06);
    assert.equal(magEv.views.length, 1);

    bench.setBench("spectacles");
    bench.setSpectacles({ mode: "distance", eyePointM: 0.5, worn: true });
    const distEv = bench.eval();
    assert.equal(distEv.bench, "spectacles");
    assert.equal(distEv.submode, 1);
    assert.equal(distEv.eyePointM, 0.5);
    assert.equal(distEv.worn, true);

    bench.setSpectacles({ mode: "reading", eyePointM: 1.0, worn: false });
    const readEv = bench.eval();
    assert.equal(readEv.submode, 0);
    assert.equal(readEv.eyePointM, 1.0);
    assert.equal(readEv.worn, false);

    bench.setBench("anamorphic");
    bench.setAnamorphic({ radiusM: 0.04, heightM: 0.12, eyeHeightM: 0.36, eyeDistanceM: 0.44 });
    bench.setAnamorphicMirror({ mirror: "cone", coneHalfAngleDeg: 30 });
    assert.equal(state.mirrorKind, 1);
    assert.ok(Math.abs(state.coneAngleRad - Math.PI / 6) < 1e-12);
    bench.setAnamorphicMirror({ mirror: "cylinder", coneHalfAngleDeg: 25 });
    assert.equal(state.mirrorKind, 0);
    const anamEv = bench.eval();
    assert.equal(anamEv.bench, "anamorphic");
    assert.equal(anamEv.views.length, 2);
    assert.equal(anamEv.views[0][0], 33);
    assert.equal(anamEv.views[1][0], 199);

    bench.setBench("raindrop");
    bench.setRaindrop({ internalReflections: 2 });
    assert.equal(state.raindropK, 2);
    bench.setRaindrop({ internalReflections: 1 });
    assert.equal(state.raindropK, 1);
    const dropEv = bench.eval();
    assert.equal(dropEv.bench, "raindrop");

    bench.free();
    bench.free();
    assert.equal(bench.handle, 0);
  });

  // Surfaces the bridge error message when optics_lenses_new returns handle 0.
  it("throws bridge last error when handle allocation fails", () => {
    const Bench = createLensesBench(
      { optics_lenses_new: () => 0 },
      { lastError: () => "out of handles" },
    );
    assert.throws(() => new Bench(), /out of handles/);
  });
});
