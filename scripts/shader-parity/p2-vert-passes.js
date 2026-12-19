// Browser-side WebGL2 Transform Feedback pass executors for P2 vertex shaders
// (`terrain.vert`, `ocean.vert`, `impostor.vert`, `grass.vert`).
// Self-contained functions injected via `runInWebGL2Browser(..., { helpers })`.

/** Executes `terrain.vert` via Transform Feedback capturing `v_world` and `v_normal`. */
export function runTerrainPass(ctx, src, rustRef, terrainAtlasTex) {
  const { gl } = ctx;
  const prog = ctx.link(src, ctx.TF_DUMMY_FRAG, ctx.TF_VARYINGS);
  const t = rustRef.terrain;
  const out = {};
  for (const c of t.cases) {
    const rows = ctx.runTfPoints(
      prog,
      1,
      () => ctx.makeQuadVao([c.ix, 0, c.iz, 0, 1, 0], 6, [[0, 3, 0], [1, 3, 3]]),
      (p) => {
        ctx.bind2D(p, "u_terrainHeightMap", 0, terrainAtlasTex);
        gl.uniformMatrix4fv(gl.getUniformLocation(p, "u_viewProj"), false, ctx.ID);
        gl.uniform4fv(gl.getUniformLocation(p, "u_terrainRing"), new Float32Array(c.ring));
        gl.uniform4fv(gl.getUniformLocation(p, "u_terrainAtlas"), new Float32Array(c.atlas));
        gl.uniform4f(gl.getUniformLocation(p, "u_terrainHeight"), t.minHeight, t.heightScale, t.levels, 0);
      },
    );
    out[c.name] = rows[0];
  }
  gl.deleteProgram(prog);
  return out;
}

/** Executes `ocean.vert` via Transform Feedback capturing `v_world`, `v_normal`, and `v_tint`. */
export function runOceanPass(ctx, src, rustRef, oceanAtlasTex) {
  const { gl } = ctx;
  const prog = ctx.link(src, ctx.TF_DUMMY_FRAG, ctx.TF_VARYINGS);
  const oc = rustRef.ocean;
  const out = {};
  for (const c of oc.cases) {
    const rows = ctx.runTfPoints(
      prog,
      1,
      () => ctx.makeQuadVao([c.ix, 0, c.iz, 0, 1, 0], 6, [[0, 3, 0], [1, 3, 3]]),
      (p) => {
        ctx.bind2D(p, "u_heightMap", 0, oceanAtlasTex);
        gl.uniformMatrix4fv(gl.getUniformLocation(p, "u_viewProj"), false, ctx.ID);
        gl.uniform4fv(gl.getUniformLocation(p, "u_terrainRing"), new Float32Array(c.ring));
        gl.uniform4fv(gl.getUniformLocation(p, "u_terrainAtlas"), new Float32Array(c.atlas));
        gl.uniform4fv(gl.getUniformLocation(p, "u_oceanCascade"), new Float32Array(oc.cascade));
        gl.uniform4fv(gl.getUniformLocation(p, "u_oceanScale"), new Float32Array(oc.scale));
        gl.uniform4fv(gl.getUniformLocation(p, "u_oceanWater"), new Float32Array(oc.water));
      },
    );
    out[c.name] = rows[0];
  }
  gl.deleteProgram(prog);
  return out;
}

/** Executes `impostor.vert` via Transform Feedback capturing `v_world`, `v_normal`, and `v_uv`. */
export function runImpostorPass(ctx, src, rustRef) {
  const { gl } = ctx;
  const prog = ctx.link(src, ctx.TF_DUMMY_FRAG, ctx.TF_VARYINGS);
  const im = rustRef.impostor;
  const out = {};
  for (const c of im.cases) {
    const verts = [
      c.quadPos[0], c.quadPos[1], 0,
      c.uvIn[0], c.uvIn[1],
      c.center[0], c.center[1], c.center[2], 1.0,
      c.rot[0], c.rot[1], c.rot[2], c.rot[3],
      1, 1, 1, 1,
    ];
    const rows = ctx.runTfPoints(
      prog,
      1,
      () => ctx.makeQuadVao(verts, 17, [[0, 3, 0], [3, 2, 3], [5, 4, 5], [6, 4, 9], [7, 4, 13]]),
      (p) => {
        gl.uniformMatrix4fv(gl.getUniformLocation(p, "u_viewProj"), false, ctx.ID);
        gl.uniform4f(gl.getUniformLocation(p, "u_eye"), c.eye[0], c.eye[1], c.eye[2], 1);
        gl.uniform4f(gl.getUniformLocation(p, "u_impostor"), im.grid, im.radius, 0, 0);
      },
    );
    out[c.name] = rows[0];
  }
  gl.deleteProgram(prog);
  return out;
}

/** Executes `grass.vert` via Transform Feedback capturing `v_world`, `v_normal`, and `v_tint`. */
export function runGrassPass(ctx, src, rustRef, grassBendTex) {
  const { gl } = ctx;
  const prog = ctx.link(src, ctx.TF_DUMMY_FRAG, ctx.TF_VARYINGS);
  const gr = rustRef.grass;
  const out = {};
  for (const c of gr.cases) {
    const verts = [
      c.pos[0], c.pos[1], c.pos[2],
      c.normal[0], c.normal[1], c.normal[2],
      0.5, 0.5,
      1, 0, 0, 1,
      c.instPosScale[0], c.instPosScale[1], c.instPosScale[2], c.instPosScale[3],
      c.instRot[0], c.instRot[1], c.instRot[2], c.instRot[3],
      c.instTint[0], c.instTint[1], c.instTint[2], c.instTint[3],
    ];
    const rows = ctx.runTfPoints(
      prog,
      1,
      () =>
        ctx.makeQuadVao(verts, 24, [
          [0, 3, 0],
          [1, 3, 3],
          [3, 2, 6],
          [4, 4, 8],
          [5, 4, 12],
          [6, 4, 16],
          [7, 4, 20],
        ]),
      (p) => {
        ctx.bind2D(p, "u_grassBendMap", 0, grassBendTex);
        gl.uniformMatrix4fv(gl.getUniformLocation(p, "u_viewProj"), false, ctx.ID);
        gl.uniform4fv(gl.getUniformLocation(p, "u_grassBounds"), new Float32Array(gr.bounds));
        gl.uniform4f(gl.getUniformLocation(p, "u_grassParams"), gr.maxBend, 0, 0, 0);
      },
    );
    out[c.name] = rows[0];
  }
  gl.deleteProgram(prog);
  return out;
}

/** Ordered browser-injectable helper list for P2 Transform Feedback vertex passes. */
export const P2_VERT_PASS_HELPERS = Object.freeze([
  runTerrainPass,
  runOceanPass,
  runImpostorPass,
  runGrassPass,
]);
