// In-memory GLSL fault injectors for all 8 P1 mirrored shaders under `site/js/shaders/`.
// Proves every P1 parity check catches real shader bugs without modifying disk files.

import { buildMultiShaderMutations, replaceRequired } from "./mutation-utils.js";

/** Maps each P1 fault-injection case to the shader file, target category, and mutator. */
export const P1_MUTATIONS = Object.freeze({
  taaNoClamp: {
    shader: "taa.frag",
    target: "taa",
    mutate: (src) =>
      replaceRequired(
        src,
        "vec3 history = max(ycocg_to_rgb(clip_aabb(aabbMin, aabbMax, rgb_to_ycocg(historyRaw))), vec3(0.0));",
        "vec3 history = max(historyRaw, vec3(0.0));",
        "taa_ycocg_clip",
        "taa.frag",
      ),
  },
  taaBilinearHistory: {
    shader: "taa.frag",
    target: "taa",
    mutate: (src) =>
      replaceRequired(
        src,
        "vec3 historyRaw = sample_catmull_rom(u_src1, prevUv);",
        "vec3 historyRaw = texture(u_src1, prevUv).rgb;",
        "taa_catmull_rom",
        "taa.frag",
      ),
  },
  taaNoDisocclusion: {
    shader: "taa.frag",
    target: "taa",
    mutate: (src) =>
      replaceRequired(
        src,
        "if (disocc > 0.0) blend = max(blend, disocc);",
        "if (disocc > 99.0) blend = max(blend, disocc);",
        "taa_disocclusion",
        "taa.frag",
      ),
  },
  taaNoUpscaleKernel: {
    shader: "taa.frag",
    target: "taa",
    mutate: (src) =>
      replaceRequired(
        src,
        "vec3 current = (upscaling && reconW > 1e-6)",
        "vec3 current = (false && reconW > 1e-6)",
        "taa_upscale_kernel",
        "taa.frag",
      ),
  },
  gtaoSliceCoeff: {
    shader: "gtao.frag",
    target: "gtao",
    mutate: (src) =>
      replaceRequired(
        src,
        "return 0.25 * (-cos(2.0 * h1 - n) + cn + 2.0 * h1 * sn) + 0.25 * (-cos(2.0 * h2 - n) + cn + 2.0 * h2 * sn);",
        "return 0.50 * (-cos(2.0 * h1 - n) + cn + 2.0 * h1 * sn) + 0.25 * (-cos(2.0 * h2 - n) + cn + 2.0 * h2 * sn);",
        "gtao_slice",
        "gtao.frag",
      ),
  },
  ssrProbeOct: {
    shader: "ssr.frag",
    target: "ssrProbes",
    mutate: (src) =>
      replaceRequired(
        src,
        "if (d.z < 0.0) p = (1.0 - abs(p.yx)) * vec2(p.x >= 0.0 ? 1.0 : -1.0, p.y >= 0.0 ? 1.0 : -1.0);",
        "if (d.z < 0.0) p = p;",
        "ssr_oct_encode",
        "ssr.frag",
      ),
  },
  ssrSkyIbl: {
    shader: "ssr.frag",
    target: "ssrSkyIbl",
    mutate: (src) =>
      replaceRequired(
        src,
        "return mix(sample_sky_ibl_mip(m0, dir), sample_sky_ibl_mip(m1, dir), lod - m0);",
        "return sample_sky_ibl_mip(0.0, dir);",
        "ssr_sky_ibl",
        "ssr.frag",
      ),
  },
  ssrContactShadow: {
    shader: "ssr.frag",
    target: "ssrContact",
    mutate: (src) =>
      replaceRequired(
        src,
        "vis = min(vis, 1.0 - u_contactShadow.z * screenFade * endFade);",
        "vis = 1.0;",
        "ssr_contact_shadow",
        "ssr.frag",
      ),
  },
  ssrLagardeSo: {
    shader: "ssr.frag",
    target: "ssrLagarde",
    mutate: (src) =>
      replaceRequired(
        src,
        "float so = clamp(pow(max(nv + ao, 1e-4), exp2(-16.0 * rough - 1.0)) - 1.0 + ao, 0.0, 1.0);",
        "float so = 1.0;",
        "ssr_lagarde_so",
        "ssr.frag",
      ),
  },
  ssrMarchHit: {
    shader: "ssr.frag",
    target: "ssrHit",
    mutate: (src) =>
      replaceRequired(
        src,
        "reflected = mix(reflected, seen, trust);",
        "reflected = reflected;",
        "ssr_march_hit",
        "ssr.frag",
      ),
  },
  sssBurleyTail: {
    shader: "sss.frag",
    target: "sss",
    mutate: (src) =>
      replaceRequired(
        src,
        "return (exp(-r * invD) + exp(-r * invD / 3.0)) / (8.0 * d);",
        "return exp(-r * invD) / (8.0 * d);",
        "sss_burley_1d",
        "sss.frag",
      ),
  },
  airHgPhase: {
    shader: "air_inject.frag",
    target: "airLocal",
    mutate: (src) =>
      replaceRequired(
        src,
        "return (1.0 - g * g) / (4.0 * PI * d * sqrt(max(d, 1e-12)));",
        "return 1.0 / (4.0 * PI);",
        "air_hg",
        "air_inject.frag",
      ),
  },
  airRayleighPhase: {
    shader: "air_inject.frag",
    target: "airAerial",
    mutate: (src) =>
      replaceRequired(
        src,
        "return (3.0 / (16.0 * PI)) * (1.0 + c * c);",
        "return 3.0 / (16.0 * PI);",
        "air_rayleigh_phase",
        "air_inject.frag",
      ),
  },
  airKastenMass: {
    shader: "air.frag",
    target: "airSkyDome",
    mutate: (src) =>
      replaceRequired(
        src,
        "return 1.0 / (max(sin_h, 0.0) + 0.50572 * pow(h_deg + 6.07995, -1.6364));",
        "return 1.0;",
        "air_kasten",
        "air.frag",
      ),
  },
  airApplyOptical: {
    shader: "air_apply.frag",
    target: "airApply",
    mutate: (src) =>
      replaceRequired(
        src,
        "return d * (exp(-a0 / max(H, 1.0)) - exp(-a1 / max(H, 1.0))) / da;",
        "return d * 0.5;",
        "air_apply_optical_length",
        "air_apply.frag",
      ),
  },
  cloudsMultiScatter: {
    shader: "clouds.frag",
    target: "clouds",
    mutate: (src) =>
      replaceRequired(
        src,
        "amp *= 0.5;\n    ext *= 0.5;\n    ecc *= 0.5;",
        "amp *= 0.1;\n    ext *= 0.5;\n    ecc *= 0.5;",
        "clouds_multi_scatter",
        "clouds.frag",
      ),
  },
  cloudShadowTrans: {
    shader: "cloud_shadow.frag",
    target: "cloudShadow",
    mutate: (src) =>
      replaceRequired(
        src,
        "float trans = mix(0.12, 1.0, exp(-tau));",
        "float trans = mix(0.12, 1.0, exp(-tau * 0.2));",
        "cloud_shadow_trans",
        "cloud_shadow.frag",
      ),
  },
});

/** Builds mutated P1 shader sources keyed by mutation name without modifying disk files. */
export function buildP1Mutations(shaders, names = Object.keys(P1_MUTATIONS)) {
  return buildMultiShaderMutations(shaders, P1_MUTATIONS, names, "P1");
}
