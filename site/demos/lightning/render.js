// 3D WebGL2 viewport and pure HUD helpers for simbiguity-lightning:
// syncs PBR textures, 3D Perlin-Worley thundercloud volume, and dynamic 3D
// lightning bolt meshes into WebGL2Executor.

/** Resizes a canvas backing buffer to match CSS layout scaled by clamped DPR. */
export function resizeCanvas(canvas, dpr = 1) {
  const cssW = canvas.clientWidth || 640;
  const cssH = canvas.clientHeight || 480;
  const scale = Math.min(dpr || 1, 1.5);
  const maxW = 960;
  const effScale = cssW * scale > maxW ? maxW / cssW : scale;
  const w = Math.max(320, Math.round(cssW * effScale));
  const h = Math.max(240, Math.round(cssH * effScale));
  if (canvas.width !== w || canvas.height !== h) {
    canvas.width = w;
    canvas.height = h;
  }
  return [w, h];
}

/** Maps world coordinates (metres, +Y up) into 2D overlay pixel coordinates. */
export function worldToCanvas(wx, wy, worldW, worldH, cw, ch, pad) {
  const innerW = cw - pad.left - pad.right;
  const innerH = ch - pad.top - pad.bottom;
  const sx = innerW / Math.max(worldW, 1e-6);
  const sy = innerH / Math.max(worldH, 1e-6);
  const scale = Math.min(sx, sy);
  const ox = pad.left + (innerW - worldW * scale) * 0.5;
  const oy = pad.top + (innerH - worldH * scale) * 0.5;
  return {
    x: ox + wx * scale,
    y: oy + (worldH - wy) * scale,
    scale,
    ox,
    oy,
  };
}

/**
 * Formats an acoustic thunder-wavefront arrival cue from elapsed flash time
 * and computed acoustic delay / rumble duration. Pure.
 */
export function thunderWaveStatus(elapsedS, delayS, durationS) {
  if (!Number.isFinite(delayS) || delayS <= 0 || !Number.isFinite(elapsedS) || elapsedS < 0) {
    return "";
  }
  const rem = delayS - elapsedS;
  if (rem > 0.05) {
    const distM = Math.round(elapsedS * 343);
    return `Thunder wavefront advancing (${distM} m) — arrival in ${rem.toFixed(1)} s`;
  }
  if (elapsedS <= delayS + Math.max(durationS || 0.5, 0.5)) {
    return "Thunder rolling overhead";
  }
  return "";
}

/**
 * WebGL2 3D viewport driver for the photorealistic storm lightning scene.
 * Uploads static/dynamic meshes, procedural PBR textures, and the 3D storm
 * cloud noise volume on demand, then replays Rust-encoded HDR draw commands.
 */
export class Viewport3D {
  /**
   * @param {HTMLCanvasElement} canvas
   * @param {object} api wrapped lightning WASM bridge
   * @param {object} exec WebGL2Executor instance
   */
  constructor(canvas, api, exec) {
    this.canvas = canvas;
    this.api = api;
    this.exec = exec;
    this.uploadedMeshVersion = -1;
    this.uploadedTexVersion = -1;
    this.uploadedCloudVolume = false;
  }

  /** Forces textures and meshes to re-upload on the next render. */
  reset() {
    this.uploadedMeshVersion = -1;
    this.uploadedTexVersion = -1;
  }

  /** Synchronizes GPU assets, encodes one HDR 3D frame, and executes draw commands. */
  render(dpr = 1) {
    const [w, h] = resizeCanvas(this.canvas, dpr);

    if (!this.uploadedCloudVolume && typeof this.api.cloudVolume === "function") {
      const vol = this.api.cloudVolume();
      if (vol && vol.size > 0 && vol.data && vol.data.length > 0) {
        this.exec.uploadVolume(0, vol.size, vol.size, vol.size, vol.data, true);
        this.uploadedCloudVolume = true;
      }
    }

    const texVersion = this.api.textureVersion();
    if (texVersion !== this.uploadedTexVersion) {
      const texCount = this.api.textureCount();
      for (let i = 0; i < texCount; i++) {
        this.exec.uploadTexture(
          i,
          this.api.textureWidth(i),
          this.api.textureHeight(i),
          this.api.texturePixels(i),
          this.api.textureSrgb(i),
        );
      }
      this.uploadedTexVersion = texVersion;
    }

    const meshVersion = this.api.meshVersion();
    if (meshVersion !== this.uploadedMeshVersion) {
      const meshCount = this.api.meshCount();
      for (let i = 0; i < meshCount; i++) {
        this.exec.uploadMesh(
          i,
          this.api.meshVertices(i),
          this.api.meshIndices(i),
          this.api.meshSurface(i),
        );
      }
      this.uploadedMeshVersion = meshVersion;
    }

    const commands = this.api.renderFrame(w, h);
    this.exec.execute(commands);
  }
}
