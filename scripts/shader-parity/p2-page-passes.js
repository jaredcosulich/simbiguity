// Browser-side WebGL2 pass executors for P2 fragment shaders
// (`transmission.frag`, `bloom_down.frag`, `bloom_up.frag`, `motes.frag`,
// `dof.frag`, `motion_blur.frag`, `depth.frag`).
// Self-contained functions injected via `runInWebGL2Browser(..., { helpers })`.

/** Creates the 32x32 linear RGB gradient texture matching Rust `bg_grad_rgb(u, v)`. */
export function makeBgGradTex(ctx) {
  const gs = 32;
  const gradPx = [];
  for (let y = 0; y < gs; y++) {
    const v = (y + 0.5) / gs;
    for (let x = 0; x < gs; x++) {
      const u = (x + 0.5) / gs;
      gradPx.push([u, v, 0.35 + 0.5 * u, 1]);
    }
  }
  return ctx.makeRgbaTex(gs, gs, gradPx, ctx.gl.LINEAR);
}

/** Executes `transmission.frag` across entering, dispersive, back-face TIR, and partial cases. */
export function runTransmissionPass(ctx, meshVertSrc, src, rustRef, gradTex) {
  const { gl } = ctx;
  const prog = ctx.link(meshVertSrc, src);
  const tr = rustRef.transmission;
  const ortho2 = new Float32Array([0.5, 0, 0, 0, 0, 0.5, 0, 0, 0, 0, -0.5, 0, 0, 0, 0, 1]);
  const out = {};
  for (const c of tr.cases) {
    const nz = c.entering ? 1 : -1;
    const pts = c.entering
      ? [[-2, -2], [2, -2], [2, 2], [-2, -2], [2, 2], [-2, 2]]
      : [[-2, -2], [2, 2], [2, -2], [-2, -2], [-2, 2], [2, 2]];
    const verts = [];
    for (const [x, y] of pts) {
      verts.push(x, y, 0, 0, 0, nz, 0.5, 0.5, 1, 0, 0, 1);
    }
    const mesh = ctx.makeQuadVao(verts, 12, [[0, 3, 0], [1, 3, 3], [3, 2, 6], [4, 4, 8]]);
    const backTex = ctx.makeDepthTex(1, 1, [c.backDist]);
    const px = ctx.drawMrt(prog, 1, 1, 4, (p) => {
      gl.bindVertexArray(mesh.vao);
      ctx.bind2D(p, "u_src0", 0, gradTex);
      ctx.bind2D(p, "u_src1", 1, gradTex);
      ctx.bind2D(p, "u_src2", 2, gradTex);
      ctx.bind2D(p, "u_src3", 3, backTex);
      ctx.bind2D(p, "u_src4", 4, gradTex);
      gl.uniformMatrix4fv(gl.getUniformLocation(p, "u_viewProj"), false, ortho2);
      gl.uniformMatrix4fv(gl.getUniformLocation(p, "u_model"), false, ctx.ID);
      gl.uniform4fv(gl.getUniformLocation(p, "u_color"), new Float32Array(c.color));
      gl.uniform4fv(gl.getUniformLocation(p, "u_surface"), new Float32Array(c.surface));
      gl.uniform4fv(gl.getUniformLocation(p, "u_attenuation"), new Float32Array(c.attenuation));
      gl.uniform4f(gl.getUniformLocation(p, "u_eye"), c.eye[0], c.eye[1], c.eye[2], 1);
      gl.uniform1f(gl.getUniformLocation(p, "u_emissive"), 0);
      gl.uniform1f(gl.getUniformLocation(p, "u_exposure"), tr.exposure);
      gl.uniform1f(gl.getUniformLocation(p, "u_ambient"), tr.ambient);
      gl.uniform1f(gl.getUniformLocation(p, "u_linearOut"), 1);
      gl.uniform4f(gl.getUniformLocation(p, "u_pass"), 0, 0, 1, 1);
      gl.uniform1i(gl.getUniformLocation(p, "u_lightCount"), 1);
      gl.uniform4fv(gl.getUniformLocation(p, "u_lights[0]"), new Float32Array(tr.light));
      gl.drawArrays(gl.TRIANGLES, 0, 6);
    });
    out[c.name] = px[0].slice(0, 3);
    gl.deleteTexture(backTex);
    gl.deleteBuffer(mesh.vbo);
    gl.deleteVertexArray(mesh.vao);
  }
  gl.deleteProgram(prog);
  return out;
}

/** Executes `bloom_down.frag` for single-source and dual-source weighted downsampling. */
export function runBloomDownPass(ctx, fullscreenVertSrc, src, rustRef, bloomTexs) {
  const { gl } = ctx;
  const prog = ctx.link(fullscreenVertSrc, src);
  const bRef = rustRef.bloom;
  const single = ctx.drawFs(prog, 4, 4, (p) => {
    ctx.bind2D(p, "u_src0", 0, bloomTexs.s0);
    ctx.bind2D(p, "u_src1", 1, bloomTexs.s1);
    gl.uniform4f(gl.getUniformLocation(p, "u_pass"), 1, 0, 0.25, 0.25);
  });
  const dual = ctx.drawFs(prog, 4, 4, (p) => {
    ctx.bind2D(p, "u_src0", 0, bloomTexs.s0);
    ctx.bind2D(p, "u_src1", 1, bloomTexs.s1);
    gl.uniform4f(gl.getUniformLocation(p, "u_pass"), bRef.w0, bRef.w1, 0.25, 0.25);
  });
  gl.deleteProgram(prog);
  return { single, dual };
}

/** Executes `bloom_up.frag` tent upsampling and linear mix. */
export function runBloomUpPass(ctx, fullscreenVertSrc, src, rustRef, bloomTexs) {
  const { gl } = ctx;
  const prog = ctx.link(fullscreenVertSrc, src);
  const bRef = rustRef.bloom;
  const up = ctx.drawFs(prog, bRef.width, bRef.height, (p) => {
    ctx.bind2D(p, "u_src0", 0, bloomTexs.s0);
    ctx.bind2D(p, "u_src1", 1, bloomTexs.low);
    gl.uniform4f(gl.getUniformLocation(p, "u_pass"), bRef.spread, 0, 1 / bRef.width, 1 / bRef.height);
  });
  gl.deleteProgram(prog);
  return up;
}

/** Executes `motes.frag` across sun, spot, and projector inside/outside cases. */
export function runMotesPass(ctx, instancedVertSrc, src, rustRef) {
  const { gl } = ctx;
  const prog = ctx.link(instancedVertSrc, src);
  const m = rustRef.motes;
  const out = {};
  for (const c of m.cases) {
    const eps = 1e-4;
    const pts = [[-eps, -eps], [eps, -eps], [eps, eps], [-eps, -eps], [eps, eps], [-eps, eps]];
    const verts = [];
    for (const [x, y] of pts) {
      verts.push(x, y, 0, c.normal[0], c.normal[1], c.normal[2], c.pos[0], c.pos[1], c.pos[2]);
    }
    const mesh = ctx.makeQuadVao(verts, 9, [[0, 3, 0], [1, 3, 3], [2, 3, 6]]);
    const s = 1 / eps;
    const vp = new Float32Array([
      s, 0, 0, 0, 0, s, 0, 0, 0, 0, 1, 0, -c.pos[0] * s, -c.pos[1] * s, -c.pos[2], 1,
    ]);
    const px = ctx.drawMrt(prog, 1, 1, 4, (p) => {
      gl.bindVertexArray(mesh.vao);
      gl.uniformMatrix4fv(gl.getUniformLocation(p, "u_viewProj"), false, vp);
      gl.uniform1f(gl.getUniformLocation(p, "u_scale"), 1);
      gl.uniform4f(gl.getUniformLocation(p, "u_color"), m.albedo[0], m.albedo[1], m.albedo[2], m.g);
      gl.uniform4f(gl.getUniformLocation(p, "u_eye"), m.eye[0], m.eye[1], m.eye[2], 1);
      gl.uniform1f(gl.getUniformLocation(p, "u_exposure"), m.exposure);
      gl.uniform1f(gl.getUniformLocation(p, "u_ambient"), m.ambient);
      gl.uniform1i(gl.getUniformLocation(p, "u_lightCount"), 1);
      gl.uniform4fv(gl.getUniformLocation(p, "u_lights[0]"), new Float32Array(c.light));
      gl.uniform4f(gl.getUniformLocation(p, "u_shadowCascadeSplits"), 0, 0, 0, 0);
      gl.drawArrays(gl.TRIANGLES, 0, 6);
    });
    out[c.name] = px[0].slice(0, 3);
    gl.deleteBuffer(mesh.vbo);
    gl.deleteVertexArray(mesh.vao);
  }
  gl.deleteProgram(prog);
  return out;
}

/** Executes `dof.frag` Mode 0 CoC downsample and Mode 2 sharp/bokeh composite passes. */
export function runDofPass(ctx, fullscreenVertSrc, src, rustRef) {
  const { gl } = ctx;
  const prog = ctx.link(fullscreenVertSrc, src);
  const d = rustRef.dof;
  const colTex = ctx.makeRgbaTex(4, 4, d.colors, gl.LINEAR);
  const depTex = ctx.makeDepthTex(4, 4, d.depths);
  const mode0 = ctx.drawFs(prog, 2, 2, (p) => {
    ctx.bind2D(p, "u_src0", 0, colTex);
    ctx.bind2D(p, "u_src2", 2, depTex);
    gl.uniform4fv(gl.getUniformLocation(p, "u_cameraDof"), new Float32Array(d.cameraDof));
    gl.uniform4f(gl.getUniformLocation(p, "u_pass"), 0, 0, 0.5, 0.5);
  });
  const sharpTex = ctx.makeRgbaTex(1, 1, [d.sharp]);
  const bokehTex = ctx.makeRgbaTex(1, 1, [[d.bokeh[0], d.bokeh[1], d.bokeh[2], 0]]);
  const dFocusTex = ctx.makeDepthTex(1, 1, [d.depths[2]]);
  const dFarTex = ctx.makeDepthTex(1, 1, [d.depths[8]]);
  const drawComp = (depthTex) =>
    ctx
      .drawFs(prog, 1, 1, (p) => {
        ctx.bind2D(p, "u_src0", 0, sharpTex);
        ctx.bind2D(p, "u_src1", 1, bokehTex);
        ctx.bind2D(p, "u_src2", 2, depthTex);
        gl.uniform4fv(gl.getUniformLocation(p, "u_cameraDof"), new Float32Array(d.cameraDof));
        gl.uniform4f(gl.getUniformLocation(p, "u_pass"), 2, 0, 1, 1);
      })[0]
      .slice(0, 3);
  const compFocus = drawComp(dFocusTex);
  const compFar = drawComp(dFarTex);
  for (const t of [colTex, depTex, sharpTex, bokehTex, dFocusTex, dFarTex]) gl.deleteTexture(t);
  gl.deleteProgram(prog);
  return { mode0Cocs: mode0.map((p) => p[3]), compFocus, compFar };
}

/** Executes `motion_blur.frag` Mode 0 velocity/depth reprojection and Mode 3 McGuire gather. */
export function runMotionBlurPass(ctx, fullscreenVertSrc, src, rustRef) {
  const { gl } = ctx;
  const prog = ctx.link(fullscreenVertSrc, src);
  const mb = rustRef.motionBlur;
  const dTex = ctx.makeDepthTex(1, 1, [mb.depth]);
  const mode0 = ctx.drawFs(prog, 1, 1, (p) => {
    ctx.bind2D(p, "u_src2", 2, dTex);
    gl.uniformMatrix4fv(gl.getUniformLocation(p, "u_reproject"), false, new Float32Array(mb.reproject));
    gl.uniform4fv(gl.getUniformLocation(p, "u_cameraDof"), new Float32Array(mb.cameraDof));
    gl.uniform4f(gl.getUniformLocation(p, "u_pass"), 0, 0, 1, 1);
  })[0];
  const sceneTex = ctx.makeRgbaTex(mb.width, mb.height, mb.scene, gl.LINEAR);
  const velTex = ctx.makeRgbaTex(1, 1, [[mb.velUv[0], mb.velUv[1], mb.expectedZ, 1]]);
  const tileTex = ctx.makeRgbaTex(1, 1, [[mb.velUv[0], mb.velUv[1], 0, 1]]);
  const gatherGrid = ctx.drawFs(prog, mb.width, mb.height, (p) => {
    ctx.bind2D(p, "u_src0", 0, sceneTex);
    ctx.bind2D(p, "u_src1", 1, velTex);
    ctx.bind2D(p, "u_src2", 2, tileTex);
    gl.uniform4fv(gl.getUniformLocation(p, "u_cameraDof"), new Float32Array(mb.cameraDof));
    gl.uniform4f(gl.getUniformLocation(p, "u_cameraMotion"), mb.shutterScale, mb.maxPx, mb.frame, 8);
    gl.uniform4f(gl.getUniformLocation(p, "u_pass"), 3, 0, 1 / mb.width, 1 / mb.height);
  });
  for (const t of [dTex, sceneTex, velTex, tileTex]) gl.deleteTexture(t);
  gl.deleteProgram(prog);
  return {
    vel: [mode0[0], mode0[1]],
    linearZ: mode0[2],
    gatherCenter: gatherGrid[4 * mb.width + 4].slice(0, 3),
  };
}

/** Executes `depth.frag` for directional sun (`-dot`) and point (`length`) shadow encoding. */
export function runDepthPass(ctx, meshVertSrc, src, rustRef) {
  const { gl } = ctx;
  const prog = ctx.link(meshVertSrc, src);
  const out = {};
  for (const c of rustRef.depth.cases) {
    const eps = 1e-4;
    const w = c.world;
    const pts = [[-eps, -eps], [eps, -eps], [eps, eps], [-eps, -eps], [eps, eps], [-eps, eps]];
    const verts = [];
    for (const [x, y] of pts) {
      verts.push(w[0] + x, w[1] + y, w[2], 0, 0, 1, 0, 0, 1, 0, 0, 1);
    }
    const mesh = ctx.makeQuadVao(verts, 12, [[0, 3, 0], [1, 3, 3], [3, 2, 6], [4, 4, 8]]);
    const s = 1 / eps;
    const vp = new Float32Array([s, 0, 0, 0, 0, s, 0, 0, 0, 0, 1, 0, -w[0] * s, -w[1] * s, -w[2], 1]);
    const px = ctx.drawMrt(prog, 1, 1, 2, (p) => {
      gl.bindVertexArray(mesh.vao);
      gl.uniformMatrix4fv(gl.getUniformLocation(p, "u_viewProj"), false, vp);
      gl.uniformMatrix4fv(gl.getUniformLocation(p, "u_model"), false, ctx.ID);
      gl.uniform4fv(gl.getUniformLocation(p, "u_shadowLight"), new Float32Array(c.shadowLight));
      gl.drawArrays(gl.TRIANGLES, 0, 6);
    });
    out[c.name] = px[0][0];
    gl.deleteBuffer(mesh.vbo);
    gl.deleteVertexArray(mesh.vao);
  }
  gl.deleteProgram(prog);
  return out;
}

/** Ordered browser-injectable helper list for P2 fragment passes. */
export const P2_FRAG_PASS_HELPERS = Object.freeze([
  makeBgGradTex,
  runTransmissionPass,
  runBloomDownPass,
  runBloomUpPass,
  runMotesPass,
  runDofPass,
  runMotionBlurPass,
  runDepthPass,
]);
