// Browser-side WebGL2 pass executors for P1 volumetric & atmospheric shaders
// (`air_inject.frag`, `air_integrate.frag`, `air.frag`, `air_apply.frag`,
// `clouds.frag`, `cloud_shadow.frag`).
// Self-contained functions injected via `runInWebGL2Browser(..., { helpers })`.

/** Executes `air_inject.frag` for local fog+volume and aerial perspective across an 8x8 froxel atlas. */
export function runAirInjectPass(ctx, fullscreenVertSrc, src, rustRef, subset = null) {
  const { gl } = ctx;
  const prog = ctx.link(fullscreenVertSrc, src);
  const want = (k) => !subset || subset === k;
  const out = {};

  if (want("airLocal") || want("airInject")) {
    const loc = rustRef.air.local;
    const mu = loc.mediumUniforms;
    const raw = ctx.drawFs(prog, 8, 8, (p) => {
      ctx.bind2D(p, "u_src0", 0, ctx.dummy2d);
      gl.uniformMatrix4fv(gl.getUniformLocation(p, "u_invViewProj"), false, new Float32Array(loc.invViewProj));
      gl.uniformMatrix4fv(gl.getUniformLocation(p, "u_reproject"), false, new Float32Array(loc.invViewProj));
      gl.uniform4f(gl.getUniformLocation(p, "u_eye"), loc.eye[0], loc.eye[1], loc.eye[2], 1);
      gl.uniform1f(gl.getUniformLocation(p, "u_exposure"), loc.exposure);
      gl.uniform1f(gl.getUniformLocation(p, "u_ambient"), loc.ambient);
      gl.uniform4fv(gl.getUniformLocation(p, "u_airMedium"), new Float32Array(mu[0]));
      gl.uniform4fv(gl.getUniformLocation(p, "u_airGrid"), new Float32Array(mu[1]));
      gl.uniform4fv(gl.getUniformLocation(p, "u_airVolume0Min"), new Float32Array(mu[2]));
      gl.uniform4fv(gl.getUniformLocation(p, "u_airVolume0Max"), new Float32Array(mu[3]));
      gl.uniform4fv(gl.getUniformLocation(p, "u_airVolume1Min"), new Float32Array(mu[4]));
      gl.uniform4fv(gl.getUniformLocation(p, "u_airVolume1Max"), new Float32Array(mu[5]));
      gl.uniform4fv(gl.getUniformLocation(p, "u_airFroxel"), new Float32Array(loc.froxelAtlas));
      gl.uniform4f(gl.getUniformLocation(p, "u_airTemporal"), 0, 0, 0, 0);
      gl.uniform4f(gl.getUniformLocation(p, "u_atmosRayleigh"), 0, 0, 0, 0);
      gl.uniform4f(gl.getUniformLocation(p, "u_pass"), loc.jitter, 0, 1 / 8, 1 / 8);
      gl.uniform1i(gl.getUniformLocation(p, "u_lightCount"), loc.lights.length);
      gl.uniform4fv(gl.getUniformLocation(p, "u_lights[0]"), new Float32Array(loc.lights.flat()));
      gl.uniform4f(gl.getUniformLocation(p, "u_shadowCascadeSplits"), 0, 0, 0, 0);
    });
    out.local = raw.slice(0, loc.expectedInject.length);
  }

  if (want("airAerial") || want("airInject")) {
    const ae = rustRef.air.aerial;
    const au = ae.atmosUniforms;
    const raw = ctx.drawFs(prog, 8, 8, (p) => {
      ctx.bind2D(p, "u_src0", 0, ctx.dummy2d);
      gl.uniformMatrix4fv(gl.getUniformLocation(p, "u_invViewProj"), false, new Float32Array(ae.invViewProj));
      gl.uniformMatrix4fv(gl.getUniformLocation(p, "u_reproject"), false, new Float32Array(ae.invViewProj));
      gl.uniform4f(gl.getUniformLocation(p, "u_eye"), ae.eye[0], ae.eye[1], ae.eye[2], 1);
      gl.uniform1f(gl.getUniformLocation(p, "u_exposure"), ae.exposure);
      gl.uniform1f(gl.getUniformLocation(p, "u_ambient"), 0);
      gl.uniform4f(gl.getUniformLocation(p, "u_airMedium"), 0, 0, 0, ae.froxels[3]);
      gl.uniform4f(gl.getUniformLocation(p, "u_airGrid"), 0, ae.froxels[1], ae.froxels[2], 0);
      gl.uniform4f(gl.getUniformLocation(p, "u_airVolume0Min"), 0, 0, 0, 0);
      gl.uniform4f(gl.getUniformLocation(p, "u_airVolume1Min"), 0, 0, 0, 0);
      gl.uniform4fv(gl.getUniformLocation(p, "u_airFroxel"), new Float32Array(ae.froxelAtlas));
      gl.uniform4f(gl.getUniformLocation(p, "u_airTemporal"), 0, 0, 0, 0);
      gl.uniform4fv(gl.getUniformLocation(p, "u_atmosRayleigh"), new Float32Array(au[0]));
      gl.uniform4fv(gl.getUniformLocation(p, "u_atmosAerosol"), new Float32Array(au[1]));
      gl.uniform4fv(gl.getUniformLocation(p, "u_atmosScale"), new Float32Array(au[2]));
      gl.uniform4fv(gl.getUniformLocation(p, "u_atmosSun"), new Float32Array(au[3]));
      gl.uniform4fv(gl.getUniformLocation(p, "u_atmosSunColor"), new Float32Array(au[4]));
      gl.uniform4fv(gl.getUniformLocation(p, "u_atmosSkyColor"), new Float32Array(au[5]));
      gl.uniform4f(gl.getUniformLocation(p, "u_pass"), ae.jitter, 0, 1 / 8, 1 / 8);
      gl.uniform1i(gl.getUniformLocation(p, "u_lightCount"), 0);
    });
    out.aerial = raw.slice(0, ae.expectedInject.length);
  }

  gl.deleteProgram(prog);
  return out;
}

/** Executes `air_integrate.frag` front-to-back over injected froxel slices for local and aerial cases. */
export function runAirIntegratePass(ctx, fullscreenVertSrc, src, rustRef, injectedOverride = null) {
  const { gl } = ctx;
  const prog = ctx.link(fullscreenVertSrc, src);
  const pad64 = (rows) => {
    const out = new Array(64);
    for (let i = 0; i < 64; i++) out[i] = i < rows.length ? rows[i] : [0, 0, 0, 0];
    return out;
  };
  const loc = rustRef.air.local;
  const mu = loc.mediumUniforms;
  const locTex = ctx.makeRgbaTex(8, 8, pad64(injectedOverride?.local ?? loc.expectedInject));
  const local = ctx.drawFs(prog, 8, 8, (p) => {
    ctx.bind2D(p, "u_src0", 0, locTex);
    gl.uniformMatrix4fv(gl.getUniformLocation(p, "u_invViewProj"), false, new Float32Array(loc.invViewProj));
    gl.uniform4f(gl.getUniformLocation(p, "u_eye"), loc.eye[0], loc.eye[1], loc.eye[2], 1);
    gl.uniform4fv(gl.getUniformLocation(p, "u_airMedium"), new Float32Array(mu[0]));
    gl.uniform4fv(gl.getUniformLocation(p, "u_airGrid"), new Float32Array(mu[1]));
    gl.uniform4fv(gl.getUniformLocation(p, "u_airFroxel"), new Float32Array(loc.froxelAtlas));
    gl.uniform4f(gl.getUniformLocation(p, "u_atmosRayleigh"), 0, 0, 0, 0);
  }).slice(0, loc.expectedIntegrate.length);

  const ae = rustRef.air.aerial;
  const au = ae.atmosUniforms;
  const aeTex = ctx.makeRgbaTex(8, 8, pad64(injectedOverride?.aerial ?? ae.expectedInject));
  const aerial = ctx.drawFs(prog, 8, 8, (p) => {
    ctx.bind2D(p, "u_src0", 0, aeTex);
    gl.uniformMatrix4fv(gl.getUniformLocation(p, "u_invViewProj"), false, new Float32Array(ae.invViewProj));
    gl.uniform4f(gl.getUniformLocation(p, "u_eye"), ae.eye[0], ae.eye[1], ae.eye[2], 1);
    gl.uniform4f(gl.getUniformLocation(p, "u_airMedium"), 0, 0, 0, ae.froxels[3]);
    gl.uniform4f(gl.getUniformLocation(p, "u_airGrid"), 0, ae.froxels[1], ae.froxels[2], 0);
    gl.uniform4fv(gl.getUniformLocation(p, "u_airFroxel"), new Float32Array(ae.froxelAtlas));
    gl.uniform4fv(gl.getUniformLocation(p, "u_atmosRayleigh"), new Float32Array(au[0]));
    gl.uniform4fv(gl.getUniformLocation(p, "u_atmosAerosol"), new Float32Array(au[1]));
    gl.uniform4fv(gl.getUniformLocation(p, "u_atmosScale"), new Float32Array(au[2]));
  }).slice(0, ae.expectedIntegrate.length);

  gl.deleteTexture(locTex);
  gl.deleteTexture(aeTex);
  gl.deleteProgram(prog);
  return { local, aerial };
}

/** Executes `air.frag` across integrated-atlas lookup (local + aerial) and curved sky dome. */
export function runAirPass(ctx, fullscreenVertSrc, src, rustRef, subset = null, integratedOverride = null) {
  const { gl } = ctx;
  const prog = ctx.link(fullscreenVertSrc, src);
  const want = (k) => !subset || subset === k;
  const out = {};
  const pad64 = (rows) => {
    const arr = new Array(64);
    for (let i = 0; i < 64; i++) arr[i] = i < rows.length ? rows[i] : [0, 0, 0, 1];
    return arr;
  };

  if (want("airLocal")) {
    const loc = rustRef.air.local;
    const mu = loc.mediumUniforms;
    const intTex = ctx.makeRgbaTex(8, 8, pad64(integratedOverride?.local ?? loc.expectedIntegrate), gl.LINEAR);
    out.local = ctx.drawFs(prog, 1, 1, (p) => {
      ctx.bind2D(p, "u_src0", 0, intTex);
      ctx.bind2D(p, "u_src2", 2, ctx.dummyDepthHalf);
      gl.uniformMatrix4fv(gl.getUniformLocation(p, "u_invViewProj"), false, new Float32Array(loc.invViewProj));
      gl.uniform4f(gl.getUniformLocation(p, "u_eye"), loc.eye[0], loc.eye[1], loc.eye[2], 1);
      gl.uniform1f(gl.getUniformLocation(p, "u_exposure"), loc.exposure);
      gl.uniform4fv(gl.getUniformLocation(p, "u_airMedium"), new Float32Array(mu[0]));
      gl.uniform4fv(gl.getUniformLocation(p, "u_airGrid"), new Float32Array(mu[1]));
      gl.uniform4fv(gl.getUniformLocation(p, "u_airFroxel"), new Float32Array(loc.froxelAtlas));
      gl.uniform4f(gl.getUniformLocation(p, "u_atmosRayleigh"), 0, 0, 0, 0);
      gl.uniform4f(gl.getUniformLocation(p, "u_pass"), 0, 0, 1, 1);
    })[0];
    gl.deleteTexture(intTex);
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
    const intTex = ctx.makeRgbaTex(8, 8, pad64(integratedOverride?.aerial ?? ae.expectedIntegrate), gl.LINEAR);
    out.aerial = ctx.drawFs(prog, 1, 1, (p) => {
      ctx.bind2D(p, "u_src0", 0, intTex);
      ctx.bind2D(p, "u_src2", 2, ctx.dummyDepthHalf);
      gl.uniformMatrix4fv(gl.getUniformLocation(p, "u_invViewProj"), false, new Float32Array(ae.invViewProj));
      gl.uniform4f(gl.getUniformLocation(p, "u_eye"), ae.eye[0], ae.eye[1], ae.eye[2], 1);
      gl.uniform1f(gl.getUniformLocation(p, "u_exposure"), ae.exposure);
      gl.uniform4f(gl.getUniformLocation(p, "u_airMedium"), 0, 0, 0, ae.froxels[3]);
      gl.uniform4f(gl.getUniformLocation(p, "u_airGrid"), 0, ae.froxels[1], ae.froxels[2], 0);
      gl.uniform4fv(gl.getUniformLocation(p, "u_airFroxel"), new Float32Array(ae.froxelAtlas));
      setAtmos(p);
      gl.uniform4f(gl.getUniformLocation(p, "u_pass"), 0, 0, 1, 1);
    })[0];
    gl.deleteTexture(intTex);
  }

  if (want("airSkyDome")) {
    out.skyDome = {};
    const sd = rustRef.air.skyDome;
    for (const c of sd.cases) {
      out.skyDome[c.name] = ctx
        .drawFs(prog, 1, 1, (p) => {
          ctx.bind2D(p, "u_src0", 0, ctx.dummy2d);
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
  runAirInjectPass,
  runAirIntegratePass,
  runAirPass,
  runAirApplyPass,
  runCloudsPass,
  runCloudShadowPass,
]);
