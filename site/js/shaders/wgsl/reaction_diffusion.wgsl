// reaction_diffusion.wgsl — Two-species Turing reaction-diffusion compute
// shaders matching `crates/simbiguity-morphogenesis/src/{models,stepper}.rs`.
//
// Supports all three canonical models on double-buffered `rgba32float` storage
// textures (`r = u`, `g = v`):
//   model_kind == 0 : Gray-Scott      (u = substrate, v = activator)
//   model_kind == 1 : Schnakenberg    (u = activator, v = substrate)
//   model_kind == 2 : Gierer-Meinhardt(u = activator, v = inhibitor)
//
// Also includes `paint_spot` for interactive activator perturbations and
// `render_coat` to write palette-shaded RGBA8 output directly on the GPU.

struct RdUniforms {
  // u0: (width, height, model_kind: 0=GS/1=Schnak/2=GM, boundary_x: 0=periodic/1=neumann)
  u0: vec4<u32>,
  // f0: (dt, inv_dx2, inv_dy2, dilution)
  f0: vec4<f32>,
  // f1: (d_u, d_v, param0, param1)
  //   GS:     param0=feed,  param1=kill
  //   Schnak: param0=a,     param1=b
  //   GM:     param0=rho_0, param1=mu_u
  f1: vec4<f32>,
  // f2: (param2, param3, param4, paint_radius)
  //   Schnak: param2=gamma
  //   GM:     param2=mu_v,  param3=kappa, param4=gamma
  f2: vec4<f32>,
  // f3: (paint_u, paint_v, paint_val_u, paint_val_v)
  f3: vec4<f32>,
  // palette_lo: (r, g, b, val_min)
  palette_lo: vec4<f32>,
  // palette_hi: (r, g, b, val_max)
  palette_hi: vec4<f32>,
};

@group(0) @binding(0) var<uniform> params: RdUniforms;
@group(0) @binding(1) var state_in: texture_2d<f32>;
@group(0) @binding(2) var state_out: texture_storage_2d<rgba32float, write>;
@group(0) @binding(3) var coat_out: texture_storage_2d<rgba8unorm, write>;

fn react_rate(u: f32, v: f32) -> vec2<f32> {
  let kind = params.u0.z;
  if (kind == 0u) {
    // Gray-Scott: du = -u*v^2 + F*(1-u), dv = u*v^2 - (F+k)*v
    let feed = params.f1.z;
    let kill = params.f1.w;
    let uvv = u * v * v;
    return vec2<f32>(-uvv + feed * (1.0 - u), uvv - (feed + kill) * v);
  }
  if (kind == 1u) {
    // Schnakenberg: du = gamma*(a - u + u^2*v), dv = gamma*(b - u^2*v)
    let a = params.f1.z;
    let b = params.f1.w;
    let gamma = params.f2.x;
    let u2v = u * u * v;
    return vec2<f32>(gamma * (a - u + u2v), gamma * (b - u2v));
  }
  // Gierer-Meinhardt: du = gamma*(rho_0 + u^2 / (v*(1 + kappa*u^2)) - mu_u*u)
  //                   dv = gamma*(u^2 - mu_v*v)
  let rho_0 = params.f1.z;
  let mu_u = params.f1.w;
  let mu_v = params.f2.x;
  let kappa = params.f2.y;
  let gamma = params.f2.z;
  let u2 = u * u;
  let denom = max(v, 1e-9) * (1.0 + kappa * u2);
  return vec2<f32>(gamma * (rho_0 + u2 / denom - mu_u * u), gamma * (u2 - mu_v * v));
}

@compute @workgroup_size(16, 16, 1)
fn step_rd(@builtin(global_invocation_id) gid: vec3<u32>) {
  let w = i32(params.u0.x);
  let h = i32(params.u0.y);
  let x = i32(gid.x);
  let y = i32(gid.y);
  if (x >= w || y >= h) {
    return;
  }

  let neumann_x = params.u0.w != 0u;
  let xl = select(select(x - 1, w - 1, x == 0), max(x - 1, 0), neumann_x);
  let xr = select(select(x + 1, 0, x + 1 == w), min(x + 1, w - 1), neumann_x);
  let yu = select(y - 1, h - 1, y == 0);
  let yd = select(y + 1, 0, y + 1 == h);

  let c = textureLoad(state_in, vec2<i32>(x, y), 0).xy;
  let l = textureLoad(state_in, vec2<i32>(xl, y), 0).xy;
  let r = textureLoad(state_in, vec2<i32>(xr, y), 0).xy;
  let u_nb = textureLoad(state_in, vec2<i32>(x, yu), 0).xy;
  let d_nb = textureLoad(state_in, vec2<i32>(x, yd), 0).xy;

  let lap_x = (l - c) + (r - c);
  let lap_y = (u_nb - c) + (d_nb - c);

  let dt = params.f0.x;
  let inv_dx2 = params.f0.y;
  let inv_dy2 = params.f0.z;
  let dilution = params.f0.w;
  let diff = vec2<f32>(params.f1.x, params.f1.y);
  let react = react_rate(c.x, c.y);

  let next = c + dt * (diff * (lap_x * inv_dx2 + lap_y * inv_dy2) + react - dilution * c);
  textureStore(state_out, vec2<i32>(x, y), vec4<f32>(next.x, next.y, 0.0, 1.0));
}

@compute @workgroup_size(16, 16, 1)
fn paint_spot(@builtin(global_invocation_id) gid: vec3<u32>) {
  let w = i32(params.u0.x);
  let h = i32(params.u0.y);
  let x = i32(gid.x);
  let y = i32(gid.y);
  if (x >= w || y >= h) {
    return;
  }
  var st = textureLoad(state_in, vec2<i32>(x, y), 0).xy;
  let ux = (f32(x) + 0.5) / f32(w);
  let vy = (f32(y) + 0.5) / f32(h);
  let dx = ux - params.f3.x;
  let dy = vy - params.f3.y;
  let rad = max(params.f2.w, 1e-4);
  if (dx * dx + dy * dy <= rad * rad) {
    st = vec2<f32>(params.f3.z, params.f3.w);
  }
  textureStore(state_out, vec2<i32>(x, y), vec4<f32>(st.x, st.y, 0.0, 1.0));
}

@compute @workgroup_size(16, 16, 1)
fn render_coat(@builtin(global_invocation_id) gid: vec3<u32>) {
  let w = i32(params.u0.x);
  let h = i32(params.u0.y);
  let x = i32(gid.x);
  let y = i32(gid.y);
  if (x >= w || y >= h) {
    return;
  }
  let st = textureLoad(state_in, vec2<i32>(x, y), 0).xy;
  // Gray-Scott activator is v (st.y); Schnakenberg & Gierer-Meinhardt activator is u (st.x).
  let act = select(st.x, st.y, params.u0.z == 0u);
  let lo = params.palette_lo.w;
  let hi = max(params.palette_hi.w, lo + 1e-5);
  let t = clamp((act - lo) / (hi - lo), 0.0, 1.0);
  // Subtle s-curve for crisp coat spot/stripe borders.
  let s = t * t * (3.0 - 2.0 * t);
  let col = mix(params.palette_lo.rgb, params.palette_hi.rgb, s);
  textureStore(coat_out, vec2<i32>(x, y), vec4<f32>(col, 1.0));
}
