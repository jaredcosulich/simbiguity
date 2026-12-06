// draw-frame.js — hands one physics frame to the WebGL2 executor.

/**
 * Encodes the world's current frame and replays it on the GPU.
 *
 * Meshes (the box, the floor) are uploaded the first time a frame refers to
 * them and then reused: the draw-command buffer only names them by index,
 * so re-sending their vertices every frame would be wasted work.
 *
 * @param {{ encode(w: number, h: number): Uint32Array, meshCount: number,
 *   meshVertices(i: number): Float32Array, meshIndices(i: number): Uint32Array }} world
 * @param {{ hasMesh(i: number): boolean, uploadMesh(i: number, v: Float32Array, ix: Uint32Array): void,
 *   execute(words: Uint32Array): void }} gpu
 * @param {{ width: number, height: number }} canvas
 */
export function drawFrame(world, gpu, canvas) {
  const words = world.encode(canvas.width, canvas.height);
  for (let i = 0; i < world.meshCount; i++) {
    if (!gpu.hasMesh(i)) gpu.uploadMesh(i, world.meshVertices(i), world.meshIndices(i));
  }
  gpu.execute(words);
}
