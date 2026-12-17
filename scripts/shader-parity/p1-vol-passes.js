// Browser-side WebGL2 pass executors for P1 volumetric & atmospheric shaders
// (`air.frag`, `air_apply.frag`, `clouds.frag`, `cloud_shadow.frag`).
// Self-contained functions injected via `runInWebGL2Browser(..., { helpers })`.

/** Executes `air.frag` across local fog+volume, combined aerial march, and curved sky dome. */
export function runAirPass(ctx, fullscreenVertSrc, src, rustRef, subset = null) {
  const { gl } = ctx;
  const prog = ctx.link(fullscreenVertSrc, src);
  const want = (k) => !subset || subset === k;
  const out = {};

  if (want("airLocal")) {
    const loc = rustRef.air.local;
    const mu = loc.mediumUniforms;
    out.local = ctx.drawFs(prog, 1, 1, (p) => {
      ctx.bind2D(p, "u_src2", 2, ctx.dummyDepthHalf);
      gl.uniformMatrix4fv(gl.getUniformLocation(p, "u_invViewProj"), false, new Float32Array(loc.invViewProj));
      gl.uniform4f(gl.getUniformLocation(p, "u_eye"), loc.eye[0], loc.eye[1], loc.eye[2], 1);
      gl.uniform1f(gl.getUniformLocation(p, "u_exposure"), loc.exposure);
      gl.uniform1f(gl.getUniformLocation(p, "u_ambient"), loc.ambient);
      gl.uniform4fv(gl.getUniformLocation(p, "u_airMedium"), new Float32Array(mu[0]));
      gl.uniform4fv(gl.getUniformLocation(p, "u_airGrid"), new Float32Array(mu[1]));
      gl.uniform4fv(gl.getUniformLocation(p, "u_airVolume0Min"), new Float32Array(mu[2]));
      gl.uniform4fv(gl.getUniformLocation(p, "u_airVolume0Max"), new Float32Array(mu[3]));
      gl.uniform4fv(gl.getUniformLocation(p, "u_airVolume1Min"), new Float32Array(mu[4]));
      gl.uniform4fv(gl.getUniformLocation(p, "u_airVolume1Max"), new Float32Array(mu[5]));
      gl.uniform4f(gl.getUniformLocation(p, "u_atmosRayleigh"), 0, 0, 0, 0);
      gl.uniform4f(gl.getUniformLocation(p, "u_pass"), 0, 0, 1, 1);
      gl.uniform1i(gl.getUniformLocation(p, "u_lightCount"), loc.lights.length);
      gl.uniform4fv(gl.getUniformLocation(p, "u_lights[0]"), new Float32Array(loc.lights.flat()));
      gl.uniform4f(gl.getUniformLocation(p, "u_shadowCascadeSplits"), 0, 0, 0, 0);
    })[0];
  }

  const au = rustRef.air.aerial.atmosUniforms;
  const setAtmos = (p) => {
    gl.uniform4fv(gl.getUniformLocation(p, "u_atmosRayleigh"), new Float32Array(au[0]));
    gl.uniform4fv(gl.getUniformLocation(p, "u_atmosAerosol"), new Float32Array(au[1]));
    gl.uniform4fv(gl.getUniformLocation(p, "u_atmosScale"), new Float32Array(au[2]));
    gl.uniform4fv(gl.getUniformLocation(p, "u_atmosSun"), new Float32Array(au[3]));
    gl.uniform4fv(gl.getUniformLocation(p, "u_atmosSunColor"), new Float32Array(au[4]));
    gl.uniform4fv(gl.getUniformLocation(p, "u_atmosSkyColor"), new Float32Array(au[5]));
  };

  if (want("airAerial")) {
    const ae = rustRef.air.aerial;
    out.aerial = ctx.drawFs(prog, 1, 1, (p) => {
      ctx.bind2D(p, "u_src2", 2, ctx.dummyDepthHalf);
      gl.uniformMatrix4fv(gl.getUniformLocation(p, "u_invViewProj"), false, new Float32Array(ae.invViewProj));
      gl.uniform4f(gl.getUniformLocation(p, "u_eye"), ae.eye[0], ae.eye[1], ae.eye[2], 1);
      gl.uniform1f(gl.getUniformLocation(p, "u_exposure"), ae.exposure);
      gl.uniform1f(gl.getUniformLocation(p, "u_ambient"), 0);
      gl.uniform4f(gl.getUniformLocation(p, "u_airMedium"), 0, 0, 0, ae.froxels[3]);
      gl.uniform4f(gl.getUniformLocation(p, "u_airGrid"), 0, ae.froxels[1], ae.froxels[2], 0);
      gl.uniform4f(gl.getUniformLocation(p, "u_airVolume0Min"), 0, 0, 0, 0);
      gl.uniform4f(gl.getUniformLocation(p, "u_airVolume1Min"), 0, 0, 0, 0);
      setAtmos(p);
      gl.uniform4f(gl.getUniformLocation(p, "u_pass"), 0, 0, 1, 1);
      gl.uniform1i(gl.getUniformLocation(p, "u_lightCount"), 0);
    })[0];
  }

  if (want("airSkyDome")) {
    out.skyDome = {};
    const sd = rustRef.air.skyDome;
    for (const c of sd.cases) {
      out.skyDome[c.name] = ctx
        .drawFs(prog, 1, 1, (p) => {
          ctx.bind2D(p, "u_src2", 2, ctx.dummyDepthOne);
          gl.uniformMatrix4fv(gl.getUniformLocation(p, "u_invViewProj"), false, new Float32Array(c.invViewProj));
          gl.uniform4f(gl.getUniformLocation(p, "u_eye"), sd.eye[0], sd.eye[1], sd.eye[2], 1);
          gl.uniform1f(gl.getUniformLocation(p, "u_exposure"), sd.exposure);
          setAtmos(p);
          gl.uniform4f(gl.getUniformLocation(p, "u_pass"), 0, 0, 1, 1);
        })[0]
        .slice(0, 3);
    }
  }

  gl.deleteProgram(prog);
  return out;
}

/** Executes `air_apply.frag` for local tent compositing, sloped/flat optical length, and sky passthrough. */
export function runAirApplyPass(ctx, fullscreenVertSrc, src, rustRef) {
  const { gl } = ctx;
  const prog = ctx.link(fullscreenVertSrc, src);
  const aa = rustRef.airApply;
  const scTex = ctx.makeRgbaTex(aa.width, aa.height, aa.scene);
  const airTex = ctx.makeRgbaTex(aa.width, aa.height, aa.air, gl.LINEAR);
  const local = ctx.drawFs(prog, aa.width, aa.height, (p) => {
    ctx.bind2D(p, "u_src0", 0, scTex);
    ctx.bind2D(p, "u_src1", 1, airTex);
    ctx.bind2D(p, "u_src2", 2, ctx.dummyDepthHalf);
    gl.uniform4f(gl.getUniformLocation(p, "u_atmosRayleigh"), 0, 0, 0, 0);
    gl.uniform4f(gl.getUniformLocation(p, "u_pass"), 0, 0, 1 / aa.width, 1 / aa.height);
  });
  const scPxTex = ctx.makeRgbaTex(1, 1, [aa.scenePx]);
  const airPxTex = ctx.makeRgbaTex(1, 1, [aa.airPx], gl.LINEAR);
  const au = aa.atmosUniforms;
  const runAtmos = (invMat, depthTex) =>
    ctx
      .drawFs(prog, 1, 1, (p) => {
        ctx.bind2D(p, "u_src0", 0, scPxTex);
        ctx.bind2D(p, "u_src1", 1, airPxTex);
        ctx.bind2D(p, "u_src2", 2, depthTex);
        gl.uniformMatrix4fv(gl.getUniformLocation(p, "u_invViewProj"), false, new Float32Array(invMat));
        gl.uniform4f(gl.getUniformLocation(p, "u_eye"), aa.eye[0], aa.eye[1], aa.eye[2], 1);
        gl.uniform4fv(gl.getUniformLocation(p, "u_atmosRayleigh"), new Float32Array(au[0]));
        gl.uniform4fv(gl.getUniformLocation(p, "u_atmosAerosol"), new Float32Array(au[1]));
        gl.uniform4fv(gl.getUniformLocation(p, "u_atmosScale"), new Float32Array(au[2]));
        gl.uniform4f(gl.getUniformLocation(p, "u_pass"), 0, 0, 1, 1);
      })[0]
      .slice(0, 3);
  const sloped = runAtmos(aa.invSloped, ctx.dummyDepthHalf);
  const flat = runAtmos(aa.invFlat, ctx.dummyDepthHalf);
  const sky = runAtmos(aa.invFlat, ctx.dummyDepthOne);
  for (const t of [scTex, airTex, scPxTex, airPxTex]) gl.deleteTexture(t);
  gl.deleteProgram(prog);
  return { local, sloped, flat, sky };
}

/** Executes `clouds.frag` across all 4 `CloudType` variants using the 3D base & detail noise volumes. */
export function runCloudsPass(ctx, fullscreenVertSrc, src, rustRef, cloudVolTex, cloudDetailTex = ctx.dummy2d) {
  const { gl } = ctx;
  const prog = ctx.link(fullscreenVertSrc, src);
  const cl = rustRef.clouds;
  const out = {};
  for (const c of cl.cases) {
    const u = c.uniforms;
    out[c.name] = ctx.drawFs(prog, 1, 1, (p) => {
      gl.activeTexture(gl.TEXTURE6);
      gl.bindTexture(gl.TEXTURE_3D, cloudVolTex);
      gl.uniform1i(gl.getUniformLocation(p, "u_volume"), 6);
      gl.activeTexture(gl.TEXTURE5);
      gl.bindTexture(gl.TEXTURE_3D, cloudDetailTex);
      gl.uniform1i(gl.getUniformLocation(p, "u_cloudDetail"), 5);
      ctx.bind2D(p, "u_src0", 0, ctx.dummy2d);
      ctx.bind2D(p, "u_src2", 2, ctx.dummyDepthOne);
      ctx.bind2D(p, "u_cloudCoverageMap", 3, ctx.dummy2d);
      gl.uniformMatrix4fv(gl.getUniformLocation(p, "u_invViewProj"), false, new Float32Array(cl.invViewProj));
      gl.uniform4f(gl.getUniformLocation(p, "u_eye"), cl.eye[0], cl.eye[1], cl.eye[2], 1);
      gl.uniform1f(gl.getUniformLocation(p, "u_exposure"), cl.exposure);
      gl.uniform4f(gl.getUniformLocation(p, "u_pass"), 0, 0, 1, 1);
      gl.uniform4fv(gl.getUniformLocation(p, "u_cloudLayer"), new Float32Array(u[0]));
      gl.uniform4fv(gl.getUniformLocation(p, "u_cloudWind"), new Float32Array(u[1]));
      gl.uniform4fv(gl.getUniformLocation(p, "u_cloudSun"), new Float32Array(u[2]));
      gl.uniform4fv(gl.getUniformLocation(p, "u_cloudLight"), new Float32Array(u[3]));
      gl.uniform4fv(gl.getUniformLocation(p, "u_cloudSky"), new Float32Array(u[4]));
      gl.uniform4f(gl.getUniformLocation(p, "u_cloudCoverage"), 0, 0, 0, 0);
      gl.uniform4f(gl.getUniformLocation(p, "u_skySh6"), 0, 0, 0, 0);
    })[0];
  }
  gl.deleteProgram(prog);
  return out;
}

/** Executes `cloud_shadow.frag` for cumulus 4x4 grid and uniform overcast ground shadow. */
export function runCloudShadowPass(ctx, fullscreenVertSrc, src, rustRef, cloudVolTex, uniformCloudVolTex) {
  const { gl } = ctx;
  const prog = ctx.link(fullscreenVertSrc, src);
  const cs = rustRef.cloudShadow;
  const drawShadow = (volTex, u, size) =>
    ctx
      .drawFs(prog, size, size, (p) => {
        gl.activeTexture(gl.TEXTURE6);
        gl.bindTexture(gl.TEXTURE_3D, volTex);
        gl.uniform1i(gl.getUniformLocation(p, "u_volume"), 6);
        ctx.bind2D(p, "u_cloudCoverageMap", 3, ctx.dummy2d);
        gl.uniform4f(gl.getUniformLocation(p, "u_pass"), 0, 0, 1 / size, 1 / size);
        gl.uniform4fv(gl.getUniformLocation(p, "u_cloudLayer"), new Float32Array(u[0]));
        gl.uniform4fv(gl.getUniformLocation(p, "u_cloudWind"), new Float32Array(u[1]));
        gl.uniform4fv(gl.getUniformLocation(p, "u_cloudSun"), new Float32Array(u[2]));
        gl.uniform4f(gl.getUniformLocation(p, "u_cloudShadow"), 0, 0, 1 / cs.span, 1);
        gl.uniform4f(gl.getUniformLocation(p, "u_cloudCoverage"), 0, 0, 0, 0);
      })
      .map((px) => px[0]);
  const cumulus = drawShadow(cloudVolTex, cs.cumulusUniforms, cs.size);
  const overcast = drawShadow(uniformCloudVolTex, cs.overcastUniforms, 1)[0];
  gl.deleteProgram(prog);
  return { cumulus, overcast };
}

/** Ordered browser-injectable helper list for P1 volumetric passes. */
export const P1_VOL_PASS_HELPERS = Object.freeze([
  runAirPass,
  runAirApplyPass,
  runCloudsPass,
  runCloudShadowPass,
]);
