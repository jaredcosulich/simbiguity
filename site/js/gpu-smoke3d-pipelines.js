// gpu-smoke3d-pipelines.js — PCG32 RNG, 3D multigrid coarsening and uniform
// slot packing, and compute pipeline/layout creation for `GpuSmoke3dSim`.

import { gpuBufferUsage } from "./gpu-sim-buffers.js";

const STAGE_COMPUTE = () => globalThis.GPUShaderStage?.COMPUTE ?? 4;
export const UNIFORM_ALIGN = 256;
export const MAX_STEP_BATCH = 64;

const PCG_MULT = 6364136223846793005n;
const PCG_STREAM = 0xda3e39cb94b95bdbn;
const MASK64 = 0xffffffffffffffffn;
const MASK32 = 0xffffffffn;
const TWO_POW_NEG_53 = 1 / 9007199254740992;

/** Exact JS twin of `simbiguity_core::Rng` (PCG32) for bit-matched emitter wobble. */
export class Pcg32 {
  constructor(seed) {
    this.state = 0n;
    this.inc = ((PCG_STREAM << 1n) | 1n) & MASK64;
    this.nextU32();
    this.state = (this.state + BigInt(Math.trunc(seed))) & MASK64;
    this.nextU32();
  }

  nextU32() {
    const old = this.state;
    this.state = (old * PCG_MULT + this.inc) & MASK64;
    const xorshifted = Number((((old >> 18n) ^ old) >> 27n) & MASK32);
    const rot = Number((old >> 59n) & 31n);
    return ((xorshifted >>> rot) | (xorshifted << ((32 - rot) & 31))) >>> 0;
  }

  nextF64() {
    const hi = BigInt(this.nextU32());
    const lo = BigInt(this.nextU32());
    return Number(((hi << 32n) | lo) >> 11n) * TWO_POW_NEG_53;
  }

  range(lo, hi) {
    return lo + (hi - lo) * this.nextF64();
  }
}

/** Computes 3D dispatch workgroup counts for 4×4×4 compute kernels. */
export function wg3(x, y, z) {
  return [
    Math.max(1, Math.ceil(x / 4)),
    Math.max(1, Math.ceil(y / 4)),
    Math.max(1, Math.ceil(z / 4)),
  ];
}

/** Returns whether a multigrid level with `dims` can be coarsened further. */
export function canCoarsen(dims) {
  const activeMin = Math.min(...dims.filter((n) => n > 1));
  return activeMin > 2 && dims[0] * dims[1] * dims[2] > 16;
}

/** Halves each active dimension (rounding up) for the next multigrid level. */
export function coarsenDims(dims) {
  return dims.map((n) => (n > 1 ? Math.ceil(n / 2) : 1));
}

/** Coarsens cell-kind labels (0 solid, 1 interior, 2 Dirichlet) following McAdams priority. */
export function buildCoarseKinds(fineKinds, fineDims, coarseDims) {
  const [fnx, fny, fnz] = fineDims;
  const [cnx, cny, cnz] = coarseDims;
  const out = new Uint32Array(cnx * cny * cnz);
  for (let ck = 0; ck < cnz; ck++) {
    const fkLo = fnz > 1 ? ck * 2 : 0;
    const fkHi = fnz > 1 ? Math.min(fkLo + 2, fnz) : 1;
    for (let cj = 0; cj < cny; cj++) {
      const fjLo = fny > 1 ? cj * 2 : 0;
      const fjHi = fny > 1 ? Math.min(fjLo + 2, fny) : 1;
      for (let ci = 0; ci < cnx; ci++) {
        const fiLo = fnx > 1 ? ci * 2 : 0;
        const fiHi = fnx > 1 ? Math.min(fiLo + 2, fnx) : 1;
        let hasDir = false;
        let hasInt = false;
        for (let fk = fkLo; fk < fkHi; fk++) {
          for (let fj = fjLo; fj < fjHi; fj++) {
            const base = fnx * (fj + fny * fk);
            for (let fi = fiLo; fi < fiHi; fi++) {
              const k = fineKinds[base + fi];
              if (k === 2) hasDir = true;
              else if (k === 1) hasInt = true;
            }
          }
        }
        out[ci + cnx * (cj + cny * ck)] = hasDir ? 2 : hasInt ? 1 : 0;
      }
    }
  }
  return out;
}

/** Builds fine-level (level 0) cell kinds from the Rust-packed 48-float `params` block. */
export function buildLevel0Kinds(params) {
  const nx = Math.round(params[0]);
  const ny = Math.round(params[1]);
  const nz = Math.round(params[2]);
  const h = params[3];
  const hasSolid = params[35] >= 0.5;
  const loX = params[32], loY = params[33], loZ = params[34];
  const hiX = params[36], hiY = params[37], hiZ = params[38];
  const kinds = new Uint32Array(nx * ny * nz);
  if (!hasSolid) {
    kinds.fill(1);
    return kinds;
  }
  for (let k = 0; k < nz; k++) {
    const pz = (k + 0.5) * h;
    for (let j = 0; j < ny; j++) {
      const py = (j + 0.5) * h;
      const row = nx * (j + ny * k);
      for (let i = 0; i < nx; i++) {
        const px = (i + 0.5) * h;
        const solid = px >= loX && px <= hiX && py >= loY && py <= hiY && pz >= loZ && pz <= hiZ;
        kinds[row + i] = solid ? 0 : 1;
      }
    }
  }
  return kinds;
}

/** Creates all bind-group layouts and compute pipelines for `smoke3d.wgsl`. */
export function createSmoke3dPipelines(device, mod) {
  const vis = STAGE_COMPUTE();
  const g0Layout = device.createBindGroupLayout({
    label: "smoke3d-g0",
    entries: [
      { binding: 0, visibility: vis, buffer: { type: "uniform" } },
      { binding: 1, visibility: vis, buffer: { type: "uniform", hasDynamicOffset: true } },
    ],
  });

  const ro = (b) => ({ binding: b, visibility: vis, buffer: { type: "read-only-storage" } });
  const rw = (b) => ({ binding: b, visibility: vis, buffer: { type: "storage" } });
  const mgU = { binding: 10, visibility: vis, buffer: { type: "uniform", hasDynamicOffset: true } };

  const mkLayout = (label, entries) => device.createBindGroupLayout({ label, entries });
  const layouts = {
    g0: g0Layout,
    advectScalars: mkLayout("s3d-adv-sc", [ro(0), ro(1), ro(2), ro(3), ro(4), rw(5), rw(6)]),
    advectFaces: mkLayout("s3d-adv-fc", [ro(0), ro(1), ro(2), rw(7), rw(8), rw(9)]),
    emitterCells: mkLayout("s3d-emit", [rw(5), rw(6)]),
    forces: mkLayout("s3d-forces", [ro(3), ro(4), rw(7), rw(8), rw(9)]),
    vortCurl: mkLayout("s3d-vcurl", [ro(0), ro(1), ro(2), rw(5), rw(7), rw(8), rw(9)]),
    vortApply: mkLayout("s3d-vapp", [ro(0), ro(1), ro(2), ro(3), rw(7), rw(8), rw(9)]),
    divergence: mkLayout("s3d-div", [ro(0), ro(1), ro(2), rw(5), rw(6)]),
    mgSmooth: mkLayout("s3d-mgs", [mgU, ro(11), ro(12), ro(13), rw(14)]),
    mgTransfer: mkLayout("s3d-mgt", [mgU, ro(11), ro(13), rw(14)]),
    subGrad: mkLayout("s3d-subg", [ro(0), rw(7), rw(8), rw(9)]),
    cool: mkLayout("s3d-cool", [rw(5), rw(6)]),
    lightTrans: mkLayout("s3d-light", [ro(3), rw(5)]),
    packVol: mkLayout("s3d-pack", [
      ro(0), ro(3), ro(4),
      { binding: 15, visibility: vis, storageTexture: { access: "write-only", format: "rgba16float", viewDimension: "3d" } },
    ]),
    reduce0: mkLayout("s3d-red0", [ro(0), ro(1), ro(2), ro(3), rw(16)]),
    reduceN: mkLayout("s3d-redn", [mgU, rw(16), ro(17)]),
  };

  const mkPipe = (ep, g1) =>
    device.createComputePipeline({
      label: `smoke3d-${ep}`,
      layout: device.createPipelineLayout({ bindGroupLayouts: [g0Layout, g1] }),
      compute: { module: mod, entryPoint: ep },
    });

  const pipes = {
    advectScalars: mkPipe("advect_scalars", layouts.advectScalars),
    advectFaces: mkPipe("advect_faces", layouts.advectFaces),
    emitterCells: mkPipe("apply_emitter_cells", layouts.emitterCells),
    forces: mkPipe("apply_forces", layouts.forces),
    vortCurl: mkPipe("vorticity_curl", layouts.vortCurl),
    vortApply: mkPipe("vorticity_apply", layouts.vortApply),
    divergence: mkPipe("divergence", layouts.divergence),
    mgSmooth: mkPipe("mg_smooth", layouts.mgSmooth),
    mgRestrict: mkPipe("mg_restrict", layouts.mgTransfer),
    mgProlong: mkPipe("mg_prolong", layouts.mgTransfer),
    mgCoarse: mkPipe("mg_coarse", layouts.mgTransfer),
    subGrad: mkPipe("subtract_gradient", layouts.subGrad),
    cool: mkPipe("cool", layouts.cool),
    lightTrans: mkPipe("light_transmittance", layouts.lightTrans),
    packVol: mkPipe("pack_volume", layouts.packVol),
    reduce0: mkPipe("reduce_stats", layouts.reduce0),
    reduceN: mkPipe("reduce_stats_pass", layouts.reduceN),
  };
  return { layouts, pipes };
}

/** Allocates coarse multigrid levels, uniform slot table, and reduction pass metadata. */
export function buildSmoke3dMultigrid(sim) {
  const { host, device, nx, ny, nz } = sim;
  const levels = [{ dims: [nx, ny, nz], isL0: true, kindsBuf: sim.dummyKinds }];
  let curKinds = buildLevel0Kinds(sim.params);
  while (canCoarsen(levels[levels.length - 1].dims)) {
    const fineDims = levels[levels.length - 1].dims;
    const coarseDims = coarsenDims(fineDims);
    const nextKinds = buildCoarseKinds(curKinds, fineDims, coarseDims);
    const count = coarseDims[0] * coarseDims[1] * coarseDims[2];
    const kindsBuf = host.createStorageBuffer(count * 4, `s3d-mg-k-${levels.length}`);
    device.queue.writeBuffer(kindsBuf, 0, nextKinds);
    levels.push({
      dims: coarseDims,
      isL0: false,
      kindsBuf,
      xBuf: host.createStorageBuffer(count * 4, `s3d-mg-x-${levels.length}`),
      bBuf: host.createStorageBuffer(count * 4, `s3d-mg-b-${levels.length}`),
      tmpBuf: host.createStorageBuffer(count * 4, `s3d-mg-t-${levels.length}`),
      resBuf: host.createStorageBuffer(count * 4, `s3d-mg-r-${levels.length}`),
    });
    curKinds = nextKinds;
  }

  const mgSlots = [];
  const addSlot = (dims, flags, partnerDims, extra, omega, rScale, axisW = [1, 1, 1], openW = [1, 1, 1]) => {
    const idx = mgSlots.length;
    mgSlots.push({ dims, flags, partnerDims, extra, omega, rScale, axisW, openW });
    return idx * UNIFORM_ALIGN;
  };

  for (let l = 0; l < levels.length; l++) {
    const lv = levels[l];
    const l0Bit = lv.isL0 ? 1 : 0;
    const coarseZeroBit = lv.isL0 ? 0 : 2;
    const scale4 = 4 ** l;
    const rx = lv.dims[0] / nx;
    const ry = lv.dims[1] / ny;
    const rz = lv.dims[2] / nz;
    const axisW = [rx * rx * scale4, ry * ry * scale4, rz * rz * scale4];
    const openW = [
      axisW[0] * (2.0 / (1.0 + rx)),
      axisW[1] * (2.0 / (1.0 + ry)),
      axisW[2] * (2.0 / (1.0 + rz)),
    ];
    lv.offPre0 = addSlot(lv.dims, l0Bit | coarseZeroBit, [0, 0, 0], 0, sim.omega0, 1.0, axisW, openW);
    lv.offPre1 = addSlot(lv.dims, l0Bit, [0, 0, 0], 0, sim.omega1, 1.0, axisW, openW);
    lv.offRes = addSlot(lv.dims, l0Bit | 4, [0, 0, 0], 0, 0.0, 1.0, axisW, openW);
    lv.offPost1 = addSlot(lv.dims, l0Bit, [0, 0, 0], 0, sim.omega1, 1.0, axisW, openW);
    lv.offPost0 = addSlot(lv.dims, l0Bit, [0, 0, 0], 0, sim.omega0, 1.0, axisW, openW);
    if (l + 1 < levels.length) {
      const nextDims = levels[l + 1].dims;
      const rScale = 4.0 * (nextDims[0] / lv.dims[0]) * (nextDims[1] / lv.dims[1]) * (nextDims[2] / lv.dims[2]);
      lv.offRestrict = addSlot(nextDims, 0, lv.dims, 0, 0.0, rScale, axisW, openW);
      lv.offProlong = addSlot(lv.dims, l0Bit, nextDims, 0, 0.0, 1.0, axisW, openW);
    }
    if (l === levels.length - 1) {
      lv.offCoarse = addSlot(lv.dims, 0, [0, 0, 0], 0, sim.coarseOmega, 1.0, axisW, openW);
    }
  }

  const reducePasses = [];
  let cnt = Math.max(1, Math.ceil(sim.cellCount / 64));
  while (cnt > 1) {
    const nextCnt = Math.max(1, Math.ceil(cnt / 64));
    const off = addSlot([0, 0, 0], 0, [0, 0, 0], cnt, 0.0, 1.0);
    reducePasses.push({ inCount: cnt, outCount: nextCnt, off });
    cnt = nextCnt;
  }

  const U = gpuBufferUsage();
  const mgUniformBuf = device.createBuffer({
    label: "s3d-mg-u",
    size: Math.max(UNIFORM_ALIGN, mgSlots.length * UNIFORM_ALIGN),
    usage: U.UNIFORM | U.COPY_DST,
  });
  const raw = new ArrayBuffer(mgSlots.length * UNIFORM_ALIGN);
  const u32 = new Uint32Array(raw);
  const f32 = new Float32Array(raw);
  for (let s = 0; s < mgSlots.length; s++) {
    const base = (s * UNIFORM_ALIGN) / 4;
    const sl = mgSlots[s];
    u32[base + 0] = sl.dims[0];
    u32[base + 1] = sl.dims[1];
    u32[base + 2] = sl.dims[2];
    u32[base + 3] = sl.flags;
    u32[base + 4] = sl.partnerDims[0];
    u32[base + 5] = sl.partnerDims[1];
    u32[base + 6] = sl.partnerDims[2];
    u32[base + 7] = sl.extra;
    f32[base + 8] = sl.omega;
    f32[base + 9] = sl.rScale;
    f32[base + 12] = sl.axisW[0];
    f32[base + 13] = sl.axisW[1];
    f32[base + 14] = sl.axisW[2];
    f32[base + 16] = sl.openW[0];
    f32[base + 17] = sl.openW[1];
    f32[base + 18] = sl.openW[2];
  }
  device.queue.writeBuffer(mgUniformBuf, 0, raw);
  return { mgLevels: levels, reducePasses, mgUniformBuf };
}
