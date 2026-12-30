// draw-frame.js — hands one physics frame to the WebGL2 executor.

function syncResources(world, gpu) {
  for (let i = 0; i < world.meshCount; i++) {
    if (!gpu.hasMesh(i)) {
      const surface = typeof world.meshSurface === "function" ? world.meshSurface(i) : null;
      if (surface) gpu.uploadMesh(i, world.meshVertices(i), world.meshIndices(i), surface);
      else gpu.uploadMesh(i, world.meshVertices(i), world.meshIndices(i));
    }
  }
  const textureCount = typeof world.textureCount === "number" ? world.textureCount : 0;
  if (textureCount > 0 && typeof gpu.uploadTexture === "function") {
    for (let i = 0; i < textureCount; i++) {
      const hasTexture = typeof gpu.hasTexture === "function"
        ? gpu.hasTexture(i)
        : Boolean(gpu.textures?.has(i));
      if (!hasTexture) {
        const tex = world.texture(i);
        gpu.uploadTexture(tex.id, tex.width, tex.height, tex.pixels, tex.srgb);
      }
    }
  }
}

/**
 * Encodes the world's current frame and replays it on the GPU.
 *
 * Meshes (the box, the floor) and their procedural textures are uploaded the
 * first time a frame refers to them and then reused: the draw-command buffer
 * only names them by index, so re-sending vertices or pixels every frame would
 * be wasted work.
 *
 * @param {{ encode(w: number, h: number): Uint32Array, meshCount: number,
 *   meshVertices(i: number): Float32Array, meshIndices(i: number): Uint32Array,
 *   meshSurface?(i: number): Float32Array | null,
 *   textureCount?: number,
 *   texture?(i: number): { id: number, width: number, height: number, pixels: Uint8Array, srgb: boolean } }} world
 * @param {{ hasMesh(i: number): boolean,
 *   uploadMesh(i: number, v: Float32Array, ix: Uint32Array, surface?: Float32Array | null): void,
 *   hasTexture?(i: number): boolean,
 *   textures?: Map<number, unknown>,
 *   uploadTexture?(id: number, w: number, h: number, pixels: Uint8Array, srgb: boolean): void,
 *   execute(words: Uint32Array): void }} gpu
 * @param {{ width: number, height: number }} canvas
 */
export function drawFrame(world, gpu, canvas) {
  const words = world.encode(canvas.width, canvas.height);
  syncResources(world, gpu);
  gpu.execute(words);
}

/**
 * Async variant of {@link drawFrame} that yields between offscreen render
 * passes via `gpu.executePaced` when available, keeping software WebGL2
 * backends (such as SwiftShader) responsive to input and screenshots.
 */
export async function drawFramePaced(world, gpu, canvas) {
  const words = world.encode(canvas.width, canvas.height);
  syncResources(world, gpu);
  if (typeof gpu.executePaced === "function") {
    await gpu.executePaced(words);
  } else {
    gpu.execute(words);
  }
}
