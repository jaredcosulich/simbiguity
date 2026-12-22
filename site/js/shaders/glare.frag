#version 300 es
// Quarter-resolution lens glare pass: redistributes `u_cameraGlare.w` of the
// bloom budget from the soft halo (U1 on unit 0) into internal coating ghosts
// (D2 on unit 1) and aperture-blade Fraunhofer diffraction starbursts (D3 on
// unit 3). Mirrors crates/simbiguity-render/src/lens_glare.rs line for line.
precision highp float;

uniform sampler2D u_src0;     // U1: dual-filter bloom halo (half-res)
uniform sampler2D u_src1;     // D2: quarter-res bloom (ghosts)
uniform sampler2D u_src3;     // D3: eighth-res bloom (starburst)
uniform vec4 u_pass;          // zw: 1 / GLARE_TARGET size (quarter-res)
uniform vec4 u_cameraGlare;   // x: blades, y: rotation_rad, z: spike_len_px, w: glare_share

out vec4 o_color;

const float TAU = 6.28318530718;
const int MAX_RAYS = 21;
const int FIXED_TAPS = 6;     // 1 halo + 4 ghosts + 1 starburst core
const int MAX_TAPS = 48;
const float STARBURST_WEIGHT = 0.75;
const float GHOST_WEIGHT = 0.25;

void main() {
  vec2 uv = gl_FragCoord.xy * u_pass.zw;
  vec3 halo = texture(u_src0, uv).rgb;
  int blades = int(u_cameraGlare.x + 0.5);
  float share = clamp(u_cameraGlare.w, 0.0, 1.0);
  if (blades <= 0 || share <= 0.0) {
    o_color = vec4(halo, 1.0);
    return;
  }

  int rawSpikes = (blades - (blades / 2) * 2 == 0) ? blades : (blades * 2);
  int rays = min(rawSpikes, MAX_RAYS);
  int steps = clamp((MAX_TAPS - FIXED_TAPS) / max(rays, 1), 1, 6);

  float spikeLenPx = max(u_cameraGlare.z, 0.0);
  float wCenter = 0.12 + 0.78 * (1.0 - clamp(spikeLenPx / 40.0, 0.0, 1.0));
  float stepQuarterPx = (spikeLenPx * 0.65) / float(steps);

  vec3 center = texture(u_src3, uv).rgb;
  vec3 spikeAcc = vec3(0.0);
  float spikeWSum = 0.0;
  for (int k = 0; k < MAX_RAYS; k++) {
    if (k >= rays) break;
    float angle = u_cameraGlare.y + float(k) * (TAU / float(rays));
    vec2 dir = vec2(cos(angle), sin(angle));
    for (int m = 1; m <= 6; m++) {
      if (m > steps) break;
      float t = float(m) / float(steps);
      float w = 1.0 / (1.0 + 4.0 * t * t);
      vec2 suv = clamp(uv + dir * (stepQuarterPx * float(m)) * u_pass.zw, vec2(0.0), vec2(1.0));
      spikeAcc += texture(u_src3, suv).rgb * w;
      spikeWSum += w;
    }
  }
  vec3 star = wCenter * center + (1.0 - wCenter) * (spikeAcc / max(spikeWSum, 1e-6));

  const float GHOST_SCALES[4] = float[4](1.0, 0.5, 0.25, -0.5);
  const float GHOST_WEIGHTS[4] = float[4](0.35, 0.30, 0.20, 0.15);
  const vec3 GHOST_TINTS[4] = vec3[4](
    vec3(0.82, 1.08, 1.10),
    vec3(1.12, 0.96, 0.92),
    vec3(0.88, 1.14, 0.98),
    vec3(1.02, 0.90, 1.08)
  );
  vec3 ghostAcc = vec3(0.0);
  for (int i = 0; i < 4; i++) {
    float s = GHOST_SCALES[i];
    vec2 guv = vec2(0.5) + s * (vec2(0.5) - uv);
    vec3 g = texture(u_src1, clamp(guv, vec2(0.0), vec2(1.0))).rgb;
    ghostAcc += GHOST_WEIGHTS[i] * (s * s) * GHOST_TINTS[i] * g;
  }

  vec3 glareCol = STARBURST_WEIGHT * star + GHOST_WEIGHT * ghostAcc;
  o_color = vec4(mix(halo, glareCol, share), 1.0);
}
