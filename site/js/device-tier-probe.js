// device-tier-probe.js — Fixed 512×512 offscreen GPU probe command builder
// and timed runner used by `device-tier.js` on a visitor's first visit.

import { MAGIC, SCREEN, TARGET_SCENE, VERSION } from "./command-decode.js";
import { awaitExecutorIdle } from "./renderer-select.js";

const PROBE_MESH_ID = 0x7fff0001;
const PROBE_TARGET_ID = 0x7fff0001;
const PROBE_DEFAULT_FRAMES = 12;
const PROBE_DEFAULT_SIZE = 512;

/** Computes the median of finite non-negative numbers (`NaN` when empty). */
export function median(values) {
  const sorted = [];
  for (const v of values || []) {
    if (typeof v === "number" && Number.isFinite(v) && v >= 0) sorted.push(v);
  }
  if (sorted.length === 0) return Number.NaN;
  sorted.sort((a, b) => a - b);
  const mid = Math.floor(sorted.length / 2);
  return sorted.length % 2 === 1 ? sorted[mid] : 0.5 * (sorted[mid - 1] + sorted[mid]);
}

/** Builds a small unit-cube vertex/index buffer (`pos + normal`, 6 floats/vertex) for the fixed GPU probe. */
export function buildProbeCubeMesh() {
  const faces = [
    [[0, 0, 1], [-1, -1, 1], [1, -1, 1], [1, 1, 1], [-1, 1, 1]],
    [[0, 0, -1], [1, -1, -1], [-1, -1, -1], [-1, 1, -1], [1, 1, -1]],
    [[1, 0, 0], [1, -1, 1], [1, -1, -1], [1, 1, -1], [1, 1, 1]],
    [[-1, 0, 0], [-1, -1, -1], [-1, -1, 1], [-1, 1, 1], [-1, 1, -1]],
    [[0, 1, 0], [-1, 1, 1], [1, 1, 1], [1, 1, -1], [-1, 1, -1]],
    [[0, -1, 0], [-1, -1, -1], [1, -1, -1], [1, -1, 1], [-1, -1, 1]],
  ];
  const vertices = new Float32Array(faces.length * 4 * 6);
  const indices = new Uint32Array(faces.length * 6);
  let vo = 0;
  let io = 0;
  for (let f = 0; f < faces.length; f++) {
    const [n, a, b, c, d] = faces[f];
    const base = f * 4;
    for (const p of [a, b, c, d]) {
      vertices[vo++] = p[0] * 0.45;
      vertices[vo++] = p[1] * 0.45;
      vertices[vo++] = p[2] * 0.45;
      vertices[vo++] = n[0];
      vertices[vo++] = n[1];
      vertices[vo++] = n[2];
    }
    indices[io++] = base;
    indices[io++] = base + 1;
    indices[io++] = base + 2;
    indices[io++] = base;
    indices[io++] = base + 2;
    indices[io++] = base + 3;
  }
  return { vertices, indices };
}

/**
 * Encodes one fixed 512×512 offscreen teaching-scene draw-command buffer
 * (lit shaded cubes drawn into a dedicated offscreen scene target) that runs
 * through the normal `WebGL2Executor` / `WebGPUExecutor` command path.
 */
export function buildProbeCommands(size = PROBE_DEFAULT_SIZE, drawRepeats = 4) {
  const words = [];
  const f32Buf = new ArrayBuffer(4);
  const f32View = new Float32Array(f32Buf);
  const u32View = new Uint32Array(f32Buf);
  const fBits = (v) => { f32View[0] = v; return u32View[0]; };
  const cmd = (op, payload) => {
    words.push((payload.length << 8) | (op & 0xff));
    for (let i = 0; i < payload.length; i++) words.push(payload[i] >>> 0);
  };
  const identity = [
    1, 0, 0, 0,
    0, 1, 0, 0,
    0, 0, 1, 0,
    0, 0, 0, 1,
  ].map(fBits);

  words.push(MAGIC, VERSION);
  cmd(15, [PROBE_TARGET_ID, size, size, TARGET_SCENE]); // CreateTarget
  cmd(16, [PROBE_TARGET_ID]); // BindTarget
  cmd(2, [size, size]); // SetViewport
  cmd(1, [fBits(0.08), fBits(0.09), fBits(0.11), fBits(1.0)]); // Clear
  cmd(11, [1, 1]); // SetDepth(test=true, write=true)
  cmd(3, [1]); // SetProgram(lit — fixed teaching shader)
  cmd(4, [0, ...identity]); // u_viewProj
  cmd(4, [1, ...identity]); // u_model
  cmd(5, [2, fBits(0.72), fBits(0.64), fBits(0.54), fBits(1.0)]); // u_color
  cmd(5, [3, fBits(0.45), fBits(0.8), fBits(0.39), fBits(0.0)]); // u_lightDir
  cmd(5, [4, fBits(1.0), fBits(0.96), fBits(0.9), fBits(0.3)]); // u_lightColor
  cmd(5, [5, fBits(0.0), fBits(0.2), fBits(2.2), fBits(1.0)]); // u_eye
  cmd(6, [6, fBits(0.0)]); // u_emissive
  cmd(7, [PROBE_MESH_ID]); // BindMesh
  for (let i = 0; i < drawRepeats; i++) {
    cmd(8, [36, 0]); // DrawIndexed
  }
  cmd(16, [SCREEN]); // Restore default screen binding
  return new Uint32Array(words);
}

/**
 * Runs the fixed 12-frame 512×512 GPU probe through `exec.execute`, reading
 * `exec.lastGpuMs()` (`GpuTimer` / WebGPU `timestamp-query`) when available
 * and falling back to `onSubmittedWorkDone` / 1-pixel `readPixels` wall timing.
 * Caps total probe wall time at `maxWallMs` (after at least 2 frames) so slow
 * software rasterisers stay within the 250 ms budget. Returns median ms.
 */
export async function runDefaultGpuProbe(
  exec,
  {
    frames = PROBE_DEFAULT_FRAMES,
    size = PROBE_DEFAULT_SIZE,
    maxWallMs = 180,
    now = () => performance.now(),
  } = {},
) {
  if (!exec || typeof exec.execute !== "function") return Number.NaN;
  const hasPause = typeof exec.setRecordingPaused === "function";
  if (hasPause) exec.setRecordingPaused(true);
  const gl = exec.gl ?? null;
  const readPixelBuf = gl ? new Uint8Array(4) : null;
  const gpuSamples = [];
  const wallSamples = [];
  const probeStart = now();
  let completed = 0;

  try {
    const mesh = buildProbeCubeMesh();
    if (typeof exec.uploadMesh === "function") {
      exec.uploadMesh(PROBE_MESH_ID, mesh.vertices, mesh.indices);
    }
    const cmds = buildProbeCommands(size);
    for (let i = 0; i < frames; i++) {
      const t0 = now();
      exec.execute(cmds);

      if (exec.backend === "webgpu") {
        await awaitExecutorIdle(exec, { timeoutMs: 250 });
      } else if (gl && typeof gl.readPixels === "function") {
        try {
          gl.readPixels(0, 0, 1, 1, gl.RGBA, gl.UNSIGNED_BYTE, readPixelBuf);
        } catch {
          await awaitExecutorIdle(exec, { timeoutMs: 250 });
        }
      } else {
        await awaitExecutorIdle(exec, { timeoutMs: 250 });
      }

      const dt = now() - t0;
      const measured = typeof exec.lastGpuMs === "function" ? exec.lastGpuMs() : null;
      if (typeof measured === "number" && Number.isFinite(measured) && measured > 0) {
        gpuSamples.push(measured);
      }
      if (Number.isFinite(dt) && dt > 0) wallSamples.push(dt);
      completed += 1;
      if (completed >= 2 && Number.isFinite(maxWallMs) && maxWallMs > 0 && now() - probeStart >= maxWallMs) {
        break;
      }
    }
  } catch (err) {
    console.warn("Device tier GPU probe failed; falling back to capability heuristics:", err);
    return Number.NaN;
  } finally {
    if (hasPause) exec.setRecordingPaused(false);
  }

  if (gpuSamples.length > 0) return median(gpuSamples);
  if (wallSamples.length > 0) return median(wallSamples);
  return completed > 0 ? 0.1 : Number.NaN;
}
