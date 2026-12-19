// Browser-side WebGL2 pass executors for P1 screen-space shaders
// (`taa.frag`, `gtao.frag`, `ssr.frag`, `sss.frag`).
// Self-contained functions injected via `runInWebGL2Browser(..., { helpers })`.

/** Executes `taa.frag` across YCoCg clip, dilated Catmull-Rom velocity, disocclusion, 67% upscale, and off-screen passes. */
export function runTaaPass(ctx, fullscreenVertSrc, src, rustRef) {
  const { gl } = ctx;
  const prog = ctx.link(fullscreenVertSrc, src);
  const t = rustRef.taa;
  const { width: w, height: h, blend } = t;
  const isoCur = ctx.makeRgbaTex(w, h, t.isoCurrent);
  const isoHist = ctx.makeRgbaTex(w, h, t.isoHistory, gl.LINEAR);
  const velCur = ctx.makeRgbaTex(t.velWidth, t.velHeight, t.velCurrent);
  const velHist = ctx.makeRgbaTex(t.velWidth, t.velHeight, t.velHistory, gl.LINEAR);
  const velDepth = ctx.makeDepthTex(t.velWidth, t.velHeight, t.velDepth);
  const velTex = ctx.makeRgbaTex(t.velWidth, t.velHeight, t.velVectors, gl.NEAREST);
  const disoccCur = ctx.makeRgbaTex(w, h, t.disoccCurrent);
  const disoccDepth = ctx.makeDepthTex(w, h, t.disoccDepth);
  const disoccHist = ctx.makeRgbaTex(w, h, t.disoccHistoryRgba, gl.LINEAR);
  const upCur = ctx.makeRgbaTex(w, h, t.upscaleCurrent);
  const upHist = ctx.makeRgbaTex(t.upscaleDisplayWidth, t.upscaleDisplayHeight, t.upscaleHistory, gl.LINEAR);
  const shiftMat = new Float32Array([1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, -4, 0, 0, 1]);

  const drawTaa = (dw, dh, cTex, hTex, dTex, vTex, mat, b, useVel, dof4) =>
    ctx.drawFs(prog, dw, dh, (p) => {
      ctx.bind2D(p, "u_src0", 0, cTex);
      ctx.bind2D(p, "u_src1", 1, hTex);
      ctx.bind2D(p, "u_src2", 2, dTex);
      ctx.bind2D(p, "u_src3", 3, vTex);
      gl.uniformMatrix4fv(gl.getUniformLocation(p, "u_reproject"), false, mat);
      gl.uniform4f(gl.getUniformLocation(p, "u_cameraDof"), dof4[0], dof4[1], dof4[2], dof4[3]);
      gl.uniform4f(gl.getUniformLocation(p, "u_pass"), b, useVel, 1 / dw, 1 / dh);
    });

  const iso = drawTaa(w, h, isoCur, isoHist, ctx.dummyDepthHalf, velTex, ctx.ID, blend, 0, [0, 0, 0, 0]);
  const vel = drawTaa(t.velWidth, t.velHeight, velCur, velHist, velDepth, velTex, ctx.ID, 0.1, 1, [0, 0, 0, 0]);
  const disocc = drawTaa(
    w,
    h,
    disoccCur,
    disoccHist,
    disoccDepth,
    velTex,
    ctx.ID,
    0.08,
    0,
    [0, 0, t.disoccDepthProj[0], t.disoccDepthProj[1]],
  );
  const upscale = drawTaa(
    t.upscaleDisplayWidth,
    t.upscaleDisplayHeight,
    upCur,
    upHist,
    ctx.dummyDepthHalf,
    velTex,
    ctx.ID,
    0.25,
    0,
    [t.upscaleJitter[0], t.upscaleJitter[1], 0, 0],
  );
  const offscreen = drawTaa(w, h, isoCur, isoHist, ctx.dummyDepthHalf, velTex, shiftMat, blend, 0, [0, 0, 0, 0]);
  for (const tex of [isoCur, isoHist, velCur, velHist, velDepth, velTex, disoccCur, disoccDepth, disoccHist, upCur, upHist]) {
    gl.deleteTexture(tex);
  }
  gl.deleteProgram(prog);
  return { iso, vel, disocc, upscale, offscreen };
}

/** Executes `gtao.frag` over open-plane, bowl-occluded, and tilted-cavity depth grids. */
export function runGtaoPass(ctx, fullscreenVertSrc, src, rustRef) {
  const { gl } = ctx;
  const prog = ctx.link(fullscreenVertSrc, src);
  const { size, center, radius, eye, viewProj, invViewProj, cases } = rustRef.gtao;
  const out = {};
  for (const c of cases) {
    const dTex = ctx.makeDepthTex(size, size, c.depths);
    const px = ctx.drawFs(prog, size, size, (p) => {
      ctx.bind2D(p, "u_src2", 2, dTex);
      gl.uniformMatrix4fv(gl.getUniformLocation(p, "u_viewProj"), false, new Float32Array(viewProj));
      gl.uniformMatrix4fv(gl.getUniformLocation(p, "u_invViewProj"), false, new Float32Array(invViewProj));
      gl.uniform4f(gl.getUniformLocation(p, "u_eye"), eye[0], eye[1], eye[2], 1);
      gl.uniform4f(gl.getUniformLocation(p, "u_gi"), 0, radius, 0, 0);
      gl.uniform4f(gl.getUniformLocation(p, "u_pass"), 0, 0, 1 / size, 1 / size);
    });
    out[c.name] = px[center * size + center][0];
    gl.deleteTexture(dTex);
  }
  gl.deleteProgram(prog);
  return out;
}

/** Evaluates `ssr.frag` probe-irradiance cases (`ssrProbes`). */
export function runSsrProbesPass(ctx, prog, rustRef, flatDepth5, texs) {
  const { gl } = ctx;
  const probesOut = {};
  const u = rustRef.ssr.probes.uniforms;
  for (const c of rustRef.ssr.probes.cases) {
    const px = ctx.drawFs(prog, 5, 5, (p) => {
      ctx.bind2D(p, "u_src0", 0, texs.zeroTex);
      ctx.bind2D(p, "u_src1", 1, texs.whiteSurfTex);
      ctx.bind2D(p, "u_src2", 2, flatDepth5);
      ctx.bind2D(p, "u_src3", 3, texs.oneTex);
      ctx.bind2D(p, "u_src4", 4, texs.zeroTex);
      ctx.bind2D(p, "u_skyIbl", 5, texs.skyIblTex);
      ctx.bind2D(p, "u_probes", 12, texs.probeAtlasTex);
      gl.uniformMatrix4fv(gl.getUniformLocation(p, "u_viewProj"), false, new Float32Array(c.viewProj));
      gl.uniformMatrix4fv(gl.getUniformLocation(p, "u_invViewProj"), false, new Float32Array(c.invViewProj));
      gl.uniform4f(gl.getUniformLocation(p, "u_eye"), c.eye[0], c.eye[1], c.eye[2], 1);
      gl.uniform4f(gl.getUniformLocation(p, "u_gi"), 0, 0, 0, 0);
      gl.uniform4f(gl.getUniformLocation(p, "u_pass"), 0, 0, 0.2, 0.2);
      gl.uniform4f(gl.getUniformLocation(p, "u_contactShadow"), 0, 0, 0, 0);
      gl.uniform4f(gl.getUniformLocation(p, "u_skySh6"), 0, 0, 0, 0);
      gl.uniform4f(gl.getUniformLocation(p, "u_skyIblParams"), 0, 0, 0, 0);
      gl.uniform4f(gl.getUniformLocation(p, "u_bakedParams"), 0, 0, 0, 0);
      gl.uniform1i(gl.getUniformLocation(p, "u_lightCount"), 0);
      gl.uniform1f(gl.getUniformLocation(p, "u_exposure"), Math.PI);
      gl.uniform1f(gl.getUniformLocation(p, "u_ambient"), 0);
      gl.uniform4f(gl.getUniformLocation(p, "u_probeOrigin"), u[0][0], u[0][1], u[0][2], u[0][3]);
      gl.uniform4f(gl.getUniformLocation(p, "u_probeSpacing"), u[1][0], u[1][1], u[1][2], u[1][3]);
      gl.uniform4f(gl.getUniformLocation(p, "u_probeCounts"), u[2][0], u[2][1], u[2][2], u[2][3]);
    });
    probesOut[c.name] = px[12].slice(0, 3);
  }
  return probesOut;
}

/** Evaluates `ssr.frag` prefiltered SkyIbl cases (`ssrSkyIbl`). */
export function runSsrSkyIblPass(ctx, prog, rustRef, flatDepth5, texs) {
  const { gl } = ctx;
  const out = {};
  const sp = rustRef.ssr.skyIbl.params;
  for (const c of rustRef.ssr.skyIbl.cases) {
    const sTex = ctx.makeRgbaTex(1, 1, [[1, 1, 1, c.roughness]]);
    const px = ctx.drawFs(prog, 5, 5, (p) => {
      ctx.bind2D(p, "u_src0", 0, texs.zeroTex);
      ctx.bind2D(p, "u_src1", 1, sTex);
      ctx.bind2D(p, "u_src2", 2, flatDepth5);
      ctx.bind2D(p, "u_src3", 3, texs.oneTex);
      ctx.bind2D(p, "u_src4", 4, texs.zeroTex);
      ctx.bind2D(p, "u_skyIbl", 5, texs.skyIblTex);
      ctx.bind2D(p, "u_probes", 12, texs.probeAtlasTex);
      gl.uniformMatrix4fv(gl.getUniformLocation(p, "u_viewProj"), false, new Float32Array(c.viewProj));
      gl.uniformMatrix4fv(gl.getUniformLocation(p, "u_invViewProj"), false, new Float32Array(c.invViewProj));
      gl.uniform4f(gl.getUniformLocation(p, "u_eye"), c.eye[0], c.eye[1], c.eye[2], 1);
      gl.uniform4f(gl.getUniformLocation(p, "u_gi"), 0, 0, 0, 0);
      gl.uniform4f(gl.getUniformLocation(p, "u_pass"), 0, 0, 0.2, 0.2);
      gl.uniform4f(gl.getUniformLocation(p, "u_contactShadow"), 0, 0, 0, 0);
      gl.uniform4f(gl.getUniformLocation(p, "u_skySh6"), 0, 0, 0, 1);
      gl.uniform4f(gl.getUniformLocation(p, "u_skyIblParams"), sp[0], sp[1], sp[2], 1);
      gl.uniform4f(gl.getUniformLocation(p, "u_bakedParams"), 0, 0, 0, 0);
      gl.uniform4f(gl.getUniformLocation(p, "u_probeCounts"), 0, 0, 0, 0);
      gl.uniform1i(gl.getUniformLocation(p, "u_lightCount"), 0);
      gl.uniform1f(gl.getUniformLocation(p, "u_exposure"), 1.0);
      gl.uniform1f(gl.getUniformLocation(p, "u_ambient"), 0);
    });
    out[c.name] = px[12].slice(0, 3);
    gl.deleteTexture(sTex);
  }
  return out;
}

/** Evaluates `ssr.frag` contact shadows, Lagarde specular occlusion, and SSR ray-march hit. */
export function runSsrContactLagardeHit(ctx, prog, rustRef, flatDepth5, texs, subset) {
  const { gl } = ctx;
  const want = (k) => !subset || subset === k;
  const cs = rustRef.ssr.contactAndSsr;
  const csDepthTex = ctx.makeDepthTex(cs.size, cs.size, cs.depths);
  const res = {};
  const bindBase = (p, src0, src1, src2, src3, size) => {
    ctx.bind2D(p, "u_src0", 0, src0);
    ctx.bind2D(p, "u_src1", 1, src1);
    ctx.bind2D(p, "u_src2", 2, src2);
    ctx.bind2D(p, "u_src3", 3, src3);
    ctx.bind2D(p, "u_src4", 4, texs.zeroTex);
    ctx.bind2D(p, "u_skyIbl", 5, texs.skyIblTex);
    ctx.bind2D(p, "u_probes", 12, texs.probeAtlasTex);
    gl.uniformMatrix4fv(gl.getUniformLocation(p, "u_viewProj"), false, new Float32Array(cs.viewProj));
    gl.uniformMatrix4fv(gl.getUniformLocation(p, "u_invViewProj"), false, new Float32Array(cs.invViewProj));
    gl.uniform4f(gl.getUniformLocation(p, "u_pass"), 0, 0, 1 / size, 1 / size);
    gl.uniform4f(gl.getUniformLocation(p, "u_skySh6"), 0, 0, 0, 0);
    gl.uniform4f(gl.getUniformLocation(p, "u_bakedParams"), 0, 0, 0, 0);
    gl.uniform4f(gl.getUniformLocation(p, "u_probeCounts"), 0, 0, 0, 0);
  };

  if (want("ssrContact")) {
    const evalCs = (ldir) =>
      ctx.drawFs(prog, cs.size, cs.size, (p) => {
        bindBase(p, texs.oneTex, texs.zeroTex, csDepthTex, texs.oneTex, cs.size);
        gl.uniform4f(gl.getUniformLocation(p, "u_eye"), cs.eye[0], cs.eye[1], cs.eye[2], 1);
        gl.uniform4f(gl.getUniformLocation(p, "u_gi"), 0, 0, 0, 0);
        gl.uniform4f(gl.getUniformLocation(p, "u_contactShadow"), 1.5, 0.25, 0.85, 1);
        gl.uniform1i(gl.getUniformLocation(p, "u_lightCount"), 1);
        gl.uniform4fv(
          gl.getUniformLocation(p, "u_lights[0]"),
          new Float32Array([ldir[0], ldir[1], ldir[2], 0, 1, 1, 1, 100, 0, 0, 0, 0, 0, 0, 1, 0]),
        );
      })[cs.center * cs.size + cs.center][0];
    res.contact = { occ: evalCs(cs.occLightDir), clear: evalCs(cs.clearLightDir) };
  }

  if (want("ssrLagarde")) {
    const aoTex = ctx.makeRgbaTex(1, 1, [[cs.ao, 0, 0, 1]]);
    const sTex = ctx.makeRgbaTex(1, 1, [[1, 1, 1, cs.rough]]);
    res.lagardeSo = ctx.drawFs(prog, 5, 5, (p) => {
      bindBase(p, texs.zeroTex, sTex, flatDepth5, aoTex, 5);
      gl.uniform4f(gl.getUniformLocation(p, "u_eye"), 0, 0, 4, 1);
      gl.uniform4f(gl.getUniformLocation(p, "u_gi"), 0, 1, 0, 0);
      gl.uniform4f(gl.getUniformLocation(p, "u_contactShadow"), 0, 0, 0, 0);
      gl.uniform1i(gl.getUniformLocation(p, "u_lightCount"), 0);
      gl.uniform1f(gl.getUniformLocation(p, "u_exposure"), Math.PI);
      gl.uniform1f(gl.getUniformLocation(p, "u_ambient"), 1.0);
    })[12][0];
    gl.deleteTexture(aoTex);
    gl.deleteTexture(sTex);
  }

  if (want("ssrHit")) {
    const litPixels = [];
    for (let y = 0; y < cs.size; y++) {
      for (let x = 0; x < cs.size; x++) litPixels.push(x >= 10 ? cs.wallColor : [0, 0, 0]);
    }
    const wallTex = ctx.makeRgbaTex(cs.size, cs.size, litPixels, gl.NEAREST);
    const sTex = ctx.makeRgbaTex(1, 1, [[1, 1, 1, 0.05]]);
    res.ssrHit = ctx
      .drawFs(prog, cs.size, cs.size, (p) => {
        bindBase(p, wallTex, sTex, csDepthTex, texs.oneTex, cs.size);
        gl.uniform4f(gl.getUniformLocation(p, "u_eye"), cs.ssrEye[0], cs.ssrEye[1], cs.ssrEye[2], 1);
        gl.uniform4f(gl.getUniformLocation(p, "u_gi"), 0, 0, 4.0, 1);
        gl.uniform4f(gl.getUniformLocation(p, "u_contactShadow"), 0, 0, 0, 0);
        gl.uniform1i(gl.getUniformLocation(p, "u_lightCount"), 0);
        gl.uniform1f(gl.getUniformLocation(p, "u_exposure"), 1.0);
        gl.uniform1f(gl.getUniformLocation(p, "u_ambient"), 0.0);
      })
      [cs.center * cs.size + cs.center].slice(0, 3);
    gl.deleteTexture(wallTex);
    gl.deleteTexture(sTex);
  }

  gl.deleteTexture(csDepthTex);
  return res;
}

/** Executes `ssr.frag` across probes, SkyIbl, contact shadows, Lagarde SO, and SSR ray-march. */
export function runSsrPass(ctx, fullscreenVertSrc, src, rustRef, texs, subset = null) {
  const { gl } = ctx;
  const prog = ctx.link(fullscreenVertSrc, src);
  const want = (k) => !subset || subset === k;
  const flatDepth5 = ctx.makeDepthTex(5, 5, new Array(25).fill(0.5));
  const res = {};
  if (want("ssrProbes")) res.probes = runSsrProbesPass(ctx, prog, rustRef, flatDepth5, texs);
  if (want("ssrSkyIbl")) res.skyIbl = runSsrSkyIblPass(ctx, prog, rustRef, flatDepth5, texs);
  Object.assign(res, runSsrContactLagardeHit(ctx, prog, rustRef, flatDepth5, texs, subset));
  gl.deleteTexture(flatDepth5);
  gl.deleteProgram(prog);
  return res;
}

/** Executes `sss.frag` horizontal pass plus vertical linear and sRGB combine passes. */
export function runSssPass(ctx, fullscreenVertSrc, src, rustRef) {
  const { gl } = ctx;
  const prog = ctx.link(fullscreenVertSrc, src);
  const { width: w, height: h, focalPx, src0, src1, src3 } = rustRef.sss;
  const t0 = ctx.makeRgbaTex(w, h, src0, gl.LINEAR);
  const t1 = ctx.makeRgbaTex(w, h, src1, gl.LINEAR);
  const t3 = ctx.makeRgbaTex(w, h, src3, gl.NEAREST);
  const drawSss = (inTex, dx, dy, combine, linear) =>
    ctx.drawFs(prog, w, h, (p) => {
      ctx.bind2D(p, "u_src0", 0, inTex);
      ctx.bind2D(p, "u_src1", 1, t1);
      ctx.bind2D(p, "u_src2", 2, ctx.dummyDepthHalf);
      ctx.bind2D(p, "u_src3", 3, t3);
      gl.uniform4f(gl.getUniformLocation(p, "u_pass"), dx, dy, 1 / w, 1 / h);
      gl.uniform4f(gl.getUniformLocation(p, "u_subsurface"), focalPx, combine, linear, 0);
    });
  const pass1 = drawSss(t0, 1, 0, 0, 1);
  const tP1 = ctx.makeRgbaTex(w, h, pass1, gl.LINEAR);
  const pass2Linear = drawSss(tP1, 0, 1, 1, 1);
  const pass2Srgb = drawSss(tP1, 0, 1, 1, 0);
  for (const t of [t0, t1, t3, tP1]) gl.deleteTexture(t);
  gl.deleteProgram(prog);
  return { pass1, pass2Linear, pass2Srgb };
}

/** Ordered browser-injectable helper list for P1 screen-space passes. */
export const P1_SCREEN_PASS_HELPERS = Object.freeze([
  runTaaPass,
  runGtaoPass,
  runSsrProbesPass,
  runSsrSkyIblPass,
  runSsrContactLagardeHit,
  runSsrPass,
  runSssPass,
]);
