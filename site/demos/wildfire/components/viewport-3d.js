// 3D WebGL2 viewport component for the Wildfire showcase: owns canvas sizing,
// PBR texture/mesh synchronization, and draw-command execution.

/** Resizes a canvas backing buffer to match CSS layout scaled by clamped DPR. */
export function resizeCanvas(canvas, dpr = 1) {
  const scale = Math.min(dpr || 1, 2);
  const w = Math.max(320, Math.round((canvas.clientWidth || 640) * scale));
  const h = Math.max(240, Math.round((canvas.clientHeight || 480) * scale));
  if (canvas.width !== w || canvas.height !== h) {
    canvas.width = w;
    canvas.height = h;
  }
  return [w, h];
}

export class Viewport3D {
  /**
   * @param {HTMLCanvasElement} canvas
   * @param {object} api wrapped wildfire WASM bridge
   * @param {object} exec WebGL2Executor instance
   */
  constructor(canvas, api, exec) {
    this.canvas = canvas;
    this.api = api;
    this.exec = exec;
    this.uploadedMeshVersion = -1;
  }

  /** Forces all meshes to re-upload on the next render (e.g., after preset switch). */
  reset() {
    this.uploadedMeshVersion = -1;
  }

  /** Synchronizes GPU textures and dynamic meshes, encodes the frame, and executes draw commands. */
  render(dpr = 1) {
    const [w, h] = resizeCanvas(this.canvas, dpr);

    const texCount = this.api.textureCount();
    const locked = this.exec._scannedTerrainAtlasIds;
    for (let i = 0; i < texCount; i++) {
      if (this.exec.hasExternalTexture?.(i) || locked?.has(i)) continue;
      this.exec.uploadTexture(
        i,
        this.api.textureWidth(i),
        this.api.textureHeight(i),
        this.api.texturePixels(i),
        this.api.textureSrgb(i),
      );
    }

    const version = this.api.meshVersion();
    if (version !== this.uploadedMeshVersion) {
      const meshCount = this.api.meshCount();
      for (let i = 0; i < meshCount; i++) {
        this.exec.uploadMesh(
          i,
          this.api.meshVertices(i),
          this.api.meshIndices(i),
          this.api.meshSurface(i),
        );
      }
      this.uploadedMeshVersion = version;
    }

    const commands = this.api.encode(w, h);
    this.exec.execute(commands);
  }
}
