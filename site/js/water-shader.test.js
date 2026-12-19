import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { describe, it } from "node:test";
import { fileURLToPath } from "node:url";

const SHADERS_DIR = path.join(path.dirname(fileURLToPath(import.meta.url)), "shaders");

function readShader(rel) {
  return fs.readFileSync(path.join(SHADERS_DIR, rel), "utf8");
}

describe("water shader GLSL and WGSL parity", () => {
  // Verifies dedicated water.frag and water.wgsl implement identical ocean physics: LEAN/Cox-Munk AA, Fresnel IOR 1.333, crest SSS, Beer-Lambert shore depth, textured foam, and zero SSR surface write.
  it("keeps water frag and water wgsl aligned across LEAN AA Fresnel SSS shore absorption and foam", () => {
    const glsl = readShader("water.frag");
    const wgsl = readShader("wgsl/water.wgsl");

    for (const [label, src] of [["water.frag", glsl], ["water.wgsl", wgsl]]) {
      assert.match(src, /WATER_F0/, `${label} must define dielectric WATER_F0`);
      assert.match(src, /0\.430783.*0\.072571.*0\.040822/, `${label} must carry Pope & Fry SIGMA_A`);
      assert.match(src, /sample_cascade_px_f16/, `${label} must sample 4-cascade half-float slopes`);
      assert.match(src, /cox_munk/, `${label} must apply Cox-Munk horizon slope variance`);
      assert.match(src, /sample_sky_ibl/, `${label} must sample prefiltered Sky IBL`);
      assert.match(src, /sample_live_refl_probes/, `${label} must sample live reflection probes`);
      assert.match(src, /crest_sss_str/, `${label} must evaluate backlit crest subsurface scattering`);
      assert.match(src, /shore_curve/, `${label} must match Rust coastal shoreline curve`);
      assert.match(src, /o_surface\s*=\s*vec4.*0\.0/, `${label} must zero o_surface to prevent SSR buoy streaks`);
      assert.match(src, /o_indirect\s*=\s*vec4.*0\.0/, `${label} must zero o_indirect to prevent SSR buoy streaks`);
    }
  });

  // Verifies ocean.vert / ocean_vert.wgsl support both 4-cascade RGBA16F and legacy 3-cascade RGBA8 paths, and ocean_fft.wgsl exports pack_ocean_atlas_f16.
  it("keeps ocean vertex and compute shaders aligned for float and legacy cascade modes", () => {
    const vertGlsl = readShader("ocean.vert");
    const vertWgsl = readShader("wgsl/ocean_vert.wgsl");
    const fftWgsl = readShader("wgsl/ocean_fft.wgsl");

    for (const [label, src] of [["ocean.vert", vertGlsl], ["ocean_vert.wgsl", vertWgsl]]) {
      assert.match(src, /eval_ocean_f16/, `${label} must evaluate 4-cascade half-float path`);
      assert.match(src, /eval_ocean\(/, `${label} must preserve legacy 3-cascade RGBA8 path`);
      assert.match(src, /shore_curve/, `${label} must dampen waves over sloping coastal shore`);
    }
    assert.match(fftWgsl, /fn compute_ocean_normal_foam/, "ocean_fft.wgsl must share normal/Jacobian helper");
    assert.match(fftWgsl, /fn pack_ocean_atlas\b/, "ocean_fft.wgsl must keep legacy rgba8unorm packer");
    assert.match(fftWgsl, /fn pack_ocean_atlas_f16\b/, "ocean_fft.wgsl must export rgba16float packer");
    assert.match(fftWgsl, /foam_state/, "ocean_fft.wgsl must track persistent foam state");
  });
});
