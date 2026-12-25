#version 300 es
// Froxel front-to-back column integration (Program::AirIntegrate): a port of
// crates/simbiguity-render/src/media.rs `froxel_integrate_column`.
//
// Each pixel of the 8 x 8 tiled RGBA16F atlas (col, row, targetSlice) walks
// slices 0..=targetSlice front-to-back in the injected atlas (`u_src0`) and
// writes accumulated exposed in-scatter (rgb) and local transmittance (a).
precision highp float;

uniform sampler2D u_src0;      // injected froxel atlas (exposed rate rgb, sigma_t a)
uniform mat4 u_invViewProj;    // clip -> world (used when atmosphere is active)
uniform vec4 u_eye;
uniform vec4 u_airMedium;      // sigma_s, sigma_a, g, far
uniform vec4 u_airGrid;        // density, slices, near, 0
uniform vec4 u_airFroxel;      // columns, rows, tiles_x, tiles_y
uniform vec4 u_atmosRayleigh;  // beta_R.rgb (m^-1), active (>0.5)
uniform vec4 u_atmosAerosol;   // beta_A.rgb (m^-1), g_aerosol
uniform vec4 u_atmosScale;     // H_R, H_A, floating_origin_y, sun_lux

out vec4 o_color;

void main() {
  int cols = max(int(u_airFroxel.x + 0.5), 1);
  int rows = max(int(u_airFroxel.y + 0.5), 1);
  int tilesX = max(int(u_airFroxel.z + 0.5), 1);
  int slicesInt = max(int(u_airGrid.y + 0.5), 1);

  ivec2 px = ivec2(floor(gl_FragCoord.xy));
  int tileX = px.x / cols;
  int tileY = px.y / rows;
  int col = px.x - tileX * cols;
  int row = px.y - tileY * rows;
  int targetSlice = tileY * tilesX + tileX;

  if (targetSlice >= slicesInt) {
    o_color = vec4(0.0, 0.0, 0.0, 1.0);
    return;
  }

  float far = u_airMedium.w;
  float slices = u_airGrid.y;
  float near = u_airGrid.z;
  float lnRatio = log(max(far / max(near, 1e-3), 1.001));
  float stepFactor = exp(lnRatio / slices);

  bool atmosActive = u_atmosRayleigh.w > 0.5;
  vec3 betaR = u_atmosRayleigh.xyz;
  vec3 betaA = u_atmosAerosol.xyz;
  float Hr = max(u_atmosScale.x, 1.0);
  float Ha = max(u_atmosScale.y, 1.0);
  float eyeAlt = u_eye.y + u_atmosScale.z;
  float dirY = 0.0;
  if (atmosActive) {
    vec2 uv = vec2((float(col) + 0.5) / float(cols), (float(row) + 0.5) / float(rows));
    vec4 w = u_invViewProj * vec4(uv * 2.0 - 1.0, 1.0, 1.0);
    dirY = normalize(w.xyz / w.w - u_eye.xyz).y;
  }

  vec3 inScatter = vec3(0.0);
  vec3 T = vec3(1.0);
  float T_media = 1.0;
  float t0 = 0.0;
  float t1 = near * stepFactor;

  for (int s = 0; s < 64; s++) {
    if (s > targetSlice) break;
    int sy = s / tilesX;
    int sx = s - sy * tilesX;
    vec4 cell = texelFetch(u_src0, ivec2(sx * cols + col, sy * rows + row), 0);
    float dt = max(t1 - t0, 0.0);
    float sigmaTm = max(cell.a, 0.0);
    if (!atmosActive) {
      float through = exp(-sigmaTm * dt);
      float gathered = sigmaTm > 1e-12 ? (1.0 - through) / sigmaTm : dt;
      inScatter += T_media * cell.rgb * gathered;
      T_media *= through;
    } else {
      float alt = max(eyeAlt + dirY * 0.5 * (t0 + t1), 0.0);
      vec3 sr = betaR * exp(-alt / Hr);
      vec3 sa = betaA * exp(-alt / Ha);
      vec3 sigmaT = vec3(sigmaTm) + sr + sa;
      vec3 through = exp(-sigmaT * dt);
      vec3 gathered = mix(vec3(dt), (1.0 - through) / max(sigmaT, vec3(1e-12)), greaterThan(sigmaT, vec3(1e-12)));
      inScatter += T * cell.rgb * gathered;
      T *= through;
      T_media *= exp(-sigmaTm * dt);
    }
    t0 = t1;
    t1 *= stepFactor;
  }

  o_color = vec4(min(inScatter, vec3(60000.0)), T_media);
}
