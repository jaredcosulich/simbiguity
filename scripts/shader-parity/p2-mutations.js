// In-memory GLSL fault injectors for all 11 P2 mirrored shaders under `site/js/shaders/`.
// Proves every P2 parity check catches real shader bugs without modifying disk files.

import { buildMultiShaderMutations, replaceRequired } from "./mutation-utils.js";

/** Maps each P2 fault-injection case to the shader file, target category, and mutator. */
export const P2_MUTATIONS = Object.freeze({
  transmissionFresnel: {
    shader: "transmission.frag",
    target: "transmission",
    mutate: (src) =>
      replaceRequired(
        src,
        "return 0.5 * (r_par * r_par + r_perp * r_perp);",
        "return 0.04;",
        "transmission_fresnel",
        "transmission.frag",
      ),
  },
  transmissionDispersion: {
    shader: "transmission.frag",
    target: "transmission",
    mutate: (src) =>
      replaceRequired(
        src,
        "return max(1.0, ior_d + b_um2 * (1.0 / (lam_um * lam_um) - FRAUNHOFER_D_INV2));",
        "return ior_d;",
        "transmission_dispersion",
        "transmission.frag",
      ),
  },
  bloomDownWeights: {
    shader: "bloom_down.frag",
    target: "bloomDown",
    mutate: (src) =>
      replaceRequired(src, "vec3 s = 4.0 * tap(uv)", "vec3 s = 1.0 * tap(uv)", "bloom_down", "bloom_down.frag"),
  },
  bloomUpTent: {
    shader: "bloom_up.frag",
    target: "bloomUp",
    mutate: (src) =>
      replaceRequired(src, "return s / 16.0;", "return texture(u_src1, uv).rgb;", "bloom_up", "bloom_up.frag"),
  },
  motesInFrame: {
    shader: "motes.frag",
    target: "motes",
    mutate: (src) =>
      replaceRequired(
        src,
        "return abs(dot(q, right)) <= z * tw && abs(dot(q, up)) <= z * th ? 1.0 : 0.0;",
        "return 1.0;",
        "motes_in_frame",
        "motes.frag",
      ),
  },
  dofCocFormula: {
    shader: "dof.frag",
    target: "dof",
    mutate: (src) =>
      replaceRequired(
        src,
        "float coc = u_cameraDof.x * (1.0 - u_cameraDof.y / depth);",
        "float coc = u_cameraDof.x * 0.25;",
        "dof_coc",
        "dof.frag",
      ),
  },
  motionBlurShutter: {
    shader: "motion_blur.frag",
    target: "motionBlur",
    mutate: (src) =>
      replaceRequired(
        src,
        "vec2 vPx = vUv * shutterScale * res;",
        "vec2 vPx = vUv * res * 0.25;",
        "motion_blur_shutter",
        "motion_blur.frag",
      ),
  },
  depthSunSign: {
    shader: "depth.frag",
    target: "depth",
    mutate: (src) =>
      replaceRequired(
        src,
        ": -dot(v_world, u_shadowLight.xyz);",
        ": dot(v_world, u_shadowLight.xyz);",
        "depth_sun",
        "depth.frag",
      ),
  },
  terrainMorph: {
    shader: "terrain.vert",
    target: "terrain",
    mutate: (src) =>
      replaceRequired(
        src,
        "float h = mix(h_fine, 0.5 * (h_a + h_b), alpha);",
        "float h = h_fine;",
        "terrain_morph",
        "terrain.vert",
      ),
  },
  oceanCascadeAtten: {
    shader: "ocean.vert",
    target: "ocean",
    mutate: (src) =>
      replaceRequired(
        src,
        "float w0 = smoothstep(3200.0, 800.0, dist);",
        "float w0 = 0.0;",
        "ocean_cascade",
        "ocean.vert",
      ),
  },
  impostorOctFold: {
    shader: "impostor.vert",
    target: "impostor",
    mutate: (src) =>
      replaceRequired(
        src,
        "uv = (1.0 - abs(uv.yx)) * s;",
        "uv = uv;",
        "impostor_oct",
        "impostor.vert",
      ),
  },
  grassBendDecode: {
    shader: "grass.vert",
    target: "grass",
    mutate: (src) =>
      replaceRequired(
        src,
        "vec2 tileBend = ((bendTex.rg * 255.0 - 128.0) / 127.0) * u_grassParams.x;",
        "vec2 tileBend = vec2(0.0);",
        "grass_bend",
        "grass.vert",
      ),
  },
});

/** Builds mutated P2 shader sources keyed by mutation name without modifying disk files. */
export function buildP2Mutations(shaders, names = Object.keys(P2_MUTATIONS)) {
  return buildMultiShaderMutations(shaders, P2_MUTATIONS, names, "P2");
}
