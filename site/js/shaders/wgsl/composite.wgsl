// Tone-map, bloom composite, night vision, lens vignetting/CA, 3D LUT and grain (WGSL port of composite.frag).
@group(1) @binding(0) var t_src0: texture_2d<f32>;
@group(1) @binding(1) var t_src1: texture_2d<f32>;
@group(1) @binding(8) var t_gradingLut: texture_3d<f32>;

const PHOTOPIC: vec3<f32> = vec3<f32>(0.2126, 0.7152, 0.0722);
const SCOTOPIC: vec3<f32> = vec3<f32>(-0.1507, 1.3572, 0.9001);
const NIGHT_GREY: vec3<f32> = vec3<f32>(0.7062, 0.9899, 1.9657);
const V_PRIME_555: f32 = 0.402;
const CONTRAST: f32 = 1.5;
const PIVOT_POW: f32 = 0.34789654;

const AGX_INSET: mat3x3<f32> = mat3x3<f32>(
  vec3<f32>(0.842479062253094, 0.0423282422610123, 0.0423756549057051),
  vec3<f32>(0.0784335999999992, 0.878468636469772, 0.0784336),
  vec3<f32>(0.0792237451477643, 0.0791661274605434, 0.879142973793104),
);
const AGX_OUTSET: mat3x3<f32> = mat3x3<f32>(
  vec3<f32>(1.19687900512017, -0.0528968517574562, -0.0529716355144438),
  vec3<f32>(-0.0980208811401368, 1.15190312990417, -0.0980434501171241),
  vec3<f32>(-0.0990297440797205, -0.0989611768448433, 1.15107367264116),
);

fn mesopic(lp_in: f32, ls_in: f32) -> vec2<f32> {
  let lp = max(lp_in, 0.0);
  let ls = max(ls_in, 0.0);
  var m = 0.5;
  var l = 0.0;
  for (var i: i32 = 0; i < 8; i++) {
    l = (m * lp + (1.0 - m) * ls * V_PRIME_555) / (m + (1.0 - m) * V_PRIME_555);
    m = select(clamp(0.7670 + 0.3334 * log(l) / log(10.0), 0.0, 1.0), 0.0, l <= 0.0);
  }
  return vec2<f32>(m, l);
}

fn perceive(rgb: vec3<f32>) -> vec3<f32> {
  let lp = dot(PHOTOPIC, rgb);
  let mes = mesopic(lp, max(dot(SCOTOPIC, rgb), 0.0));
  let colour = select(vec3<f32>(0.0), max(rgb, vec3<f32>(0.0)) * (mes.y / lp), lp > 0.0);
  return mes.x * colour + (1.0 - mes.x) * NIGHT_GREY * mes.y;
}

fn blur_radius(l: f32, ppd: f32) -> f32 {
  let r = 17.25 * atan(1.4 * log(max(l, 1e-6)) / log(10.0) + 0.35) + 25.72;
  return max(ppd / (2.0 * max(r, 0.5)) - 1.0, 0.0);
}

fn tent(uv: vec2<f32>) -> vec3<f32> {
  let t = 1.0 / vec2<f32>(textureDimensions(t_src1));
  var s = vec3<f32>(0.0);
  for (var j: i32 = -1; j <= 1; j++) {
    for (var i: i32 = -1; i <= 1; i++) {
      let w = select(1.0, 2.0, i == 0) * select(1.0, 2.0, j == 0);
      s += w * textureSampleLevel(t_src1, s_linear_clamp, uv + vec2<f32>(f32(i), f32(j)) * t, 0.0).rgb;
    }
  }
  return s / 16.0;
}

fn filmic_curve(x: vec3<f32>) -> vec3<f32> {
  let xc = pow(max(x, vec3<f32>(0.0)), vec3<f32>(CONTRAST));
  return xc / (xc + PIVOT_POW);
}

fn tonemap(rgb: vec3<f32>) -> vec3<f32> {
  let rowSums = AGX_OUTSET * vec3<f32>(1.0);
  return clamp((AGX_OUTSET * filmic_curve(AGX_INSET * rgb)) / rowSums, vec3<f32>(0.0), vec3<f32>(1.0));
}

fn srgb_encode(c_in: vec3<f32>) -> vec3<f32> {
  let c = clamp(c_in, vec3<f32>(0.0), vec3<f32>(1.0));
  return mix(12.92 * c, 1.055 * pow(c, vec3<f32>(1.0 / 2.4)) - 0.055, step(vec3<f32>(0.0031308), c));
}

fn pcg(v: u32) -> u32 {
  let state = v * 747796405u + 2891336453u;
  let word = ((state >> ((state >> 28u) + 4u)) ^ state) * 277803737u;
  return (word >> 22u) ^ word;
}

fn apply_grain(rgb: vec3<f32>, px: vec2<u32>, frame: u32, strength: f32) -> vec3<f32> {
  let lum = clamp(dot(rgb, PHOTOPIC), 0.0, 1.0);
  let env = clamp(lum / 0.025, 0.0, 1.0) * (1.0 - 0.65 * lum);
  let amp = strength * env;
  let seed = pcg(px.x ^ pcg(px.y ^ pcg(frame + 1u)));
  let h1 = pcg(seed);
  let h2 = pcg(h1);
  let h3 = pcg(h2);
  let h4 = pcg(h3);
  let lumaN = f32(h1 & 0xFFFFu) / 65535.0 + f32(h2 & 0xFFFFu) / 65535.0 - 1.0;
  let cr = f32(h3 & 0xFFFFu) / 32767.5 - 1.0;
  let cg = f32((h3 >> 16u) & 0xFFFFu) / 32767.5 - 1.0;
  let cb = f32(h4 & 0xFFFFu) / 32767.5 - 1.0;
  let n = vec3<f32>(
    0.75 * lumaN + 0.25 * cr,
    0.75 * lumaN + 0.25 * cg,
    0.75 * lumaN + 0.25 * cb,
  );
  return clamp(rgb + amp * n, vec3<f32>(0.0), vec3<f32>(1.0));
}

fn rcas_tone_luma(rgb: vec3<f32>) -> f32 {
  let l = max(dot(max(rgb, vec3<f32>(0.0)), PHOTOPIC), 0.0);
  return l / (1.0 + l);
}

fn rcas_sharpen(uv: vec2<f32>, strength: f32) -> vec3<f32> {
  let t = 1.0 / vec2<f32>(textureDimensions(t_src0));
  let c = textureSampleLevel(t_src0, s_linear_clamp, uv, 0.0).rgb;
  let n = textureSampleLevel(t_src0, s_linear_clamp, clamp(uv + vec2<f32>(0.0, t.y), vec2<f32>(0.0), vec2<f32>(1.0)), 0.0).rgb;
  let s = textureSampleLevel(t_src0, s_linear_clamp, clamp(uv - vec2<f32>(0.0, t.y), vec2<f32>(0.0), vec2<f32>(1.0)), 0.0).rgb;
  let e = textureSampleLevel(t_src0, s_linear_clamp, clamp(uv + vec2<f32>(t.x, 0.0), vec2<f32>(0.0), vec2<f32>(1.0)), 0.0).rgb;
  let w = textureSampleLevel(t_src0, s_linear_clamp, clamp(uv - vec2<f32>(t.x, 0.0), vec2<f32>(0.0), vec2<f32>(1.0)), 0.0).rgb;
  let tc = rcas_tone_luma(c);
  let tn = rcas_tone_luma(n);
  let ts = rcas_tone_luma(s);
  let te = rcas_tone_luma(e);
  let tw = rcas_tone_luma(w);
  let tMin = min(min(min(tn, ts), min(te, tw)), tc);
  let tMax = max(max(max(tn, ts), max(te, tw)), tc);
  let ratio = clamp(min(tMin, 1.0 - tMax) / max(tMax, 1e-4), 0.0, 1.0);
  let weight = -sqrt(ratio) * clamp(strength, 0.0, 1.0) * 0.16;
  let mn = min(min(min(n, s), min(e, w)), c);
  let mx = max(max(max(n, s), max(e, w)), c);
  let sharp = (c + weight * (n + s + e + w)) / max(1.0 + 4.0 * weight, 1e-4);
  return clamp(sharp, mn, mx);
}

fn lens_hash12(p: vec2<f32>) -> f32 {
  var p3 = fract(vec3<f32>(p.x, p.y, p.x) * 0.1031);
  p3 += dot(p3, p3.yzx + 33.33);
  return fract((p3.x + p3.y) * p3.z);
}

fn lens_rain_drops(uv: vec2<f32>, aspect: f32, timeS: f32, strength: f32, slant: f32) -> vec4<f32> {
  // WebGPU pos.y runs top-to-bottom, so flip y to match WebGL's bottom-up UV.
  let p = vec2<f32>((uv.x - 0.5) * aspect, 0.5 - uv.y);
  let edgeBias = smoothstep(0.18, 0.62, length(p));
  var offset = vec2<f32>(0.0);
  var mask = 0.0;
  var rim = 0.0;
  for (var layer: i32 = 0; layer < 2; layer++) {
    let scale = select(10.5, 5.5, layer == 0);
    let speed = select(0.025, 0.045, layer == 0);
    let fl = f32(layer);
    var g = vec2<f32>(p.x + slant * p.y * 0.25, p.y) * scale;
    let colX = floor(g.x);
    let hCol = lens_hash12(vec2<f32>(colX + fl * 19.3, 4.7 + fl * 13.1));
    g.y += timeS * speed * (0.6 + 0.8 * hCol) + hCol * 9.0;
    let cell = floor(g);
    let h = lens_hash12(cell + vec2<f32>(37.1 * fl + 11.3, 17.9));
    let thresh = strength * (0.22 + 0.52 * edgeBias);
    if (h > thresh) { continue; }
    let center = vec2<f32>(
      0.24 + 0.52 * lens_hash12(cell + vec2<f32>(3.1, 29.7)),
      0.24 + 0.52 * lens_hash12(cell + vec2<f32>(41.3, 7.1)),
    );
    let d = fract(g) - center;
    let r = 0.16 + 0.14 * fract(h * 11.7);
    let dist = length(d);
    if (dist < r) {
      let m = smoothstep(r, r * 0.12, dist);
      let rimBand = smoothstep(r * 0.58, r * 0.86, dist) * (1.0 - smoothstep(r * 0.86, r, dist));
      let crescent = max(dot(normalize(d + vec2<f32>(1e-5)), vec2<f32>(-0.45, 0.89)), 0.0);
      offset += (d / r) * m * select(0.012, 0.022, layer == 0);
      mask = max(mask, m * select(0.60, 0.85, layer == 0));
      rim = max(rim, rimBand * (0.18 + 0.82 * crescent));
    }
  }
  return vec4<f32>(offset, mask, rim);
}

@fragment
fn fs_main(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
  var uv = pos.xy * u.u_pass.zw;
  var lensDropMask = 0.0;
  var lensDropRim = 0.0;
  if (u.u_glassRain.x > 0.0 && u.u_pass.y > 0.5) {
    let aspect = u.u_pass.w / max(u.u_pass.z, 1e-6);
    let ld = lens_rain_drops(uv, aspect, u.u_glassRain.y, clamp(u.u_glassRain.x, 0.0, 1.0), u.u_glassRain.z);
    uv = clamp(uv + vec2<f32>(ld.x, -ld.y), vec2<f32>(0.002), vec2<f32>(0.998));
    lensDropMask = ld.z;
    lensDropRim = ld.w;
  }
  var scene = textureSampleLevel(t_src0, s_linear_clamp, uv, 0.0).rgb;
  if (u.u_cameraGrade.w > 0.0) {
    scene = rcas_sharpen(uv, u.u_cameraGrade.w);
  }
  if (lensDropMask > 0.001) {
    let bOff = u.u_pass.zw * (3.0 + 4.0 * lensDropMask);
    let bokeh = (
      textureSampleLevel(t_src0, s_linear_clamp, clamp(uv + vec2<f32>(bOff.x, bOff.y), vec2<f32>(0.002), vec2<f32>(0.998)), 0.0).rgb +
      textureSampleLevel(t_src0, s_linear_clamp, clamp(uv + vec2<f32>(-bOff.x, bOff.y), vec2<f32>(0.002), vec2<f32>(0.998)), 0.0).rgb +
      textureSampleLevel(t_src0, s_linear_clamp, clamp(uv + vec2<f32>(bOff.x, -bOff.y), vec2<f32>(0.002), vec2<f32>(0.998)), 0.0).rgb +
      textureSampleLevel(t_src0, s_linear_clamp, clamp(uv + vec2<f32>(-bOff.x, -bOff.y), vec2<f32>(0.002), vec2<f32>(0.998)), 0.0).rgb
    ) * 0.25;
    scene = mix(scene, bokeh * 1.04, lensDropMask * 0.72) + vec3<f32>(0.018, 0.022, 0.028) * lensDropRim * clamp(u.u_glassRain.x, 0.0, 1.0);
  }
  if (u.u_cameraLens.w > 0.0 && u.u_pass.y > 0.5) {
    let centered = uv - 0.5;
    let r2 = dot(centered, centered);
    let shift = centered * r2 * u.u_cameraLens.w * 4.0;
    let raw = textureSampleLevel(t_src0, s_linear_clamp, uv, 0.0).rgb;
    scene = vec3<f32>(
      scene.r + (textureSampleLevel(t_src0, s_linear_clamp, clamp(uv + shift, vec2<f32>(0.0), vec2<f32>(1.0)), 0.0).r - raw.r),
      scene.g,
      scene.b + (textureSampleLevel(t_src0, s_linear_clamp, clamp(uv - shift, vec2<f32>(0.0), vec2<f32>(1.0)), 0.0).b - raw.b),
    );
  }
  var light = scene * (1.0 - u.u_pass.x) + tent(uv);
  if (u.u_cameraLens.x > 0.0 && u.u_pass.y > 0.5) {
    let off = (uv - 0.5) * u.u_cameraLens.xy;
    let tan2 = dot(off, off);
    let inv = 1.0 / (1.0 + tan2);
    let natural = inv * inv;
    let optical = clamp(1.0 - u.u_cameraLens.z * tan2, 0.0, 1.0);
    light *= natural * optical;
  }
  if (u.u_vision.x > 0.0) {
    var cd = light * u.u_vision.x;
    let r = blur_radius(dot(PHOTOPIC, cd), u.u_vision.y);
    if (r > 0.25) {
      let d = r * u.u_pass.zw;
      let around = textureSampleLevel(t_src0, s_linear_clamp, uv + vec2<f32>(d.x, d.y), 0.0).rgb
        + textureSampleLevel(t_src0, s_linear_clamp, uv + vec2<f32>(-d.x, d.y), 0.0).rgb
        + textureSampleLevel(t_src0, s_linear_clamp, uv + vec2<f32>(d.x, -d.y), 0.0).rgb
        + textureSampleLevel(t_src0, s_linear_clamp, uv + vec2<f32>(-d.x, -d.y), 0.0).rgb;
      cd += (around * 0.25 - scene) * (1.0 - u.u_pass.x) * u.u_vision.x * 0.8;
    }
    light = perceive(cd) / u.u_vision.x;
  }
  var rgb = select(light, srgb_encode(tonemap(light)), u.u_pass.y > 0.5);
  if (u.u_pass.y > 0.5 && u.u_cameraGrade.x > 0.0) {
    let lutCoord = clamp(rgb, vec3<f32>(0.0), vec3<f32>(1.0)) * (31.0 / 32.0) + (0.5 / 32.0);
    let graded = textureSampleLevel(t_gradingLut, s_linear_clamp, lutCoord, 0.0).rgb;
    rgb = mix(rgb, graded, u.u_cameraGrade.x);
  }
  if (u.u_pass.y > 0.5 && u.u_cameraGrade.y > 0.0) {
    let fc = gl_frag_coord(pos);
    rgb = apply_grain(rgb, vec2<u32>(u32(max(fc.x, 0.0)), u32(max(fc.y, 0.0))), u32(max(u.u_cameraGrade.z, 0.0) + 0.5), u.u_cameraGrade.y);
  }
  return vec4<f32>(rgb, 1.0);
}
