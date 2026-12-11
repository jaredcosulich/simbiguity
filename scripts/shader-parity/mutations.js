// In-memory GLSL fault injectors for `site/js/shaders/pbr.frag`.
// Used by the shader-parity prototype to prove that broken shadow filters are
// caught without ever editing tracked shader files on disk.

/** Replaces `compare_bilinear_2d` with nearest-texel shadow comparison. */
export function mutateNearest(src) {
  const re =
    /float compare_bilinear_2d\(int s, vec2 uv, ivec2 origin, int dim, float refDist\) \{[\s\S]*?\n\}/;
  if (!re.test(src)) throw new Error("compare_bilinear_2d not found in pbr.frag");
  return src.replace(
    re,
    `float compare_bilinear_2d(int s, vec2 uv, ivec2 origin, int dim, float refDist) {
  if (any(lessThan(uv, vec2(0.0))) || any(greaterThan(uv, vec2(1.0)))) return 1.0;
  ivec2 tc = clamp(ivec2(floor(uv * float(dim))), ivec2(0), ivec2(dim - 1)) + origin;
  return fetch_shadow_2d(s, tc) < refDist ? 0.0 : 1.0;
}`,
  );
}

/** Replaces bilinear comparison blending with bilinear raw-depth averaging before `< refDist`. */
export function mutateAverageDepth(src) {
  const target = `  float b00 = fetch_shadow_2d(s, ivec2(c0.x, c0.y)) < refDist ? 0.0 : 1.0;
  float b10 = fetch_shadow_2d(s, ivec2(c1.x, c0.y)) < refDist ? 0.0 : 1.0;
  float b01 = fetch_shadow_2d(s, ivec2(c0.x, c1.y)) < refDist ? 0.0 : 1.0;
  float b11 = fetch_shadow_2d(s, ivec2(c1.x, c1.y)) < refDist ? 0.0 : 1.0;
  return mix(mix(b00, b10, f.x), mix(b01, b11, f.x), f.y);`;
  if (!src.includes(target)) throw new Error("bilinear blend block not found in pbr.frag");
  return src.replace(
    target,
    `  float d00 = fetch_shadow_2d(s, ivec2(c0.x, c0.y));
  float d10 = fetch_shadow_2d(s, ivec2(c1.x, c0.y));
  float d01 = fetch_shadow_2d(s, ivec2(c0.x, c1.y));
  float d11 = fetch_shadow_2d(s, ivec2(c1.x, c1.y));
  return mix(mix(d00, d10, f.x), mix(d01, d11, f.x), f.y) < refDist ? 0.0 : 1.0;`,
  );
}

/** Lowers `MIN_FILTER_TEXELS` from `1.5` to `0.5` to break the near-hard sun floor. */
export function mutateBrokenFloor(src) {
  const target = "const float MIN_FILTER_TEXELS = 1.5;";
  if (!src.includes(target)) throw new Error("MIN_FILTER_TEXELS not found in pbr.frag");
  return src.replace(target, "const float MIN_FILTER_TEXELS = 0.5;");
}

/** Transposes the 2D PCF disc rotation matrix sign in `pbr.frag`. */
export function mutateFlippedRotation(src) {
  const target = "mat2 rot = mat2(cos(ang), sin(ang), -sin(ang), cos(ang));";
  if (!src.includes(target)) throw new Error("rot mat2 not found in pbr.frag");
  return src.replace(target, "mat2 rot = mat2(cos(ang), -sin(ang), sin(ang), cos(ang));");
}

/** Freezes the per-frame TAA shadow rotation jitter at frame `0.0`. */
export function mutateFrozenFrame(src) {
  const target = "mod(u_shadowFrame, 16.0)";
  if (!src.includes(target)) throw new Error("u_shadowFrame mod not found in pbr.frag");
  return src.replace(target, "0.0");
}

/** Shifts tap 0 of `POISSON_12` to simulate a mismatched tap table. */
export function mutateShiftedPoissonTap(src) {
  const target = "vec2( 0.204124,  0.000000)";
  if (!src.includes(target)) throw new Error("POISSON_12 tap 0 not found in pbr.frag");
  return src.replace(target, "vec2( 0.800000,  0.500000)");
}

/** Frozen map of all supported in-memory shadow-filter shader fault injectors. */
export const SHADER_MUTATIONS = Object.freeze({
  nearest: mutateNearest,
  averageDepth: mutateAverageDepth,
  brokenFloor: mutateBrokenFloor,
  flippedRotation: mutateFlippedRotation,
  frozenFrame: mutateFrozenFrame,
  shiftedPoissonTap: mutateShiftedPoissonTap,
});

/** Builds `{ baseline, ...mutations }` shader sources in memory from unmodified `pbr.frag`. */
export function buildParityVariants(
  baseFragSrc,
  mutationNames = Object.keys(SHADER_MUTATIONS),
) {
  const variants = { baseline: baseFragSrc };
  for (const name of mutationNames) {
    const mutator = SHADER_MUTATIONS[name];
    if (typeof mutator !== "function") {
      throw new RangeError(`Unknown shader mutation: ${name}`);
    }
    variants[name] = mutator(baseFragSrc);
  }
  return variants;
}
