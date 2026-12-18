// Ground-truth ambient occlusion pass (WGSL port of gtao.frag).
@group(1) @binding(2) var t_src2: texture_2d<f32>;

const PI: f32 = 3.14159265358979;
const SLICES: i32 = 3;
const STEPS: i32 = 6;

fn world_at(uv: vec2<f32>) -> vec3<f32> {
  let depth = textureSampleLevel(t_src2, s_nearest_clamp, uv, 0.0).r;
  let w = u.u_invViewProj * vec4<f32>(wgpu_uv_to_ndc(uv), depth * 2.0 - 1.0, 1.0);
  return w.xyz / w.w;
}

fn normal_at(uv: vec2<f32>, p: vec3<f32>) -> vec3<f32> {
  let px = u.u_pass.zw;
  let r = world_at(uv + vec2<f32>(px.x, 0.0)) - p;
  let l = p - world_at(uv - vec2<f32>(px.x, 0.0));
  let up_d = world_at(uv - vec2<f32>(0.0, px.y)) - p;
  let dn_d = p - world_at(uv + vec2<f32>(0.0, px.y));
  let n = normalize(cross(
    select(l, r, dot(r, r) < dot(l, l)),
    select(dn_d, up_d, dot(up_d, up_d) < dot(dn_d, dn_d)),
  ));
  return select(n, -n, dot(n, u.u_eye.xyz - p) < 0.0);
}

fn gtao_slice_vis(h1_in: f32, h2_in: f32, n: f32) -> f32 {
  let h1 = n + max(h1_in - n, -0.5 * PI);
  let h2 = n + min(h2_in - n, 0.5 * PI);
  let cn = cos(n);
  let sn = sin(n);
  return 0.25 * (-cos(2.0 * h1 - n) + cn + 2.0 * h1 * sn)
       + 0.25 * (-cos(2.0 * h2 - n) + cn + 2.0 * h2 * sn);
}

@fragment
fn fs_main(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
  let uv = pos.xy * u.u_pass.zw;
  let depth = textureSampleLevel(t_src2, s_nearest_clamp, uv, 0.0).r;
  let radius = u.u_gi.y;
  if (depth >= 1.0 || radius <= 0.0) {
    return vec4<f32>(1.0, 0.0, 0.0, 0.0);
  }
  let p = world_at(uv);
  let n = normal_at(uv, p);
  let v = normalize(u.u_eye.xyz - p);

  let c = u.u_viewProj * vec4<f32>(p, 1.0);
  let ndc = c.xyz / c.w;
  let wx = u.u_invViewProj * vec4<f32>(ndc.xy + vec2<f32>(2.0 * u.u_pass.z, 0.0), ndc.z, 1.0);
  let wy = u.u_invViewProj * vec4<f32>(ndc.xy + vec2<f32>(0.0, 2.0 * u.u_pass.w), ndc.z, 1.0);
  let right = normalize(wx.xyz / wx.w - p);
  let up = normalize(wy.xyz / wy.w - p);
  let cr = u.u_viewProj * vec4<f32>(p + right * radius, 1.0);
  let pixels = min(length((cr.xy / cr.w - ndc.xy) * 0.5 / u.u_pass.zw), 96.0);
  if (pixels < 1.0) {
    return vec4<f32>(1.0, n.x, n.y, n.z);
  }

  let fc = gl_frag_coord(pos);
  let noise = fract(52.9829189 * fract(dot(fc, vec2<f32>(0.06711056, 0.00583715))));
  var visible = 0.0;
  var bent = vec3<f32>(0.0);
  for (var s: i32 = 0; s < SLICES; s++) {
    let phi = (f32(s) + noise) * PI / f32(SLICES);
    let dir = vec2<f32>(cos(phi), sin(phi));
    let across = dir.x * right + dir.y * up;
    let side = normalize(across - v * dot(across, v));
    let axis = cross(side, v);
    let np = n - axis * dot(n, axis);
    let nlen = length(np);
    let nangle = select(0.0, sign(dot(np, side)) * acos(clamp(dot(np / nlen, v), -1.0, 1.0)), nlen > 1e-5);
    var cos1 = -1.0;
    var cos2 = -1.0;
    for (var j: i32 = 0; j < STEPS; j++) {
      let t = (f32(j) + fract(noise + 0.618034 * f32(j)) + 0.25) / f32(STEPS);
      // +dir.y moves toward screen +up (-Y in WebGPU render-target UV).
      let o = vec2<f32>(dir.x, -dir.y) * t * pixels * u.u_pass.zw;
      for (var k: i32 = 0; k < 2; k++) {
        let off = select(-o, o, k == 0);
        let h = world_at(uv + off) - p;
        let dl = length(h);
        if (dl < 1e-5) { continue; }
        let fade = clamp(dl / radius * 2.0 - 1.0, 0.0, 1.0);
        let ch = mix(dot(h / dl, v), -1.0, fade * fade);
        if (k == 0) { cos2 = max(cos2, ch); } else { cos1 = max(cos1, ch); }
      }
    }
    let h1 = -acos(clamp(cos1, -1.0, 1.0));
    let h2 = acos(clamp(cos2, -1.0, 1.0));
    visible += nlen * gtao_slice_vis(h1, h2, nangle);
    let ch1 = nangle + max(h1 - nangle, -0.5 * PI);
    let ch2 = nangle + min(h2 - nangle, 0.5 * PI);
    let bAngle = 0.5 * (ch1 + ch2);
    bent += nlen * (sin(bAngle) * side + cos(bAngle) * v);
  }
  let ao = clamp(visible / f32(SLICES), 0.0, 1.0);
  let bn = select(n, normalize(bent), dot(bent, bent) > 1e-8);
  return vec4<f32>(ao, bn.x, bn.y, bn.z);
}
