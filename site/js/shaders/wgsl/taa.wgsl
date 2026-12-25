// Temporal anti-aliasing & FSR-2-style temporal upscaler (WGSL port of taa.frag).
@group(1) @binding(0) var t_src0: texture_2d<f32>;
@group(1) @binding(1) var t_src1: texture_2d<f32>;
@group(1) @binding(2) var t_src2: texture_2d<f32>;
@group(1) @binding(3) var t_src3: texture_2d<f32>;

const VARIANCE_GAMMA_STILL: f32 = 2.25;
const VARIANCE_GAMMA_MOVING: f32 = 0.75;
const DISOCC_REL_LOW: f32 = 0.06;
const DISOCC_REL_HIGH: f32 = 0.15;
const VELOCITY_FEEDBACK_HALF_PX: f32 = 1.5;
const VELOCITY_FEEDBACK_MAX_BLEND: f32 = 0.85;

fn velocity_feedback_blend(baseBlend: f32, velPx: f32) -> f32 {
  let base = clamp(baseBlend, 0.0, 1.0);
  let v = max(velPx, 0.0);
  let hi = max(base, VELOCITY_FEEDBACK_MAX_BLEND);
  return mix(base, hi, v / (v + VELOCITY_FEEDBACK_HALF_PX));
}

fn rgb_to_ycocg(rgb: vec3<f32>) -> vec3<f32> {
  let y = 0.25 * rgb.r + 0.50 * rgb.g + 0.25 * rgb.b;
  let co = 0.50 * rgb.r - 0.50 * rgb.b;
  let cg = -0.25 * rgb.r + 0.50 * rgb.g - 0.25 * rgb.b;
  return vec3<f32>(y, co, cg);
}

fn ycocg_to_rgb(ycc: vec3<f32>) -> vec3<f32> {
  let tmp = ycc.x - ycc.z;
  return vec3<f32>(tmp + ycc.y, ycc.x + ycc.z, tmp - ycc.y);
}

fn clip_aabb(aabbMin: vec3<f32>, aabbMax: vec3<f32>, history: vec3<f32>) -> vec3<f32> {
  let pClip = 0.5 * (aabbMax + aabbMin);
  let eClip = 0.5 * (aabbMax - aabbMin) + 1e-6;
  let vClip = history - pClip;
  let aUnit = abs(vClip / eClip);
  let maUnit = max(aUnit.x, max(aUnit.y, aUnit.z));
  return select(history, pClip + vClip / maUnit, maUnit > 1.0);
}

fn sample_catmull_rom(uv: vec2<f32>) -> vec3<f32> {
  let texSize = vec2<f32>(textureDimensions(t_src1));
  let invSize = 1.0 / texSize;
  let samplePos = uv * texSize;
  let texPos1 = floor(samplePos - 0.5) + 0.5;
  let f = samplePos - texPos1;

  let w0 = f * (-0.5 + f * (1.0 - 0.5 * f));
  let w1 = 1.0 + f * f * (-2.5 + 1.5 * f);
  let w2 = f * (0.5 + f * (2.0 - 1.5 * f));
  let w3 = f * f * (-0.5 + 0.5 * f);

  let w12 = w1 + w2;
  let offset12 = w2 / max(w12, vec2<f32>(1e-6));

  let p0 = clamp((texPos1 - 1.0) * invSize, 0.5 * invSize, 1.0 - 0.5 * invSize);
  let p3 = clamp((texPos1 + 2.0) * invSize, 0.5 * invSize, 1.0 - 0.5 * invSize);
  let p12 = clamp((texPos1 + offset12) * invSize, 0.5 * invSize, 1.0 - 0.5 * invSize);

  let wt0 = w12.x * w0.y;
  let wt1 = w0.x * w12.y;
  let wt2 = w12.x * w12.y;
  let wt3 = w3.x * w12.y;
  let wt4 = w12.x * w3.y;
  let sumW = max(wt0 + wt1 + wt2 + wt3 + wt4, 1e-6);

  let acc =
    textureSampleLevel(t_src1, s_linear_clamp, vec2<f32>(p12.x, p0.y), 0.0).rgb * wt0 +
    textureSampleLevel(t_src1, s_linear_clamp, vec2<f32>(p0.x, p12.y), 0.0).rgb * wt1 +
    textureSampleLevel(t_src1, s_linear_clamp, vec2<f32>(p12.x, p12.y), 0.0).rgb * wt2 +
    textureSampleLevel(t_src1, s_linear_clamp, vec2<f32>(p3.x, p12.y), 0.0).rgb * wt3 +
    textureSampleLevel(t_src1, s_linear_clamp, vec2<f32>(p12.x, p3.y), 0.0).rgb * wt4;
  return max(acc / sumW, vec3<f32>(0.0));
}

fn linear_depth(d: f32) -> f32 {
  let zNdc = d * 2.0 - 1.0;
  let denom = zNdc + u.u_cameraDof.z;
  return select(max(u.u_cameraDof.w / denom, 0.01), 0.01, abs(denom) < 1e-7);
}

fn disocclusion_factor(zLo: f32, zHi: f32, z00: f32, z10: f32, z01: f32, z11: f32) -> f32 {
  if (z00 <= 0.0 && z10 <= 0.0 && z01 <= 0.0 && z11 <= 0.0) { return 1.0; }
  var minRel = 1e9;
  if (z00 > 0.0) { let r = clamp(z00, zLo, zHi); minRel = min(minRel, abs(r - z00) / max(max(r, z00), 0.1)); }
  if (z10 > 0.0) { let r = clamp(z10, zLo, zHi); minRel = min(minRel, abs(r - z10) / max(max(r, z10), 0.1)); }
  if (z01 > 0.0) { let r = clamp(z01, zLo, zHi); minRel = min(minRel, abs(r - z01) / max(max(r, z01), 0.1)); }
  if (z11 > 0.0) { let r = clamp(z11, zLo, zHi); minRel = min(minRel, abs(r - z11) / max(max(r, z11), 0.1)); }
  if (minRel > 1e8) { return 1.0; }
  return smoothstep(DISOCC_REL_LOW, DISOCC_REL_HIGH, minRel);
}

@fragment
fn fs_main(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
  let uv = pos.xy * u.u_pass.zw;
  let renderSizeU = textureDimensions(t_src0);
  let renderSizeI = vec2<i32>(renderSizeU);
  let renderSize = vec2<f32>(renderSizeU);
  let invRender = 1.0 / renderSize;
  let renderMax = renderSizeI - vec2<i32>(1);
  let scaleVec = renderSize * u.u_pass.zw;
  let scale = min(scaleVec.x, scaleVec.y);
  let upscaling = scale < 0.999;

  // WebGPU top-down UV flips Y relative to OpenGL clip/UV space.
  let jitterPx = vec2<f32>(u.u_cameraDof.x, -u.u_cameraDof.y);
  let pJit = select(uv * renderSize, uv * renderSize + jitterPx, upscaling);
  let baseTexel = clamp(vec2<i32>(floor(pJit)), vec2<i32>(0), renderMax);

  var m1 = vec3<f32>(0.0);
  var m2 = vec3<f32>(0.0);
  var nbMin = vec3<f32>(1e9);
  var nbMax = vec3<f32>(-1e9);
  var minDepth = 1e9;
  var maxDepth = 0.0;
  var closestTexel = baseTexel;
  var reconSum = vec3<f32>(0.0);
  var reconW = 0.0;
  var minR2 = 1e9;

  for (var j: i32 = -1; j <= 1; j++) {
    for (var i: i32 = -1; i <= 1; i++) {
      let tc = clamp(baseTexel + vec2<i32>(i, j), vec2<i32>(0), renderMax);
      let c = textureLoad(t_src0, tc, 0).rgb;
      let ycc = rgb_to_ycocg(c);
      m1 += ycc;
      m2 += ycc * ycc;
      nbMin = min(nbMin, ycc);
      nbMax = max(nbMax, ycc);

      let tapUv = (vec2<f32>(tc) + 0.5) * invRender;
      let d = textureSampleLevel(t_src2, s_nearest_clamp, tapUv, 0.0).r;
      if (d < minDepth) {
        minDepth = d;
        closestTexel = tc;
      }
      maxDepth = max(maxDepth, d);

      if (upscaling) {
        let delta = (vec2<f32>(tc) + 0.5) - pJit;
        let r2 = dot(delta, delta);
        minR2 = min(minR2, r2);
        if (r2 < 1.0) {
          let w = (1.0 - r2) * (1.0 - r2);
          reconSum += c * w;
          reconW += w;
        }
      }
    }
  }

  m1 *= (1.0 / 9.0);
  m2 *= (1.0 / 9.0);
  let current = select(
    textureLoad(t_src0, baseTexel, 0).rgb,
    reconSum / max(reconW, 1e-6),
    upscaling && reconW > 1e-6,
  );
  let centerDepth = textureSampleLevel(t_src2, s_nearest_clamp, (vec2<f32>(baseTexel) + 0.5) * invRender, 0.0).r;

  // Closest-depth 3×3 motion-vector dilation.
  let dilatedUv = (vec2<f32>(closestTexel) + 0.5) * invRender;
  let camPrev = u.u_reproject * vec4<f32>(wgpu_uv_to_ndc(dilatedUv), minDepth * 2.0 - 1.0, 1.0);
  let camPrevUv = ndc_to_wgpu_uv(camPrev.xy / camPrev.w);
  let camVel = dilatedUv - camPrevUv;
  var vel = camVel;
  var isMovingNode = false;
  if (u.u_pass.y > 0.5) {
    vel = textureSampleLevel(t_src3, s_linear_clamp, dilatedUv, 0.0).rg;
    let dv = vel - camVel;
    isMovingNode = dot(dv, dv) > 1e-8;
  }
  let prevUv = uv - vel;

  let offscreen = prevUv.x < 0.0 || prevUv.y < 0.0 || prevUv.x > 1.0 || prevUv.y > 1.0;
  let hasDepthProj = abs(u.u_cameraDof.w) > 1e-6;
  let currZ = select(1.0, linear_depth(centerDepth), hasDepthProj);
  let velPx = length(vel / u.u_pass.zw);

  var disocc = 0.0;
  if (offscreen) {
    disocc = 1.0;
  } else if (hasDepthProj) {
    var expectedPrevZ = currZ;
    if (!isMovingNode) {
      let selfPrev = u.u_reproject * vec4<f32>(wgpu_uv_to_ndc(uv), centerDepth * 2.0 - 1.0, 1.0);
      expectedPrevZ = linear_depth(selfPrev.z / selfPrev.w * 0.5 + 0.5);
    }
    var zLo = expectedPrevZ;
    var zHi = expectedPrevZ;
    if (!isMovingNode && velPx < 0.25) {
      let zNear = linear_depth(minDepth);
      let zFar = linear_depth(maxDepth);
      zLo = min(expectedPrevZ, min(zNear, zFar));
      zHi = max(expectedPrevZ, max(zNear, zFar));
    }
    let histSizeU = textureDimensions(t_src1);
    let histSize = vec2<i32>(histSizeU);
    let hMax = histSize - vec2<i32>(1);
    let h0 = vec2<i32>(floor(prevUv * vec2<f32>(histSizeU) - 0.5));
    let z00 = textureLoad(t_src1, clamp(h0, vec2<i32>(0), hMax), 0).a;
    let z10 = textureLoad(t_src1, clamp(h0 + vec2<i32>(1, 0), vec2<i32>(0), hMax), 0).a;
    let z01 = textureLoad(t_src1, clamp(h0 + vec2<i32>(0, 1), vec2<i32>(0), hMax), 0).a;
    let z11 = textureLoad(t_src1, clamp(h0 + vec2<i32>(1, 1), vec2<i32>(0), hMax), 0).a;
    disocc = disocclusion_factor(zLo, zHi, z00, z10, z01, z11);
  }

  let historyRaw = sample_catmull_rom(prevUv);

  let motionT = max(clamp(velPx / 2.0, 0.0, 1.0), disocc);
  let gamma = mix(VARIANCE_GAMMA_STILL, VARIANCE_GAMMA_MOVING, motionT);
  let sigma = sqrt(max(m2 - m1 * m1, vec3<f32>(0.0)));
  let aabbMin = max(nbMin, m1 - gamma * sigma);
  let aabbMax = min(nbMax, m1 + gamma * sigma);
  let history = max(ycocg_to_rgb(clip_aabb(aabbMin, aabbMax, rgb_to_ycocg(historyRaw))), vec3<f32>(0.0));

  var blend = velocity_feedback_blend(u.u_pass.x, velPx);
  if (disocc > 0.0) { blend = max(blend, disocc); }
  if (offscreen) { blend = 1.0; }
  if (upscaling && blend < 0.99 && disocc < 0.5) {
    let distDispSq = minR2 / max(scale * scale, 1e-6);
    let prox = exp(-2.5 * distDispSq);
    let proxStill = 0.05 + 1.45 * prox;
    let proxWeight = mix(proxStill, max(proxStill, 1.0), motionT);
    blend = clamp(blend * proxWeight, 0.0, 1.0);
  }

  let lH = dot(max(history, vec3<f32>(0.0)), vec3<f32>(0.2126, 0.7152, 0.0722));
  let lC = dot(max(current, vec3<f32>(0.0)), vec3<f32>(0.2126, 0.7152, 0.0722));
  let lDiff = abs(lC - lH) / max(max(lH, lC), 0.02);
  let lumaFloor = mix(0.25, 1.0, motionT);
  let effBlend = select(blend, blend * mix(1.0, lumaFloor, lDiff * lDiff), blend < 0.99);
  let wH = (1.0 - effBlend) / (1.0 + lH);
  let wC = effBlend / (1.0 + lC);
  let resolved = (history * wH + current * wC) / max(wH + wC, 1e-6);
  return vec4<f32>(resolved, currZ);
}
