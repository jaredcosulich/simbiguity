// Pure ES module defining the binary layout shared between Rust (`xtask/src/webgpu_pack.rs`),
// the Node runner (`scripts/webgpu-prototype/runner.js`), the in-page WebGPU compute path
// tracer, and the standalone hardware benchmark (`scripts/webgpu-prototype/browser-bench.html`).
// Zero Node-only imports so it runs identically in Node and browsers.

/** Expected magic word in `scene.bin` ("WGPT" little-endian). */
export const SCENE_BIN_MAGIC = 0x57475054;
/** Supported binary format version for `scene.bin`. */
export const SCENE_BIN_VERSION = 1;
/** Byte length of the WGSL `Params` uniform buffer (6 vec4 + mat4x4 = 160 bytes). */
export const PARAMS_BYTE_LENGTH = 160;

/**
 * Parses and validates the 20-word (80-byte) header of `scene.bin`,
 * returning section counts and byte offsets.
 */
export function parseSceneBinHeader(arrayBuffer) {
  if (!arrayBuffer || arrayBuffer.byteLength < 80) {
    throw new Error(`scene.bin too short: expected >= 80 bytes, got ${arrayBuffer?.byteLength ?? 0}`);
  }
  const hdr = new Uint32Array(arrayBuffer, 0, 20);
  if (hdr[0] !== SCENE_BIN_MAGIC) {
    throw new Error(`Invalid scene.bin magic: 0x${hdr[0].toString(16)}`);
  }
  if (hdr[1] !== SCENE_BIN_VERSION) {
    throw new Error(`Unsupported scene.bin version: ${hdr[1]}`);
  }
  const totalBytes = hdr[18];
  if (totalBytes > arrayBuffer.byteLength) {
    throw new Error(`Truncated scene.bin: header expects ${totalBytes} bytes, buffer has ${arrayBuffer.byteLength}`);
  }
  return {
    bvhNodeCount: hdr[2],
    triCount: hdr[3],
    matCount: hdr[4],
    lightCount: hdr[5],
    areaLightCount: hdr[6],
    fresnelLutCount: hdr[7],
    essLutLen: hdr[8],
    iesProfileCount: hdr[9],
    bvhOff: hdr[10],
    triOff: hdr[11],
    matOff: hdr[12],
    lightOff: hdr[13],
    areaOff: hdr[14],
    fresnelOff: hdr[15],
    essOff: hdr[16],
    iesOff: hdr[17],
    totalBytes,
  };
}

/**
 * Combines the `E_ss`, spectral Fresnel, and IES sections of `scene.bin` into
 * one contiguous `Uint8Array` (keeping total WGSL storage bindings at 8) and
 * returns their `f32` element offsets.
 */
export function combineLutSections(arrayBuffer, header) {
  const essBytes = new Uint8Array(arrayBuffer, header.essOff, header.iesOff - header.essOff);
  const fresnelBytes = new Uint8Array(arrayBuffer, header.fresnelOff, header.essOff - header.fresnelOff);
  const iesBytes = new Uint8Array(arrayBuffer, header.iesOff, header.totalBytes - header.iesOff);
  const essOffF32 = 0;
  const fresnelOffF32 = essBytes.byteLength / 4;
  const iesOffF32 = fresnelOffF32 + fresnelBytes.byteLength / 4;
  const total = essBytes.byteLength + fresnelBytes.byteLength + iesBytes.byteLength;
  const combined = new Uint8Array(Math.max(16, total));
  combined.set(essBytes, 0);
  combined.set(fresnelBytes, essBytes.byteLength);
  combined.set(iesBytes, essBytes.byteLength + fresnelBytes.byteLength);
  return {
    bytes: combined,
    essOffF32,
    fresnelOffF32,
    iesOffF32,
  };
}

/**
 * Packs the 160-byte WGSL `Params` uniform buffer for a progressive path-tracer pass.
 */
export function buildParamsUniformBuffer({
  width,
  height,
  passIndex = 0,
  seed = 0,
  header,
  meta,
  lutOffsets,
}) {
  const raw = new ArrayBuffer(PARAMS_BYTE_LENGTH);
  const u32 = new Uint32Array(raw);
  const f32 = new Float32Array(raw);

  const exposureScale = meta.exposureScale;
  const indirectCap = 6.0 / Math.max(exposureScale, 1e-12);
  u32[0] = width >>> 0;
  u32[1] = height >>> 0;
  u32[2] = passIndex >>> 0;
  u32[3] = seed >>> 0;
  u32[4] = header.triCount >>> 0;
  u32[5] = header.bvhNodeCount >>> 0;
  u32[6] = header.lightCount >>> 0;
  u32[7] = header.areaLightCount >>> 0;
  u32[8] = lutOffsets.essOffF32 >>> 0;
  u32[9] = lutOffsets.fresnelOffF32 >>> 0;
  u32[10] = lutOffsets.iesOffF32 >>> 0;
  u32[11] = 0;

  f32[12] = meta.eye[0];
  f32[13] = meta.eye[1];
  f32[14] = meta.eye[2];
  f32[15] = exposureScale;
  f32[16] = meta.fallbackDir[0];
  f32[17] = meta.fallbackDir[1];
  f32[18] = meta.fallbackDir[2];
  f32[19] = meta.ev100;
  f32[20] = meta.sky[0];
  f32[21] = meta.sky[1];
  f32[22] = meta.sky[2];
  f32[23] = indirectCap;
  for (let i = 0; i < 16; i++) {
    f32[24 + i] = meta.invVp[i];
  }
  return { raw, u32, f32 };
}

/**
 * Normalizes a `GPUAdapter`'s `.info` object into a plain JSON-serializable summary.
 */
export function formatAdapterInfo(adapter) {
  if (!adapter?.info) return null;
  return {
    vendor: adapter.info.vendor || "",
    architecture: adapter.info.architecture || "",
    device: adapter.info.device || "",
    description: adapter.info.description || "",
    isFallbackAdapter: Boolean(adapter.info.isFallbackAdapter),
  };
}
