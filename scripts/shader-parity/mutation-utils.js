// Shared helpers for in-memory GLSL fault injectors used by shader-parity tests.

/** Replaces a required literal anchor in GLSL source or throws with a clear diagnostic. */
export function replaceRequired(src, target, replacement, label, shaderLabel = "shader") {
  if (!src.includes(target)) {
    throw new Error(`${label} anchor not found in ${shaderLabel}`);
  }
  return src.replace(target, replacement);
}

/** Builds `{ baseline, ...mutations }` shader sources in memory from unmodified GLSL. */
export function buildShaderVariants(
  baseFragSrc,
  mutationsMap,
  names = Object.keys(mutationsMap),
  kindLabel = "shader",
) {
  const variants = { baseline: baseFragSrc };
  for (const name of names) {
    const fn = mutationsMap[name];
    if (typeof fn !== "function") {
      throw new RangeError(`Unknown ${kindLabel} mutation: ${name}`);
    }
    variants[name] = fn(baseFragSrc);
  }
  return variants;
}
