// optics-lenses.js — Lenses & Mirrors bench decoder and handle wrapper for
// simbiguity_optics_wasm. Split from optics.js to keep both modules concise.

export const LENS_BENCHES = Object.freeze(["magnifier", "spectacles", "anamorphic", "raindrop"]);
export const LENS_FORMS = Object.freeze(["flat-first", "curved-first", "best-form"]);
export const ANAMORPHIC_MIRRORS = Object.freeze(["cylinder", "cone"]);

/** Decodes raindrop-bench header fields when `isRaindrop` is true, else zeros. */
function decodeRaindropFields(buf, isRaindrop) {
  return {
    primaryRedDeg: isRaindrop ? buf[1] : 0,
    primaryGreenDeg: isRaindrop ? buf[2] : 0,
    primaryBlueDeg: isRaindrop ? buf[3] : 0,
    secondaryRedDeg: isRaindrop ? buf[4] : 0,
    secondaryGreenDeg: isRaindrop ? buf[5] : 0,
    secondaryBlueDeg: isRaindrop ? buf[6] : 0,
    alexanderBandDeg: isRaindrop ? buf[7] : 0,
    descartesPrimaryDeg: isRaindrop ? buf[8] : 0,
    descartesSecondaryDeg: isRaindrop ? buf[9] : 0,
    primaryImpact: isRaindrop ? buf[10] : 0,
    secondaryImpact: isRaindrop ? buf[11] : 0,
    textbookPrimaryDeg: isRaindrop ? buf[12] : 0,
    internalReflections: isRaindrop ? (Math.round(buf[13]) === 2 ? 2 : 1) : 1,
    primarySpreadDeg: isRaindrop ? buf[14] : 0,
  };
}

/** Decodes the f64 header, ray segments, and markers from `optics_lenses_eval`. */
export function decodeLensesEval(buf) {
  const segCount = buf[22] | 0;
  const markerCount = buf[23] | 0;
  const segments = [];
  let off = 24;
  for (let i = 0; i < segCount; i++, off += 6) {
    segments.push({
      x1: buf[off],
      y1: buf[off + 1],
      x2: buf[off + 2],
      y2: buf[off + 3],
      kind: buf[off + 4] | 0,
      style: buf[off + 5] | 0,
    });
  }
  const markers = [];
  for (let i = 0; i < markerCount; i++, off += 4) {
    markers.push({
      x: buf[off],
      y: buf[off + 1],
      kind: buf[off + 2] | 0,
      value: buf[off + 3],
    });
  }
  const bench = LENS_BENCHES[buf[0] | 0] ?? "magnifier";
  const isRaindrop = bench === "raindrop";
  const marginalMarker = markers.find((m) => m.kind === 8);
  const lensMarker = markers.find((m) => m.kind === 2);
  const edgeRays = Boolean(marginalMarker);
  const lensForm = edgeRays && lensMarker ? (LENS_FORMS[lensMarker.value | 0] ?? "flat-first") : "flat-first";
  const isCone = bench === "anamorphic" && buf[11] > 0.5;
  return {
    bench,
    focalLengthM: buf[1],
    objectDistanceM: buf[2],
    imageDistanceM: buf[3],
    magnification: buf[4],
    isReal: buf[5] > 0.5,
    isInverted: buf[6] > 0.5,
    atInfinity: buf[7] > 0.5,
    powerDioptres: buf[8],
    blurM: buf[9],
    magRelaxed: buf[10],
    magNearPoint: buf[11],
    eyePointM: buf[12],
    worn: buf[13] > 0.5,
    eyeHeightM: buf[13],
    submode: buf[14],
    edgeRays,
    lensForm,
    focusNearM: !edgeRays && bench === "magnifier" ? buf[13] : 0,
    focusAccommM: !edgeRays && bench === "magnifier" ? buf[14] : 0,
    anamorphicMirror: isCone ? "cone" : "cylinder",
    coneHalfAngleDeg: isCone ? buf[10] : 0,
    rayHeightM: edgeRays ? buf[12] : 0,
    lsaM: edgeRays ? buf[13] : 0,
    seidelLsaM: edgeRays ? buf[14] : 0,
    seidelCoeff: marginalMarker ? marginalMarker.value : 0,
    ...decodeRaindropFields(buf, isRaindrop),
    bounds: { xMin: buf[15], xMax: buf[16], yMin: buf[17], yMax: buf[18] },
    viewWidth: buf[19] | 0,
    viewHeight: buf[20] | 0,
    viewCount: buf[21] | 0,
    segments,
    markers,
  };
}

/** Builds a `LensesBench` class bound to `wasm` exports and `bridge`. */
export function createLensesBench(wasm, bridge) {
  return class LensesBench {
    constructor() {
      const handle = wasm.optics_lenses_new() >>> 0;
      if (handle === 0) throw new Error(bridge.lastError());
      this.handle = handle;
    }

    free() {
      if (this.handle !== 0) {
        bridge.check(wasm.optics_lenses_free(this.handle));
        this.handle = 0;
      }
    }

    setBench(bench = "magnifier") {
      const idx = LENS_BENCHES.indexOf(bench);
      bridge.check(wasm.optics_lenses_set_bench(this.handle, idx >= 0 ? idx : 0));
    }

    setMagnifier({ focalLengthM = 0.05, objectDistanceM = 0.04, apertureM = 0.03 } = {}) {
      bridge.check(
        wasm.optics_lenses_set_magnifier(this.handle, focalLengthM, objectDistanceM, apertureM),
      );
    }

    setAberration({ edgeRays = false, lensForm = "flat-first" } = {}) {
      const idx = LENS_FORMS.indexOf(lensForm);
      bridge.check(
        wasm.optics_lenses_set_aberration(this.handle, edgeRays ? 1 : 0, idx >= 0 ? idx : 0),
      );
    }

    setSpectacles({ mode = "reading", eyePointM = 1.0, worn = false } = {}) {
      bridge.check(
        wasm.optics_lenses_set_spectacles(
          this.handle,
          mode === "distance" ? 1 : 0,
          eyePointM,
          worn ? 1 : 0,
        ),
      );
    }

    setAnamorphic({ radiusM = 0.04, heightM = 0.12, eyeHeightM = 0.36, eyeDistanceM = 0.44 } = {}) {
      bridge.check(
        wasm.optics_lenses_set_anamorphic(this.handle, radiusM, heightM, eyeHeightM, eyeDistanceM),
      );
    }

    setAnamorphicMirror({ mirror = "cylinder", coneHalfAngleDeg = 30 } = {}) {
      const kind = mirror === "cone" ? 1 : 0;
      const rad = (coneHalfAngleDeg * Math.PI) / 180;
      bridge.check(wasm.optics_lenses_set_anamorphic_mirror(this.handle, kind, rad));
    }

    setRaindrop({ internalReflections = 1 } = {}) {
      const k = internalReflections === 2 ? 2 : 1;
      bridge.check(wasm.optics_lenses_set_raindrop(this.handle, k));
    }

    eval() {
      bridge.check(wasm.optics_lenses_eval(this.handle));
      const data = decodeLensesEval(bridge.f64(wasm.optics_out_ptr(), wasm.optics_out_len()));
      const stride = data.viewWidth * data.viewHeight * 4;
      const total = wasm.optics_rgba_len();
      const all = bridge.u8(wasm.optics_rgba_ptr(), total);
      const views = [];
      for (let i = 0; i < data.viewCount; i++) {
        views.push(new Uint8ClampedArray(all.buffer, all.byteOffset + i * stride, stride));
      }
      return { ...data, views };
    }
  };
}
