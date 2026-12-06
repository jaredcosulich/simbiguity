// bloom-pass.js — the post-pass that makes glowing things bleed light into
// their surroundings: blur the emissive buffer back and forth a few times,
// then add it on top of the main image on screen.

/** Blur passes, alternating horizontal and vertical. */
export const BLUR_PASSES = 6;

/**
 * Runs the blur + composite passes over render targets the scene was just
 * drawn into.
 * @param {WebGL2RenderingContext} gl
 * @param {{ blur: WebGLProgram, composite: WebGLProgram, post, mainTex, emissiveTex, pingpongFbos, pingpongTexs }} t
 */
export function runBloomPass(gl, t) {
  // Disable depth testing and blending for post-processing passes
  gl.disable(gl.DEPTH_TEST);
  gl.disable(gl.BLEND);
  gl.depthMask(false);

  // Blur passes
  let horizontal = true, first_iteration = true;
  gl.useProgram(t.blur);
  gl.uniform1i(t.post.image, 0);

  for (let i = 0; i < BLUR_PASSES; i++) {
    gl.bindFramebuffer(gl.FRAMEBUFFER, t.pingpongFbos[horizontal ? 1 : 0]);
    gl.uniform2f(t.post.dir, horizontal ? 1.0 : 0.0, horizontal ? 0.0 : 1.0);
    gl.activeTexture(gl.TEXTURE0);
    gl.bindTexture(gl.TEXTURE_2D, first_iteration ? t.emissiveTex : t.pingpongTexs[horizontal ? 0 : 1]);
    gl.drawArrays(gl.TRIANGLES, 0, 3);
    horizontal = !horizontal;
    if (first_iteration) first_iteration = false;
  }

  // Composite pass
  gl.bindFramebuffer(gl.FRAMEBUFFER, null);
  gl.useProgram(t.composite);

  gl.activeTexture(gl.TEXTURE0);
  gl.bindTexture(gl.TEXTURE_2D, t.mainTex);
  gl.uniform1i(t.post.main, 0);

  gl.activeTexture(gl.TEXTURE1);
  gl.bindTexture(gl.TEXTURE_2D, t.pingpongTexs[horizontal ? 0 : 1]);
  gl.uniform1i(t.post.bloom, 1);

  gl.drawArrays(gl.TRIANGLES, 0, 3);
}
