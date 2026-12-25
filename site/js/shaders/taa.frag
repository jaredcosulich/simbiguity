#version 300 es
// Temporal anti-aliasing & FSR-2-style temporal upscaler: exact GPU port of
// crates/simbiguity-render/src/taa.rs (`resolve_frame`).
//
//   1. Jitter-aware compact quartic reconstruction + proximity confidence when
//      rendering at 50–77% internal resolution into a native-resolution history.
//   2. 3×3 closest-depth motion-vector dilation (prevents silhouette ghosts).
//   3. 5-tap bicubic Catmull-Rom history lookup (keeps panning crisp).
//   4. Perceptual YCoCg variance clipping (m1 ± γ·σ intersected with 3×3 bounds).
//   5. Linear-depth disocclusion rejection using last frame's depth stored in
//      u_src1.a (instant history reset on newly uncovered background).
//   6. Karis (2014) luminance-weighted temporal accumulation.
precision highp float;

uniform sampler2D u_src0;   // this frame's (jittered) scene light (render size)
uniform sampler2D u_src1;   // last frame's resolved image (.rgb) + linear depth (.a) (display size)
uniform sampler2D u_src2;   // this frame's hardware depth (render size)
uniform sampler2D u_src3;   // optional shared velocity buffer (u_pass.y > 0.5)
uniform mat4 u_reproject;   // this frame's unjittered clip → last frame's unjittered clip
uniform vec4 u_cameraDof;   // xy: Halton jitter (render px); z: proj_a; w: proj_b
uniform vec4 u_pass;        // x: blend; y: 1 = read u_src3 velocity; zw: 1 / display size

out vec4 o_color;

const float VARIANCE_GAMMA_STILL = 2.25;
const float VARIANCE_GAMMA_MOVING = 0.75;
const float DISOCC_REL_LOW = 0.06;
const float DISOCC_REL_HIGH = 0.15;
const float VELOCITY_FEEDBACK_HALF_PX = 1.5;
const float VELOCITY_FEEDBACK_MAX_BLEND = 0.85;

float velocity_feedback_blend(float baseBlend, float velPx) {
  float base = clamp(baseBlend, 0.0, 1.0);
  float v = max(velPx, 0.0);
  float hi = max(base, VELOCITY_FEEDBACK_MAX_BLEND);
  return mix(base, hi, v / (v + VELOCITY_FEEDBACK_HALF_PX));
}

vec3 rgb_to_ycocg(vec3 rgb) {
  float y = 0.25 * rgb.r + 0.50 * rgb.g + 0.25 * rgb.b;
  float co = 0.50 * rgb.r - 0.50 * rgb.b;
  float cg = -0.25 * rgb.r + 0.50 * rgb.g - 0.25 * rgb.b;
  return vec3(y, co, cg);
}

vec3 ycocg_to_rgb(vec3 ycc) {
  float tmp = ycc.x - ycc.z;
  return vec3(tmp + ycc.y, ycc.x + ycc.z, tmp - ycc.y);
}

vec3 clip_aabb(vec3 aabbMin, vec3 aabbMax, vec3 history) {
  vec3 pClip = 0.5 * (aabbMax + aabbMin);
  vec3 eClip = 0.5 * (aabbMax - aabbMin) + 1e-6;
  vec3 vClip = history - pClip;
  vec3 aUnit = abs(vClip / eClip);
  float maUnit = max(aUnit.x, max(aUnit.y, aUnit.z));
  return maUnit > 1.0 ? pClip + vClip / maUnit : history;
}

vec3 sample_catmull_rom(sampler2D tex, vec2 uv) {
  vec2 texSize = vec2(textureSize(tex, 0));
  vec2 invSize = 1.0 / texSize;
  vec2 samplePos = uv * texSize;
  vec2 texPos1 = floor(samplePos - 0.5) + 0.5;
  vec2 f = samplePos - texPos1;

  vec2 w0 = f * (-0.5 + f * (1.0 - 0.5 * f));
  vec2 w1 = 1.0 + f * f * (-2.5 + 1.5 * f);
  vec2 w2 = f * (0.5 + f * (2.0 - 1.5 * f));
  vec2 w3 = f * f * (-0.5 + 0.5 * f);

  vec2 w12 = w1 + w2;
  vec2 offset12 = w2 / max(w12, vec2(1e-6));

  vec2 p0 = clamp((texPos1 - 1.0) * invSize, 0.5 * invSize, 1.0 - 0.5 * invSize);
  vec2 p3 = clamp((texPos1 + 2.0) * invSize, 0.5 * invSize, 1.0 - 0.5 * invSize);
  vec2 p12 = clamp((texPos1 + offset12) * invSize, 0.5 * invSize, 1.0 - 0.5 * invSize);

  float wt0 = w12.x * w0.y;
  float wt1 = w0.x * w12.y;
  float wt2 = w12.x * w12.y;
  float wt3 = w3.x * w12.y;
  float wt4 = w12.x * w3.y;
  float sumW = max(wt0 + wt1 + wt2 + wt3 + wt4, 1e-6);

  vec3 acc =
    texture(tex, vec2(p12.x, p0.y)).rgb * wt0 +
    texture(tex, vec2(p0.x, p12.y)).rgb * wt1 +
    texture(tex, vec2(p12.x, p12.y)).rgb * wt2 +
    texture(tex, vec2(p3.x, p12.y)).rgb * wt3 +
    texture(tex, vec2(p12.x, p3.y)).rgb * wt4;
  return max(acc / sumW, vec3(0.0));
}

float linear_depth(float d) {
  float zNdc = d * 2.0 - 1.0;
  float denom = zNdc + u_cameraDof.z;
  return abs(denom) < 1e-7 ? 0.01 : max(u_cameraDof.w / denom, 0.01);
}

float disocclusion_factor(float zLo, float zHi, float z00, float z10, float z01, float z11) {
  if (z00 <= 0.0 && z10 <= 0.0 && z01 <= 0.0 && z11 <= 0.0) return 1.0;
  float minRel = 1e9;
  if (z00 > 0.0) { float r = clamp(z00, zLo, zHi); minRel = min(minRel, abs(r - z00) / max(max(r, z00), 0.1)); }
  if (z10 > 0.0) { float r = clamp(z10, zLo, zHi); minRel = min(minRel, abs(r - z10) / max(max(r, z10), 0.1)); }
  if (z01 > 0.0) { float r = clamp(z01, zLo, zHi); minRel = min(minRel, abs(r - z01) / max(max(r, z01), 0.1)); }
  if (z11 > 0.0) { float r = clamp(z11, zLo, zHi); minRel = min(minRel, abs(r - z11) / max(max(r, z11), 0.1)); }
  if (minRel > 1e8) return 1.0;
  return smoothstep(DISOCC_REL_LOW, DISOCC_REL_HIGH, minRel);
}

void main() {
  vec2 uv = gl_FragCoord.xy * u_pass.zw;
  ivec2 renderSizeI = textureSize(u_src0, 0);
  vec2 renderSize = vec2(renderSizeI);
  vec2 invRender = 1.0 / renderSize;
  ivec2 renderMax = renderSizeI - ivec2(1);
  vec2 scaleVec = renderSize * u_pass.zw;
  float scale = min(scaleVec.x, scaleVec.y);
  bool upscaling = scale < 0.999;

  vec2 pJit = upscaling ? (uv * renderSize + u_cameraDof.xy) : (uv * renderSize);
  ivec2 baseTexel = clamp(ivec2(floor(pJit)), ivec2(0), renderMax);

  vec3 m1 = vec3(0.0);
  vec3 m2 = vec3(0.0);
  vec3 nbMin = vec3(1e9);
  vec3 nbMax = vec3(-1e9);
  float minDepth = 1e9;
  float maxDepth = 0.0;
  ivec2 closestTexel = baseTexel;
  vec3 reconSum = vec3(0.0);
  float reconW = 0.0;
  float minR2 = 1e9;

  for (int j = -1; j <= 1; j++) {
    for (int i = -1; i <= 1; i++) {
      ivec2 tc = clamp(baseTexel + ivec2(i, j), ivec2(0), renderMax);
      vec3 c = texelFetch(u_src0, tc, 0).rgb;
      vec3 ycc = rgb_to_ycocg(c);
      m1 += ycc;
      m2 += ycc * ycc;
      nbMin = min(nbMin, ycc);
      nbMax = max(nbMax, ycc);

      vec2 tapUv = (vec2(tc) + 0.5) * invRender;
      float d = texture(u_src2, tapUv).r;
      if (d < minDepth) {
        minDepth = d;
        closestTexel = tc;
      }
      maxDepth = max(maxDepth, d);

      if (upscaling) {
        vec2 delta = (vec2(tc) + 0.5) - pJit;
        float r2 = dot(delta, delta);
        minR2 = min(minR2, r2);
        if (r2 < 1.0) {
          float w = (1.0 - r2) * (1.0 - r2);
          reconSum += c * w;
          reconW += w;
        }
      }
    }
  }

  m1 *= (1.0 / 9.0);
  m2 *= (1.0 / 9.0);
  vec3 current = (upscaling && reconW > 1e-6)
    ? (reconSum / reconW)
    : texelFetch(u_src0, baseTexel, 0).rgb;
  float centerDepth = texture(u_src2, (vec2(baseTexel) + 0.5) * invRender).r;

  // Closest-depth 3×3 motion-vector dilation.
  vec2 dilatedUv = (vec2(closestTexel) + 0.5) * invRender;
  vec4 camPrev = u_reproject * vec4(dilatedUv * 2.0 - 1.0, minDepth * 2.0 - 1.0, 1.0);
  vec2 camPrevUv = camPrev.xy / camPrev.w * 0.5 + 0.5;
  vec2 camVel = dilatedUv - camPrevUv;
  vec2 vel = camVel;
  bool isMovingNode = false;
  if (u_pass.y > 0.5) {
    vel = texture(u_src3, dilatedUv).rg;
    vec2 dv = vel - camVel;
    isMovingNode = dot(dv, dv) > 1e-8;
  }
  vec2 prevUv = uv - vel;

  bool offscreen = any(lessThan(prevUv, vec2(0.0))) || any(greaterThan(prevUv, vec2(1.0)));
  bool hasDepthProj = abs(u_cameraDof.w) > 1e-6;
  float currZ = hasDepthProj ? linear_depth(centerDepth) : 1.0;
  float velPx = length(vel / u_pass.zw);

  float disocc = 0.0;
  if (offscreen) {
    disocc = 1.0;
  } else if (hasDepthProj) {
    float expectedPrevZ = currZ;
    if (!isMovingNode) {
      vec4 selfPrev = u_reproject * vec4(uv * 2.0 - 1.0, centerDepth * 2.0 - 1.0, 1.0);
      expectedPrevZ = linear_depth(selfPrev.z / selfPrev.w * 0.5 + 0.5);
    }
    float zLo = expectedPrevZ;
    float zHi = expectedPrevZ;
    if (!isMovingNode && velPx < 0.25) {
      float zNear = linear_depth(minDepth);
      float zFar = linear_depth(maxDepth);
      zLo = min(expectedPrevZ, min(zNear, zFar));
      zHi = max(expectedPrevZ, max(zNear, zFar));
    }
    ivec2 histSize = textureSize(u_src1, 0);
    ivec2 hMax = histSize - ivec2(1);
    ivec2 h0 = ivec2(floor(prevUv * vec2(histSize) - 0.5));
    float z00 = texelFetch(u_src1, clamp(h0, ivec2(0), hMax), 0).a;
    float z10 = texelFetch(u_src1, clamp(h0 + ivec2(1, 0), ivec2(0), hMax), 0).a;
    float z01 = texelFetch(u_src1, clamp(h0 + ivec2(0, 1), ivec2(0), hMax), 0).a;
    float z11 = texelFetch(u_src1, clamp(h0 + ivec2(1, 1), ivec2(0), hMax), 0).a;
    disocc = disocclusion_factor(zLo, zHi, z00, z10, z01, z11);
  }

  vec3 historyRaw = sample_catmull_rom(u_src1, prevUv);

  float motionT = max(clamp(velPx / 2.0, 0.0, 1.0), disocc);
  float gamma = mix(VARIANCE_GAMMA_STILL, VARIANCE_GAMMA_MOVING, motionT);
  vec3 sigma = sqrt(max(m2 - m1 * m1, vec3(0.0)));
  vec3 aabbMin = max(nbMin, m1 - gamma * sigma);
  vec3 aabbMax = min(nbMax, m1 + gamma * sigma);
  vec3 history = max(ycocg_to_rgb(clip_aabb(aabbMin, aabbMax, rgb_to_ycocg(historyRaw))), vec3(0.0));

  float blend = velocity_feedback_blend(u_pass.x, velPx);
  if (disocc > 0.0) blend = max(blend, disocc);
  if (offscreen) blend = 1.0;
  if (upscaling && blend < 0.99 && disocc < 0.5) {
    float distDispSq = minR2 / max(scale * scale, 1e-6);
    float prox = exp(-2.5 * distDispSq);
    float proxStill = 0.05 + 1.45 * prox;
    float proxWeight = mix(proxStill, max(proxStill, 1.0), motionT);
    blend = clamp(blend * proxWeight, 0.0, 1.0);
  }

  // Karis (2014) luminance-weighted blend with motion-relaxed contrast anti-flicker.
  float lH = dot(max(history, vec3(0.0)), vec3(0.2126, 0.7152, 0.0722));
  float lC = dot(max(current, vec3(0.0)), vec3(0.2126, 0.7152, 0.0722));
  float lDiff = abs(lC - lH) / max(max(lH, lC), 0.02);
  float lumaFloor = mix(0.25, 1.0, motionT);
  float effBlend = blend < 0.99 ? blend * mix(1.0, lumaFloor, lDiff * lDiff) : blend;
  float wH = (1.0 - effBlend) / (1.0 + lH);
  float wC = effBlend / (1.0 + lC);
  vec3 resolved = (history * wH + current * wC) / max(wH + wC, 1e-6);
  o_color = vec4(resolved, currZ);
}
