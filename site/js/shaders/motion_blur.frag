#version 300 es
// Shutter-driven per-pixel motion blur (McGuire et al. 2012):
//   mode 0 (u_pass.x < 0.5): base camera-reprojection velocity buffer
//     (rg = screen UV displacement per frame, b = linear eye depth).
//   mode 1 (u_pass.x < 1.5): tile-maximum velocity across each VELOCITY_TILE_SIZE tile.
//   mode 2 (u_pass.x < 2.5): 3x3 neighbourhood dilation of tile-maximum velocity.
//   mode 3 (u_pass.x >= 2.5): soft-depth neighbourhood gather along dominant
//     tile velocity, scaled by shutter_s / frame_dt_s.
precision highp float;

uniform sampler2D u_src0;
uniform sampler2D u_src1;
uniform sampler2D u_src2;
uniform mat4 u_reproject;
uniform vec4 u_cameraDof;     // z: proj_a, w: proj_b
uniform vec4 u_cameraMotion;  // x: shutter_scale, y: max_blur_px, z: frame_index, w: tile_size
uniform vec4 u_pass;          // x: mode (0..3); zw: 1 / target size

out vec4 o_color;

const int GATHER_TAPS = 11;
const float SOFT_Z_EXTENT = 0.35;

float linear_depth(float d) {
  float z_ndc = d * 2.0 - 1.0;
  return max(u_cameraDof.w / (z_ndc + u_cameraDof.z), 0.01);
}

uint pcg(uint v) {
  uint state = v * 747796405u + 2891336453u;
  uint word = ((state >> ((state >> 28u) + 4u)) ^ state) * 277803737u;
  return (word >> 22u) ^ word;
}

float soft_depth_compare(float za, float zb) {
  return clamp(1.0 - (za - zb) / SOFT_Z_EXTENT, 0.0, 1.0);
}

float cone(float dist, float speed) {
  return clamp(1.0 - dist / max(speed, 1e-4), 0.0, 1.0);
}

float cylinder(float dist, float speed) {
  return 1.0 - smoothstep(0.95 * speed, 1.05 * speed, dist);
}

vec2 clamp_vel_px(vec2 vUv, vec2 res, float shutterScale, float maxPx) {
  vec2 vPx = vUv * shutterScale * res;
  float len = length(vPx);
  if (len > maxPx && len > 1e-5) {
    vPx *= maxPx / len;
  }
  return vPx;
}

void main() {
  vec2 uv = gl_FragCoord.xy * u_pass.zw;

  if (u_pass.x < 0.5) {
    // Mode 0: camera-reprojection velocity for static scene geometry.
    float depth = texture(u_src2, uv).r;
    vec4 clip = vec4(uv * 2.0 - 1.0, depth * 2.0 - 1.0, 1.0);
    vec4 prev = u_reproject * clip;
    vec2 prevUv = prev.xy / prev.w * 0.5 + 0.5;
    vec2 vel = uv - prevUv;
    o_color = vec4(vel, linear_depth(depth), 1.0);
    return;
  }

  if (u_pass.x < 1.5) {
    // Mode 1: tile-maximum velocity vector (stride-2 scan across tile).
    ivec2 srcSize = textureSize(u_src0, 0);
    int tile = max(int(u_cameraMotion.w + 0.5), 1);
    ivec2 base = ivec2(gl_FragCoord.xy) * tile;
    vec2 best = vec2(0.0);
    float bestSq = -1.0;
    for (int y = 0; y < 16; y += 4) {
      if (y >= tile) break;
      int py = min(base.y + y, srcSize.y - 1);
      for (int x = 0; x < 16; x += 4) {
        if (x >= tile) break;
        int px = min(base.x + x, srcSize.x - 1);
        vec2 v = texelFetch(u_src0, ivec2(px, py), 0).rg;
        float s = dot(v, v);
        if (s > bestSq) {
          bestSq = s;
          best = v;
        }
      }
    }
    o_color = vec4(best, 0.0, 1.0);
    return;
  }

  if (u_pass.x < 2.5) {
    // Mode 2: 3x3 neighbourhood dilation of tile-maximum velocity.
    ivec2 srcSize = textureSize(u_src0, 0);
    ivec2 tc = ivec2(gl_FragCoord.xy);
    vec2 best = vec2(0.0);
    float bestSq = -1.0;
    for (int j = -1; j <= 1; j++) {
      for (int i = -1; i <= 1; i++) {
        ivec2 p = clamp(tc + ivec2(i, j), ivec2(0), srcSize - ivec2(1));
        vec2 v = texelFetch(u_src0, p, 0).rg;
        float s = dot(v, v);
        if (s > bestSq) {
          bestSq = s;
          best = v;
        }
      }
    }
    o_color = vec4(best, 0.0, 1.0);
    return;
  }

  // Mode 3: McGuire 2012 neighbourhood reconstruction gather.
  vec2 res = vec2(textureSize(u_src0, 0));
  float shutterScale = u_cameraMotion.x;
  float maxPx = u_cameraMotion.y;

  vec3 centerCol = texture(u_src0, uv).rgb;
  vec4 centerV = texture(u_src1, uv);
  vec2 vnPx = clamp_vel_px(texture(u_src2, uv).rg, res, shutterScale, maxPx);
  float vnLen = length(vnPx);
  if (vnLen < 0.5) {
    o_color = vec4(centerCol, 1.0);
    return;
  }

  vec2 vxPx = clamp_vel_px(centerV.rg, res, shutterScale, maxPx);
  float vxLen = max(length(vxPx), 0.5);
  float zx = centerV.b;

  // Deterministic per-pixel tap jitter from pixel coords + frame index.
  uvec2 px = uvec2(gl_FragCoord.xy);
  uint frame = uint(max(u_cameraMotion.z, 0.0) + 0.5);
  uint h = pcg(px.x ^ pcg(px.y ^ pcg(frame + 17u)));
  float jitter = (float(h & 0xFFFFu) / 65535.0 - 0.5) * 0.35;

  float weight = 1.0 / vxLen;
  vec3 sum = centerCol * weight;
  vec2 stepUv = vnPx * u_pass.zw;

  for (int i = 0; i < GATHER_TAPS; i++) {
    if (i == GATHER_TAPS / 2) continue;
    float t = (float(i) + 0.5 + jitter) / float(GATHER_TAPS) - 0.5;
    vec2 sampleUv = clamp(uv + stepUv * t, vec2(0.0), vec2(1.0));
    vec4 sv = texture(u_src1, sampleUv);
    vec2 vyPx = clamp_vel_px(sv.rg, res, shutterScale, maxPx);
    float vyLen = length(vyPx);
    float zy = sv.b;
    float dist = abs(t) * vnLen;

    float f = soft_depth_compare(zx, zy);
    float b = soft_depth_compare(zy, zx);
    float alpha = f * cone(dist, vyLen)
      + b * cone(dist, vxLen)
      + cylinder(dist, vyLen) * cylinder(dist, vxLen) * 2.0;

    vec3 sc = texture(u_src0, sampleUv).rgb;
    sum += sc * alpha;
    weight += alpha;
  }

  o_color = vec4(sum / max(weight, 1e-5), 1.0);
}
