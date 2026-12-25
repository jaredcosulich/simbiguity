// Froxel front-to-back column integration (WGSL port of air_integrate.frag / media.rs froxel_integrate_column).
@group(1) @binding(0) var t_src0: texture_2d<f32>;

@fragment
fn fs_main(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
  let cols = max(i32(u.u_airFroxel.x + 0.5), 1);
  let rows = max(i32(u.u_airFroxel.y + 0.5), 1);
  let tilesX = max(i32(u.u_airFroxel.z + 0.5), 1);
  let slicesInt = max(i32(u.u_airGrid.y + 0.5), 1);

  let fc = gl_frag_coord(pos);
  let px = i32(floor(fc.x));
  let py = i32(floor(fc.y));
  let tileX = px / cols;
  let tileY = py / rows;
  let col = px - tileX * cols;
  let row = py - tileY * rows;
  let targetSlice = tileY * tilesX + tileX;

  if (targetSlice >= slicesInt) {
    return vec4<f32>(0.0, 0.0, 0.0, 1.0);
  }

  let atlasH = i32(textureDimensions(t_src0).y);
  let far = u.u_airMedium.w;
  let slices = u.u_airGrid.y;
  let near = u.u_airGrid.z;
  let lnRatio = log(max(far / max(near, 1e-3), 1.001));
  let stepFactor = exp(lnRatio / slices);

  let atmosActive = u.u_atmosRayleigh.w > 0.5;
  let betaR = u.u_atmosRayleigh.xyz;
  let betaA = u.u_atmosAerosol.xyz;
  let Hr = max(u.u_atmosScale.x, 1.0);
  let Ha = max(u.u_atmosScale.y, 1.0);
  let eyeAlt = u.u_eye.y + u.u_atmosScale.z;
  var dirY = 0.0;
  if (atmosActive) {
    let glUv = vec2<f32>((f32(col) + 0.5) / f32(cols), (f32(row) + 0.5) / f32(rows));
    let w = u.u_invViewProj * vec4<f32>(glUv * 2.0 - 1.0, 1.0, 1.0);
    dirY = normalize(w.xyz / w.w - u.u_eye.xyz).y;
  }

  var inScatter = vec3<f32>(0.0);
  var T = vec3<f32>(1.0);
  var T_media = 1.0;
  var t0 = 0.0;
  var t1 = near * stepFactor;

  for (var s: i32 = 0; s < 64; s++) {
    if (s > targetSlice) { break; }
    let sy = s / tilesX;
    let sx = s - sy * tilesX;
    let gx = sx * cols + col;
    let gy = sy * rows + row;
    let cell = textureLoad(t_src0, vec2<i32>(gx, atlasH - 1 - gy), 0);
    let dt = max(t1 - t0, 0.0);
    let sigmaTm = max(cell.a, 0.0);
    if (!atmosActive) {
      let through = exp(-sigmaTm * dt);
      let gathered = select(dt, (1.0 - through) / sigmaTm, sigmaTm > 1e-12);
      inScatter += T_media * cell.rgb * gathered;
      T_media *= through;
    } else {
      let alt = max(eyeAlt + dirY * 0.5 * (t0 + t1), 0.0);
      let sr = betaR * exp(-alt / Hr);
      let sa = betaA * exp(-alt / Ha);
      let sigmaT = vec3<f32>(sigmaTm) + sr + sa;
      let through = exp(-sigmaT * dt);
      let gathered = select(vec3<f32>(dt), (1.0 - through) / max(sigmaT, vec3<f32>(1e-12)), sigmaT > vec3<f32>(1e-12));
      inScatter += T * cell.rgb * gathered;
      T *= through;
      T_media *= exp(-sigmaTm * dt);
    }
    t0 = t1;
    t1 *= stepFactor;
  }

  return vec4<f32>(min(inScatter, vec3<f32>(60000.0)), T_media);
}
