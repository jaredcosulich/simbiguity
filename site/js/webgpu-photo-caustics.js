// webgpu-photo-caustics.js — Photo-mode light-space caustic frame fitting,
// neutral binding fallback, caustic engine creation, and progressive photon
// pass dispatch helpers for `WebGpuPhotoExecutor`.

import { WebGpuCausticEngine } from "./wgpu-caustic-map.js";

function toBytes(buf) {
  if (!buf) return null;
  if (buf instanceof Uint8Array) return buf;
  if (ArrayBuffer.isView(buf)) return new Uint8Array(buf.buffer, buf.byteOffset, buf.byteLength);
  if (buf instanceof ArrayBuffer) return new Uint8Array(buf);
  return null;
}

/**
 * Fits a light-space caustic frame matrix (`Float32Array(16)`) directly from
 * a packed `WGPT` binary buffer's sun light and dielectric triangles, matching
 * `CausticFrame::fit_trace` in Rust. Returns `null` when no sun or dielectric
 * geometry is present.
 */
export function fitCausticFrameFromWgpt(bufferOrView, header, texels = 2048) {
  const bytes = toBytes(bufferOrView);
  if (!bytes || !header || header.lightCount === 0 || header.triCount === 0 || header.matCount === 0) {
    return null;
  }
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  let sunX = 0, sunY = 0, sunZ = 0, foundSun = false;
  for (let i = 0; i < header.lightCount; i++) {
    const off = header.lightOff + i * 80;
    const kind = Math.round(view.getFloat32(off + 12, true));
    const intensity = view.getFloat32(off + 28, true);
    if (kind === 0 && intensity > 0) {
      const lx = view.getFloat32(off + 0, true);
      const ly = view.getFloat32(off + 4, true);
      const lz = view.getFloat32(off + 8, true);
      const len = Math.hypot(lx, ly, lz);
      if (len > 1e-9) {
        sunX = lx / len;
        sunY = ly / len;
        sunZ = lz / len;
        foundSun = true;
        break;
      }
    }
  }
  if (!foundSun) return null;

  const isDielectric = new Uint8Array(header.matCount);
  let hasDielectric = false;
  for (let m = 0; m < header.matCount; m++) {
    const kind = Math.round(view.getFloat32(header.matOff + m * 128, true));
    if (kind === 2) {
      isDielectric[m] = 1;
      hasDielectric = true;
    }
  }
  if (!hasDielectric) return null;

  // Orthonormal basis matching `crate::pathtrace::basis(sun_dir)`.
  const hx = Math.abs(sunX) < 0.9 ? 1 : 0;
  const hy = Math.abs(sunX) < 0.9 ? 0 : 1;
  const hz = 0;
  let ux = sunY * hz - sunZ * hy;
  let uy = sunZ * hx - sunX * hz;
  let uz = sunX * hy - sunY * hx;
  const uLen = Math.hypot(ux, uy, uz);
  if (uLen <= 1e-12) return null;
  ux /= uLen; uy /= uLen; uz /= uLen;
  const vx = sunY * uz - sunZ * uy;
  const vy = sunZ * ux - sunX * uz;
  const vz = sunX * uy - sunY * ux;

  let uMin = Infinity, uMax = -Infinity;
  let vMin = Infinity, vMax = -Infinity;
  let yMin = Infinity, yMax = -Infinity;
  let sceneWMax = -Infinity;
  let casterTris = 0;

  for (let t = 0; t < header.triCount; t++) {
    const off = header.triOff + t * 112;
    const p0x = view.getFloat32(off + 0, true);
    const p0y = view.getFloat32(off + 4, true);
    const p0z = view.getFloat32(off + 8, true);
    const matIdx = view.getUint32(off + 12, true);
    const e1x = view.getFloat32(off + 16, true);
    const e1y = view.getFloat32(off + 20, true);
    const e1z = view.getFloat32(off + 24, true);
    const e2x = view.getFloat32(off + 32, true);
    const e2y = view.getFloat32(off + 36, true);
    const e2z = view.getFloat32(off + 40, true);
    const pts = [
      [p0x, p0y, p0z],
      [p0x + e1x, p0y + e1y, p0z + e1z],
      [p0x + e2x, p0y + e2y, p0z + e2z],
    ];
    for (let k = 0; k < 3; k++) {
      const w = pts[k][0] * sunX + pts[k][1] * sunY + pts[k][2] * sunZ;
      if (w > sceneWMax) sceneWMax = w;
    }
    if (matIdx < header.matCount && isDielectric[matIdx]) {
      casterTris += 1;
      for (let k = 0; k < 3; k++) {
        const px = pts[k][0], py = pts[k][1], pz = pts[k][2];
        const u = px * ux + py * uy + pz * uz;
        const v = px * vx + py * vy + pz * vz;
        if (u < uMin) uMin = u;
        if (u > uMax) uMax = u;
        if (v < vMin) vMin = v;
        if (v > vMax) vMax = v;
        if (py < yMin) yMin = py;
        if (py > yMax) yMax = py;
      }
    }
  }
  if (casterTris === 0 || !Number.isFinite(uMin)) return null;

  const pad = Math.max(yMax - yMin, 0.05);
  uMin -= pad; uMax += pad;
  vMin -= pad; vMax += pad;
  const span = Math.max(uMax - uMin, vMax - vMin, 1e-3);
  const cu = 0.5 * (uMin + uMax);
  const cv = 0.5 * (vMin + vMax);
  const finalUMin = cu - 0.5 * span;
  const finalVMin = cv - 0.5 * span;
  const invSpan = 1 / span;
  const wEmit = sceneWMax + 0.1;
  const res = Math.max(8, texels | 0);
  return new Float32Array([
    ux * invSpan, uy * invSpan, uz * invSpan, -finalUMin * invSpan,
    vx * invSpan, vy * invSpan, vz * invSpan, -finalVMin * invSpan,
    sunX, sunY, sunZ, wEmit,
    1.0, res, span, span,
  ]);
}

/** Allocates a 1×1 neutral white rgba16float fallback texture + linear-clamp sampler for `caustic_map`. */
export function createNeutralCausticBinding(device) {
  if (
    typeof device?.createTexture !== "function" ||
    typeof device?.createSampler !== "function" ||
    !globalThis.GPUTextureUsage
  ) {
    return { texture: null, view: null, sampler: null };
  }
  const tex = device.createTexture({
    size: [1, 1, 1],
    format: "rgba16float",
    usage: globalThis.GPUTextureUsage.TEXTURE_BINDING | globalThis.GPUTextureUsage.COPY_DST,
  });
  const oneHalf = new Uint16Array([0x3c00, 0x3c00, 0x3c00, 0x3c00]);
  device.queue?.writeTexture?.({ texture: tex }, oneHalf, { bytesPerRow: 8 }, [1, 1, 1]);
  const sampler = device.createSampler({
    magFilter: "linear",
    minFilter: "linear",
    addressModeU: "clamp-to-edge",
    addressModeV: "clamp-to-edge",
  });
  return { texture: tex, view: tex.createView(), sampler };
}

/** Opportunistically creates a `WebGpuCausticEngine` for Photo Mode on `device`. */
export async function createPhotoCausticEngine(device, { causticShaderCode, causticShaderUrl, fetchImpl } = {}) {
  if (!globalThis.GPUTextureUsage || typeof device?.createTexture !== "function") {
    return null;
  }
  try {
    return await WebGpuCausticEngine.create(device, {
      shaderCode: causticShaderCode ?? undefined,
      shaderUrl: causticShaderUrl,
      fetchImpl,
    });
  } catch {
    return null;
  }
}

/** Builds the bind-group entry array for `pathtrace.wgsl` (bindings 0..8 plus optional 9..10 caustics). */
export function buildPhotoBindGroupEntries(paramsBuf, sceneBufs, accumBuf, outBuf, causticView, causticSampler) {
  const entries = [
    { binding: 0, resource: { buffer: paramsBuf } },
    { binding: 1, resource: { buffer: sceneBufs.bvh } },
    { binding: 2, resource: { buffer: sceneBufs.tri } },
    { binding: 3, resource: { buffer: sceneBufs.mat } },
    { binding: 4, resource: { buffer: sceneBufs.light } },
    { binding: 5, resource: { buffer: sceneBufs.area } },
    { binding: 6, resource: { buffer: sceneBufs.lut } },
    { binding: 7, resource: { buffer: accumBuf } },
    { binding: 8, resource: { buffer: outBuf } },
  ];
  if (causticView && causticSampler) {
    entries.push(
      { binding: 9, resource: causticView },
      { binding: 10, resource: causticSampler },
    );
  }
  return entries;
}

/** Runs one progressive photon-map pass for Photo Mode and rebinds the caustic view if needed. */
export function stepPhotoCausticPass(exec) {
  if (
    !exec._causticEngine ||
    !exec._causticFrameMat ||
    exec._causticPassesDone >= exec._causticTargetPasses
  ) {
    return;
  }
  const cEnc = exec.device.createCommandEncoder();
  const passIdx = exec._causticPassesDone;
  exec._causticEngine.dispatch(cEnc, {
    resolution: exec._causticResolution,
    passIndex: passIdx,
    totalPasses: passIdx + 1,
    seed: exec._seed,
    jitter: true,
    clear: passIdx === 0,
    frameMat: exec._causticFrameMat,
  });
  exec.device.queue.submit([cEnc.finish()]);
  exec._causticPassesDone += 1;
  const nextView = exec._causticEngine.ratioView;
  if (nextView && exec._frame.boundCausticView !== nextView) {
    const entries = buildPhotoBindGroupEntries(
      exec._frame.paramsBuf,
      exec._sceneBufs,
      exec._frame.accumBuf,
      exec._frame.outBuf,
      nextView,
      exec._neutralCaustic.sampler,
    );
    exec._frame.bindGroup = exec.device.createBindGroup({
      layout: exec.pipeline.getBindGroupLayout(0),
      entries,
    });
    exec._frame.boundCausticView = nextView;
  }
}
