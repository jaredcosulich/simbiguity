// Shutter-driven per-pixel motion blur (WGSL port of motion_blur.frag).
@group(1) @binding(0) var t_src0: texture_2d<f32>;
@group(1) @binding(1) var t_src1: texture_2d<f32>;
@group(1) @binding(2) var t_src2: texture_2d<f32>;

const GATHER_TAPS: i32 = 11;
const SOFT_Z_EXTENT: f32 = 0.35;

fn linear_depth(d: f32) -> f32 {
  let z_ndc = d * 2.0 - 1.0;
  return max(u.u_cameraDof.w / (z_ndc + u.u_cameraDof.z), 0.01);
}

fn pcg(v: u32) -> u32 {
  let state = v * 747796405u + 2891336453u;
  let word = ((state >> ((state >> 28u) + 4u)) ^ state) * 277803737u;
  return (word >> 22u) ^ word;
}

fn soft_depth_compare(za: f32, zb: f32) -> f32 {
  return clamp(1.0 - (za - zb) / SOFT_Z_EXTENT, 0.0, 1.0);
}

fn cone(dist: f32, speed: f32) -> f32 {
  return clamp(1.0 - dist / max(speed, 1e-4), 0.0, 1.0);
}

fn cylinder(dist: f32, speed: f32) -> f32 {
  return 1.0 - smoothstep(0.95 * speed, 1.05 * speed, dist);
}

fn clamp_vel_px(vUv: vec2<f32>, res: vec2<f32>, shutterScale: f32, maxPx: f32) -> vec2<f32> {
  var vPx = vUv * shutterScale * res;
  let len = length(vPx);
  if (len > maxPx && len > 1e-5) {
    vPx *= maxPx / len;
  }
  return vPx;
}

@fragment
fn fs_main(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
  let uv = pos.xy * u.u_pass.zw;

  if (u.u_pass.x < 0.5) {
    let depth = textureSampleLevel(t_src2, s_nearest_clamp, uv, 0.0).r;
    let clip = vec4<f32>(wgpu_uv_to_ndc(uv), depth * 2.0 - 1.0, 1.0);
    let prev = u.u_reproject * clip;
    let prevUv = ndc_to_wgpu_uv(prev.xy / prev.w);
    let vel = uv - prevUv;
    return vec4<f32>(vel, linear_depth(depth), 1.0);
  }

  if (u.u_pass.x < 1.5) {
    let srcSize = vec2<i32>(textureDimensions(t_src0));
    let tile = max(i32(u.u_cameraMotion.w + 0.5), 1);
    let base = vec2<i32>(pos.xy) * tile;
    var best = vec2<f32>(0.0);
    var bestSq = -1.0;
    for (var y: i32 = 0; y < 16; y += 4) {
      if (y >= tile) { break; }
      let py = min(base.y + y, srcSize.y - 1);
      for (var x: i32 = 0; x < 16; x += 4) {
        if (x >= tile) { break; }
        let px = min(base.x + x, srcSize.x - 1);
        let v = textureLoad(t_src0, vec2<i32>(px, py), 0).rg;
        let s = dot(v, v);
        if (s > bestSq) {
          bestSq = s;
          best = v;
        }
      }
    }
    return vec4<f32>(best, 0.0, 1.0);
  }

  if (u.u_pass.x < 2.5) {
    let srcSize = vec2<i32>(textureDimensions(t_src0));
    let tc = vec2<i32>(pos.xy);
    var best = vec2<f32>(0.0);
    var bestSq = -1.0;
    for (var j: i32 = -1; j <= 1; j++) {
      for (var i: i32 = -1; i <= 1; i++) {
        let p = clamp(tc + vec2<i32>(i, j), vec2<i32>(0), srcSize - vec2<i32>(1));
        let v = textureLoad(t_src0, p, 0).rg;
        let s = dot(v, v);
        if (s > bestSq) {
          bestSq = s;
          best = v;
        }
      }
    }
    return vec4<f32>(best, 0.0, 1.0);
  }

  let res = vec2<f32>(textureDimensions(t_src0));
  let shutterScale = u.u_cameraMotion.x;
  let maxPx = u.u_cameraMotion.y;

  let centerCol = textureSampleLevel(t_src0, s_linear_clamp, uv, 0.0).rgb;
  let centerV = textureSampleLevel(t_src1, s_linear_clamp, uv, 0.0);
  let vnPx = clamp_vel_px(textureSampleLevel(t_src2, s_nearest_clamp, uv, 0.0).rg, res, shutterScale, maxPx);
  let vnLen = length(vnPx);
  if (vnLen < 0.5) {
    return vec4<f32>(centerCol, 1.0);
  }

  let vxPx = clamp_vel_px(centerV.rg, res, shutterScale, maxPx);
  let vxLen = max(length(vxPx), 0.5);
  let zx = centerV.b;

  let fc = gl_frag_coord(pos);
  let px = vec2<u32>(u32(max(fc.x, 0.0)), u32(max(fc.y, 0.0)));
  let frame = u32(max(u.u_cameraMotion.z, 0.0) + 0.5);
  let h = pcg(px.x ^ pcg(px.y ^ pcg(frame + 17u)));
  let jitter = (f32(h & 0xFFFFu) / 65535.0 - 0.5) * 0.35;

  var weight = 1.0 / vxLen;
  var sum = centerCol * weight;
  let stepUv = vnPx * u.u_pass.zw;

  for (var i: i32 = 0; i < GATHER_TAPS; i++) {
    if (i == GATHER_TAPS / 2) { continue; }
    let t = (f32(i) + 0.5 + jitter) / f32(GATHER_TAPS) - 0.5;
    let sampleUv = clamp(uv + stepUv * t, vec2<f32>(0.0), vec2<f32>(1.0));
    let sv = textureSampleLevel(t_src1, s_linear_clamp, sampleUv, 0.0);
    let vyPx = clamp_vel_px(sv.rg, res, shutterScale, maxPx);
    let vyLen = length(vyPx);
    let zy = sv.b;
    let dist = abs(t) * vnLen;

    let f = soft_depth_compare(zx, zy);
    let b = soft_depth_compare(zy, zx);
    let alpha = f * cone(dist, vyLen)
      + b * cone(dist, vxLen)
      + cylinder(dist, vyLen) * cylinder(dist, vxLen) * 2.0;

    let sc = textureSampleLevel(t_src0, s_linear_clamp, sampleUv, 0.0).rgb;
    sum += sc * alpha;
    weight += alpha;
  }

  return vec4<f32>(sum / max(weight, 1e-5), 1.0);
}
