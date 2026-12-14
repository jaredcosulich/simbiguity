import { bridgeFromExports, loadBridge } from "./bridge.js";

export const ENGINE = "optics";
export const ABI_VERSION = 1;

export const EXPORTS = Object.freeze([
  "optics_abi_version",
  "optics_fresnel_transmittance",
  "optics_last_error_len",
  "optics_last_error_ptr",
  "optics_out_len",
  "optics_out_ptr",
  "optics_pool_add_source",
  "optics_pool_calm",
  "optics_pool_depth_profile",
  "optics_pool_drop",
  "optics_pool_eval",
  "optics_pool_free",
  "optics_pool_new",
  "optics_pool_set_lens",
  "optics_pool_step",
  "optics_rgba_len",
  "optics_rgba_ptr",
]);

export function decodePoolEval(buf) {
  return {
    nx: buf[0] | 0,
    ny: buf[1] | 0,
    flatIrradiance: buf[2],
    transmittance: buf[3],
    meanRatio: buf[4],
    peakRatio: buf[5],
    incidentPower: buf[6],
    transmittedPower: buf[7],
    totalFloorPower: buf[8],
    time: buf[9],
    lensFocalDepth: buf[10],
    surfaceMaxAbs: buf[11],
  };
}

export function decodeDepthProfile(buf) {
  const points = [];
  for (let i = 0; i + 1 < buf.length; i += 2) {
    points.push({ depth: buf[i], peakRatio: buf[i + 1] });
  }
  return points;
}

function wrapBridge(bridge) {
  const wasm = bridge.exports;

  class CausticPool {
    constructor(nx = 128, ny = 128, cellSize = 0.015) {
      const handle = wasm.optics_pool_new(nx, ny, cellSize) >>> 0;
      if (handle === 0) throw new Error(bridge.lastError());
      this.handle = handle;
      this.nx = nx;
      this.ny = ny;
      this.cellSize = cellSize;
    }

    free() {
      if (this.handle !== 0) {
        bridge.check(wasm.optics_pool_free(this.handle));
        this.handle = 0;
      }
    }

    calm() {
      bridge.check(wasm.optics_pool_calm(this.handle));
    }

    addSource(x, y, frequency, amplitude) {
      bridge.check(wasm.optics_pool_add_source(this.handle, x, y, frequency, amplitude));
    }

    drop(x, y, radius, amplitude) {
      bridge.check(wasm.optics_pool_drop(this.handle, x, y, radius, amplitude));
    }

    step(steps = 1) {
      bridge.check(wasm.optics_pool_step(this.handle, steps));
    }

    setLens(radius = 0.25, aperture = 0.08) {
      bridge.check(wasm.optics_pool_set_lens(this.handle, radius, aperture));
    }

    eval({ sunAltDeg = 75, sunAzDeg = 25, depth = 1.0, nWater = 1.333 } = {}) {
      bridge.check(wasm.optics_pool_eval(this.handle, sunAltDeg, sunAzDeg, depth, nWater));
      const metrics = decodePoolEval(bridge.f64(wasm.optics_out_ptr(), wasm.optics_out_len()));
      const rgbaLen = wasm.optics_rgba_len();
      const half = rgbaLen >> 1;
      const all = bridge.u8(wasm.optics_rgba_ptr(), rgbaLen);
      return {
        metrics,
        surfaceRgba: new Uint8ClampedArray(all.buffer, all.byteOffset, half),
        floorRgba: new Uint8ClampedArray(all.buffer, all.byteOffset + half, half),
      };
    }

    depthProfile({
      sunAltDeg = 75,
      sunAzDeg = 25,
      nWater = 1.333,
      minDepth = 0.25,
      maxDepth = 2.5,
      samples = 24,
    } = {}) {
      bridge.check(
        wasm.optics_pool_depth_profile(
          this.handle,
          sunAltDeg,
          sunAzDeg,
          nWater,
          minDepth,
          maxDepth,
          samples,
        ),
      );
      return decodeDepthProfile(bridge.f64(wasm.optics_out_ptr(), wasm.optics_out_len()));
    }
  }

  return {
    bridge,
    CausticPool,
    fresnelTransmittance(cosI, n1 = 1.0, n2 = 1.333) {
      return wasm.optics_fresnel_transmittance(cosI, n1, n2);
    },
  };
}

export function opticsFromExports(exports) {
  const bridge = bridgeFromExports(exports, {
    engine: ENGINE,
    abiVersion: ABI_VERSION,
    exports: EXPORTS,
  });
  return wrapBridge(bridge);
}

export async function loadOptics(
  url = new URL("../../pkg/simbiguity_optics_wasm.wasm", import.meta.url),
) {
  const bridge = await loadBridge(url, {
    engine: ENGINE,
    abiVersion: ABI_VERSION,
    exports: EXPORTS,
  });
  return wrapBridge(bridge);
}
