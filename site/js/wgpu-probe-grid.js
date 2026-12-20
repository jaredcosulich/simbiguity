// wgpu-probe-grid.js — Pure BVH root AABB -> automatic probe grid calculation,
// matching Rust `Probes::auto_for_bounds` so WebGPU GPU-traced probes stay
// active even when CPU probe prebaking is skipped.

/**
 * Computes an automatic wall-to-wall probe grid from a packed `WGPT` buffer's
 * root BVH AABB (`bvh_nodes[0]`), matching `Probes::auto_for_bounds` so WebGPU
 * GPU-traced probes stay active even when CPU probe prebaking is skipped.
 */
export function computeAutoProbeGridFromBvh(bytes, bvhOff) {
  if (!bytes || bvhOff + 32 > bytes.byteLength) return null;
  const dv = new DataView(bytes.buffer, bytes.byteOffset + bvhOff, 32);
  let minX = dv.getFloat32(0, true);
  let minY = dv.getFloat32(4, true);
  let minZ = dv.getFloat32(8, true);
  let maxX = dv.getFloat32(16, true);
  let maxY = dv.getFloat32(20, true);
  let maxZ = dv.getFloat32(24, true);
  if (
    !Number.isFinite(minX) || !Number.isFinite(minY) || !Number.isFinite(minZ) ||
    !Number.isFinite(maxX) || !Number.isFinite(maxY) || !Number.isFinite(maxZ)
  ) {
    return null;
  }
  const sx0 = maxX - minX;
  const sy0 = maxY - minY;
  const sz0 = maxZ - minZ;
  const maxExt = Math.max(sx0, sy0, sz0);
  if (!Number.isFinite(maxExt) || maxExt < 0.05) return null;
  if (maxExt > 80.0) {
    const cx = (minX + maxX) * 0.5;
    const cy = (minY + maxY) * 0.5;
    const cz = (minZ + maxZ) * 0.5;
    const hx = Math.min(sx0 * 0.5, 40.0);
    const hy = Math.min(sy0 * 0.5, 20.0);
    const hz = Math.min(sz0 * 0.5, 40.0);
    minX = cx - hx; maxX = cx + hx;
    minY = cy - hy; maxY = cy + hy;
    minZ = cz - hz; maxZ = cz + hz;
  }
  maxX = Math.max(maxX, minX + 0.4);
  maxY = Math.max(maxY, minY + 0.4);
  maxZ = Math.max(maxZ, minZ + 0.4);
  const fx = maxX - minX;
  const fy = maxY - minY;
  const fz = maxZ - minZ;
  const inset = Math.max(0.05, Math.min(0.22, Math.min(fx, fy, fz) * 0.08));
  const vol = Math.max(0.1, fx * fy * fz);
  let spacing = Math.max(1.0, Math.cbrt(vol / 48.0));
  const spanAxis = (s, sp) => {
    const ins = Math.max(0.0, Math.min(s * 0.25, inset));
    const span = s - 2.0 * ins;
    const n = Math.max(2, Math.round(span / sp) + 1);
    return [ins, span / (n - 1), n];
  };
  let ax = spanAxis(fx, spacing);
  let ay = spanAxis(fy, spacing);
  let az = spanAxis(fz, spacing);
  while (ax[2] * ay[2] * az[2] > 48) {
    spacing *= 1.1;
    ax = spanAxis(fx, spacing);
    ay = spanAxis(fy, spacing);
    az = spanAxis(fz, spacing);
  }
  const normalBias = Math.max(0.05, Math.min(0.18, spacing * 0.1));
  return {
    origin: new Float32Array([minX + ax[0], minY + ay[0], minZ + az[0], normalBias]),
    spacing: new Float32Array([ax[1], ay[1], az[1], ax[2] * ay[2]]),
    counts: new Float32Array([ax[2], ay[2], az[2], 1.0]),
  };
}
