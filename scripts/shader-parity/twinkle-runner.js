// Headless Chromium (ANGLE + SwiftShader) WebGL2 runner for moonlit still-frame
// twinkle and temporal-noise measurements + bisection variants.
//
// Consumes the JSON scene + 32-frame command-buffer payload emitted by
// `xtask shader-parity-ref moonlit-twinkle`, replays the frames verbatim through
// the real `site/js/webgl2-executor.js` and `site/js/shaders/*`, and computes
// the exact twinkle fraction and post-warmup p99 temporal luminance std.

import fs from "node:fs";
import http from "node:http";
import path from "node:path";
import { loadRustParityRef } from "./parity-common.js";
import { runInWebGL2Browser } from "./webgl2-harness.js";

const MIME = Object.freeze({
  ".js": "application/javascript",
  ".mjs": "application/javascript",
  ".frag": "text/plain",
  ".vert": "text/plain",
});

/** Loads the Rust-generated moonlit still-frame scene + 32-frame command buffers. */
export function loadMoonlitTwinklePayload(repoRoot, { width = 256, height = 160, frames = 32 } = {}) {
  return loadRustParityRef(repoRoot, "moonlit-twinkle", [
    "--width",
    String(width),
    "--height",
    String(height),
    "--frames",
    String(frames),
  ]);
}

/** Reads every `.vert` and `.frag` shader source from `site/js/shaders/`. */
export function readSiteShaders(repoRoot) {
  const dir = path.join(repoRoot, "site/js/shaders");
  const out = {};
  for (const name of fs.readdirSync(dir)) {
    if (name.endsWith(".frag") || name.endsWith(".vert")) {
      out[name] = fs.readFileSync(path.join(dir, name), "utf8");
    }
  }
  return out;
}

/** Builds bisection shader override maps from unmodified site shaders. */
export function buildTwinkleBisectVariants(baseShaders) {
  const pbr = baseShaders["pbr.frag"];
  const taa = baseShaders["taa.frag"];
  const comp = baseShaders["composite.frag"];

  const noNormalMaps = pbr
    .replace("vec3 ts = vec3(rawN.xy * u_uvScale.z, rawN.z);", "vec3 ts = vec3(0.0, 0.0, 1.0);")
    .replace("vec3 nx = vec3(sx.rawN.xy * u_uvScale.z, sx.rawN.z);", "vec3 nx = vec3(0.0, 0.0, 1.0);")
    .replace("vec3 ny = vec3(sy.rawN.xy * u_uvScale.z, sy.rawN.z);", "vec3 ny = vec3(0.0, 0.0, 1.0);")
    .replace("vec3 nz = vec3(sz.rawN.xy * u_uvScale.z, sz.rawN.z);", "vec3 nz = vec3(0.0, 0.0, 1.0);");

  return [
    { name: "baseline", overrides: {} },
    { name: "no_normal_maps", overrides: { "pbr.frag": noNormalMaps } },
    {
      name: "frozen_shadow_rot",
      overrides: { "pbr.frag": pbr.replace("mod(u_shadowFrame, 16.0)", "0.0") },
    },
    {
      name: "no_grain",
      overrides: {
        "composite.frag": comp.replace(
          "if (u_pass.y > 0.5 && u_cameraGrade.y > 0.0)",
          "if (false)",
        ),
      },
    },
    {
      name: "no_taa",
      overrides: {
        "taa.frag": taa.replace(
          "vec3 resolved = (history * wH + current * wC) / max(wH + wC, 1e-6);",
          "vec3 resolved = current;",
        ),
      },
    },
    {
      name: "no_spec_aa",
      overrides: {
        "pbr.frag": pbr.replace(
          "float aaVar = specular_aa_variance(normalLen, dFdx(n), dFdy(n));",
          "float aaVar = 0.0;",
        ),
      },
    },
    {
      name: "no_bloom",
      overrides: {
        "composite.frag": comp.replace(
          "vec3 light = scene * (1.0 - u_pass.x) + tent(uv);",
          "vec3 light = scene;",
        ),
      },
    },
  ];
}

function startCorsJsServer(siteDir) {
  const server = http.createServer((req, res) => {
    const urlPath = new URL(req.url, "http://127.0.0.1").pathname;
    const rel = urlPath.replace(/^\/+/, "");
    const filePath = path.join(siteDir, rel);
    if (!filePath.startsWith(siteDir) || !fs.existsSync(filePath) || fs.statSync(filePath).isDirectory()) {
      res.writeHead(404);
      res.end("not found");
      return;
    }
    const ext = path.extname(filePath);
    res.writeHead(200, {
      "content-type": MIME[ext] || "application/octet-stream",
      "access-control-allow-origin": "*",
    });
    fs.createReadStream(filePath).pipe(res);
  });
  return new Promise((resolve) => {
    server.listen(0, "127.0.0.1", () => resolve({ server, port: server.address().port }));
  });
}

/**
 * Computes twinkle fraction and post-warmup temporal luminance standard
 * deviation statistics over an array of per-frame luminance buffers.
 */
export function summarizeLuminanceFrames(
  lumFrames,
  { width, height, warmup = 8, lumaFloor = 0.02, medianRatio = 3.0 },
) {
  const frames = lumFrames.length;
  const nPix = width * height;
  const innerPixels = width >= 3 && height >= 3 ? (width - 2) * (height - 2) : 0;
  if (frames === 0 || nPix === 0) {
    return {
      width,
      height,
      frames,
      warmup,
      twinklePixels: 0,
      twinkleAllFramesPixels: 0,
      innerPixels,
      twinkleFraction: 0,
      twinkleAllFramesFraction: 0,
      temporalNoiseP99: 0,
      temporalNoiseP999: 0,
      temporalNoiseMax: 0,
      meanLum: 0,
    };
  }

  const buf9 = new Float64Array(9);
  const everSpike = new Uint8Array(nPix);
  const everNotSpike = new Uint8Array(nPix);
  const everSpikeWarm = new Uint8Array(nPix);
  const everNotSpikeWarm = new Uint8Array(nPix);
  let meanLumSum = 0;

  if (innerPixels > 0) {
    for (let f = 0; f < frames; f++) {
      const lum = lumFrames[f];
      for (let y = 1; y < height - 1; y++) {
        for (let x = 1; x < width - 1; x++) {
          const idx = y * width + x;
          const v = lum[idx];
          meanLumSum += v;
          let k = 0;
          for (let dy = -1; dy <= 1; dy++) {
            for (let dx = -1; dx <= 1; dx++) {
              buf9[k++] = lum[(y + dy) * width + (x + dx)];
            }
          }
          buf9.sort();
          const med = buf9[4];
          const isSpike = v > medianRatio * med && v > lumaFloor;
          if (isSpike) everSpike[idx] = 1;
          else everNotSpike[idx] = 1;
          if (f >= warmup) {
            if (isSpike) everSpikeWarm[idx] = 1;
            else everNotSpikeWarm[idx] = 1;
          }
        }
      }
    }
  }

  let twinklePixels = 0;
  let twinkleWarmPixels = 0;
  if (innerPixels > 0) {
    for (let y = 1; y < height - 1; y++) {
      for (let x = 1; x < width - 1; x++) {
        const idx = y * width + x;
        if (everSpike[idx] && everNotSpike[idx]) twinklePixels++;
        if (everSpikeWarm[idx] && everNotSpikeWarm[idx]) twinkleWarmPixels++;
      }
    }
  }

  const start = Math.min(warmup, frames);
  const activeFrames = frames - start;
  const stds = new Float64Array(nPix);
  let maxStd = 0;
  if (activeFrames > 0) {
    for (let i = 0; i < nPix; i++) {
      let sum = 0;
      for (let f = start; f < frames; f++) sum += lumFrames[f][i];
      const mean = sum / activeFrames;
      let varSum = 0;
      for (let f = start; f < frames; f++) {
        const d = lumFrames[f][i] - mean;
        varSum += d * d;
      }
      const s = Math.sqrt(varSum / activeFrames);
      stds[i] = s;
      if (s > maxStd) maxStd = s;
    }
    stds.sort();
  }

  return {
    width,
    height,
    frames,
    warmup,
    twinklePixels: twinkleWarmPixels,
    twinkleAllFramesPixels: twinklePixels,
    innerPixels,
    twinkleFraction: innerPixels > 0 ? twinkleWarmPixels / innerPixels : 0,
    twinkleAllFramesFraction: innerPixels > 0 ? twinklePixels / innerPixels : 0,
    temporalNoiseP99: stds[Math.min(Math.floor(nPix * 0.99), nPix - 1)],
    temporalNoiseP999: stds[Math.min(Math.floor(nPix * 0.999), nPix - 1)],
    temporalNoiseMax: maxStd,
    meanLum: innerPixels > 0 ? meanLumSum / (innerPixels * frames) : 0,
  };
}

/**
 * Browser-side runner: executes `payload.frameCommands` for each shader variant
 * through `WebGL2Executor` and computes the exact twinkle fraction & post-warmup
 * p99 luminance standard deviation.
 */
export async function renderTwinkleVariantsInPage({ executorUrl, baseShaders, variants, payload }) {
  const { WebGL2Executor } = await import(executorUrl);
  const width = payload.width;
  const height = payload.height;
  const frames = payload.frames;
  const warmup = payload.warmup;
  const lumaFloor = payload.lumaFloor ?? 0.02;
  const medianRatio = payload.medianRatio ?? 3.0;

  function createGlContext(w, h) {
    const canvas = document.createElement("canvas");
    canvas.width = w;
    canvas.height = h;
    const ctx = canvas.getContext("webgl2", { antialias: false, preserveDrawingBuffer: true });
    if (!ctx) throw new Error("WebGL2 context unavailable");
    if (!ctx.getExtension("EXT_color_buffer_float")) {
      throw new Error("EXT_color_buffer_float unavailable");
    }
    return ctx;
  }

  function releaseExecutorResources(ctx, exec) {
    for (const p of exec.programs) if (p) ctx.deleteProgram(p.prog);
    for (const s of exec.shaders.values()) ctx.deleteShader(s);
    for (const t of exec.textures.values()) ctx.deleteTexture(t);
    for (const m of exec.meshes.values()) {
      ctx.deleteVertexArray(m.vao);
      ctx.deleteBuffer(m.vbo);
    }
  }

  function captureVariantLuminance(ctx, sources, meshes, textures, frameCommands, rgbaBuf) {
    const exec = new WebGL2Executor(ctx, sources, { lazyPrograms: true, samplersBound: true });
    for (const m of meshes) {
      exec.uploadMesh(m.id, m.vertices, m.indices, m.surface, m.lightmapUvs ?? null, m.skin ?? null, m.wear ?? null);
    }
    for (const t of textures) exec.uploadTexture(t.id, t.width, t.height, t.pixels, t.srgb);
    const nPix = width * height;
    const lumFrames = [];
    for (let f = 0; f < frames; f++) {
      exec.execute(frameCommands[f]);
      ctx.finish();
      ctx.readPixels(0, 0, width, height, ctx.RGBA, ctx.UNSIGNED_BYTE, rgbaBuf);
      const lum = new Float32Array(nPix);
      for (let i = 0; i < nPix; i++) {
        lum[i] =
          (0.2126 * rgbaBuf[i * 4] + 0.7152 * rgbaBuf[i * 4 + 1] + 0.0722 * rgbaBuf[i * 4 + 2]) /
          255;
      }
      lumFrames.push(lum);
    }
    releaseExecutorResources(ctx, exec);
    return lumFrames;
  }

  function computeVariantMetrics(lumFrames) {
    const nPix = width * height;
    const buf9 = new Float64Array(9);
    const everSpike = new Uint8Array(nPix);
    const everNotSpike = new Uint8Array(nPix);
    const everSpikeWarm = new Uint8Array(nPix);
    const everNotSpikeWarm = new Uint8Array(nPix);
    let meanLumSum = 0;

    for (let f = 0; f < frames; f++) {
      const lum = lumFrames[f];
      for (let y = 1; y < height - 1; y++) {
        for (let x = 1; x < width - 1; x++) {
          const idx = y * width + x;
          const v = lum[idx];
          meanLumSum += v;
          let k = 0;
          for (let dy = -1; dy <= 1; dy++) {
            for (let dx = -1; dx <= 1; dx++) {
              buf9[k++] = lum[(y + dy) * width + (x + dx)];
            }
          }
          buf9.sort();
          const med = buf9[4];
          const isSpike = v > medianRatio * med && v > lumaFloor;
          if (isSpike) everSpike[idx] = 1;
          else everNotSpike[idx] = 1;
          if (f >= warmup) {
            if (isSpike) everSpikeWarm[idx] = 1;
            else everNotSpikeWarm[idx] = 1;
          }
        }
      }
    }

    const innerPixels = (width - 2) * (height - 2);
    let twinklePixels = 0;
    let twinkleWarmPixels = 0;
    for (let y = 1; y < height - 1; y++) {
      for (let x = 1; x < width - 1; x++) {
        const idx = y * width + x;
        if (everSpike[idx] && everNotSpike[idx]) twinklePixels++;
        if (everSpikeWarm[idx] && everNotSpikeWarm[idx]) twinkleWarmPixels++;
      }
    }

    const activeFrames = Math.max(frames - warmup, 1);
    const stds = new Float64Array(nPix);
    let maxStd = 0;
    for (let i = 0; i < nPix; i++) {
      let sum = 0;
      for (let f = warmup; f < frames; f++) sum += lumFrames[f][i];
      const mean = sum / activeFrames;
      let varSum = 0;
      for (let f = warmup; f < frames; f++) {
        const d = lumFrames[f][i] - mean;
        varSum += d * d;
      }
      const s = Math.sqrt(varSum / activeFrames);
      stds[i] = s;
      if (s > maxStd) maxStd = s;
    }
    stds.sort();

    return {
      width,
      height,
      frames,
      warmup,
      twinklePixels: twinkleWarmPixels,
      twinkleAllFramesPixels: twinklePixels,
      innerPixels,
      twinkleFraction: innerPixels > 0 ? twinkleWarmPixels / innerPixels : 0,
      twinkleAllFramesFraction: innerPixels > 0 ? twinklePixels / innerPixels : 0,
      temporalNoiseP99: stds[Math.min(Math.floor(nPix * 0.99), nPix - 1)],
      temporalNoiseP999: stds[Math.min(Math.floor(nPix * 0.999), nPix - 1)],
      temporalNoiseMax: maxStd,
      meanLum: meanLumSum / (innerPixels * frames),
    };
  }

  const gl = createGlContext(width, height);
  const meshes = payload.meshes.map((m) => ({
    id: m.id,
    vertices: new Float32Array(m.vertices),
    indices: new Uint32Array(m.indices),
    surface: m.surface && m.surface.length > 0 ? new Float32Array(m.surface) : null,
  }));
  const textures = payload.textures.map((t) => ({
    id: t.id,
    width: t.width,
    height: t.height,
    srgb: Boolean(t.srgb),
    pixels: new Uint8Array(t.pixels),
  }));
  const frameCommands = payload.frameCommands.map((arr) => new Uint32Array(arr));
  const rgba = new Uint8Array(width * height * 4);
  const results = {};

  for (const variant of variants) {
    const sources = { ...baseShaders, ...variant.overrides };
    const lumFrames = captureVariantLuminance(gl, sources, meshes, textures, frameCommands, rgba);
    results[variant.name] = computeVariantMetrics(lumFrames);
  }

  return results;
}

/**
 * Runs one or more shader variants on the moonlit still-frame scene in headless
 * Chromium (ANGLE + SwiftShader WebGL2).
 */
export async function runMoonlitTwinkleInBrowser({
  repoRoot,
  variants,
  payload,
  width = 256,
  height = 160,
  frames = 32,
  backend = "auto",
  chromePath,
  requireBrowser = false,
}) {
  const scenePayload = payload ?? loadMoonlitTwinklePayload(repoRoot, { width, height, frames });
  const baseShaders = readSiteShaders(repoRoot);
  const runVariants = variants ?? [{ name: "baseline", overrides: {} }];
  const { server, port } = await startCorsJsServer(path.join(repoRoot, "site"));
  try {
    const run = await runInWebGL2Browser(
      renderTwinkleVariantsInPage,
      {
        executorUrl: `http://127.0.0.1:${port}/js/webgl2-executor.js`,
        baseShaders,
        variants: runVariants,
        payload: scenePayload,
      },
      { repoRoot, backend, chromePath, requireBrowser, timeoutMs: 120_000 },
    );
    if (!run.available) return run;
    return { available: true, backend: run.backend, payload: scenePayload, results: run.value };
  } finally {
    server.close();
  }
}
