// gl-bindings.js — fixed texture-unit layout and per-opcode WebGL2 texture /
// sampler binding helpers used by WebGL2Executor (webgl2-executor.js).

import {
  CommandBufferError, NO_TEXTURE, TARGET_GI_SCENE, TARGET_SCENE, TARGET_SHADOW, TARGET_SHADOW_CUBE,
} from "./command-decode.js";
import {
  updateMeshVertices, uploadCloudDetailTexture, uploadGradingLutTexture, uploadGrassTexture, uploadTerrainTexture,
} from "./gl-ops.js";
import { colorImages, uploadBakedArrayTexture, uploadProbeTexture } from "./gl-setup.js";

/**
 * The sampler each BindTextures slot feeds, in slot order. Texture unit
 * `k` serves slot `k`.
 */
export const TEXTURE_SLOTS = Object.freeze(["u_albedoMap", "u_metalRoughMap", "u_normalMap"]);

/**
 * The samplers a full-screen pass reads, by BindTexture unit: 0, 1 and 2
 * (TAA reads the scene, its history and the scene's depth), and 3 and 4
 * (the indirect light pass also reads the occlusion and the indirect
 * light).
 */
export const PASS_SLOTS = Object.freeze(["u_src0", "u_src1", "u_src2", "u_src3", "u_src4"]);

/**
 * The GL texture unit behind each PASS_SLOTS entry. Slots 3 and 4 sit
 * above the shadow and volume units, so a pass can read them while the
 * shadow maps stay bound (the air pass reads both).
 */
export const PASS_UNITS = Object.freeze([0, 1, 2, 13, 14]);

/**
 * The texture unit the probes' atlas (`u_probes`) is bound on: unit 15,
 * the last of the 16 every WebGL2 fragment shader is guaranteed. The atlas
 * stays bound across frames, so no other command may share its unit.
 * (Units 4–6 are free after packing the four flat shadow maps into one
 * `sampler2DArray` on unit 3.)
 */
export const PROBE_UNIT = 15;

/**
 * Dedicated persistent texture unit (unit 4 — freed when flat shadow maps
 * moved into a single `sampler2DArray` on unit 3) holding the combined
 * per-light baked atlas (lightmaps, reflection probe mip strips, and
 * movable-object irradiance volumes).
 */
export const BAKED_ATLAS_UNIT = 4;

/**
 * Dedicated persistent texture unit (unit 5) holding the tileable `32³` RGBA8
 * high-frequency cloud Worley-erosion + 3D curl-noise volume (`u_cloudDetail`).
 * Unit 6 remains free.
 */
export const CLOUD_DETAIL_UNIT = 5;

/**
 * The samplers the PBR, air and motes shaders read shadow slot `s` through:
 * all four flat maps (sun, spot, projector, rect-area) live as layers `0..3`
 * of one `sampler2DArray` (`u_shadowMaps`) on `SHADOW_UNIT` (unit 3; units
 * 4–6 are free), and each point light's cube sits on `SHADOW_CUBE_UNIT + s`
 * (units 7–10). Separate units, because one unit cannot serve a 2D array
 * sampler and a cube sampler in the same draw.
 */
export const SHADOW_SAMPLER = "u_shadowMaps";
export const SHADOW_CUBE_SLOTS = Object.freeze(["u_shadowCube0", "u_shadowCube1", "u_shadowCube2", "u_shadowCube3"]);
export const SHADOW_UNIT = 3;
export const SHADOW_CUBE_UNIT = 7;

/**
 * Dedicated persistent texture unit (unit 5) holding the GGX-prefiltered
 * octahedral sky IBL mip pyramid (`u_skyIbl`), sampled by both `pbr.frag` and
 * `ssr.frag`. Stays bound across frames so no other command shares unit 5.
 */
export const SKY_IBL_UNIT = 5;

/**
 * Dedicated persistent texture unit (unit 6) holding the live local
 * reflection-probe GGX mip-pyramid stack (`u_reflProbes`), sampled by both
 * `pbr.frag` and `ssr.frag`. Stays bound across frames.
 */
export const REFL_PROBES_UNIT = 6;

/**
 * The texture unit the volume program samples its 3D density grid
 * (`u_volume`) through. BindVolume binds a volume's 3D texture here.
 */
export const VOLUME_UNIT = 11;

/**
 * The texture unit the PBR shader reads a normalised linear height map
 * (`u_heightMap`) from for parallax occlusion mapping. Shares unit 11 with
 * `VOLUME_UNIT` (3D only, never used by Program::Pbr); unbound samples white.
 */
export const HEIGHT_UNIT = 11;

/**
 * The texture unit the clipmap terrain vertex shader reads its toroidal
 * 16-bit RGBA8 height atlas (`u_terrainHeightMap`) from. Shares unit 11 with
 * `HEIGHT_UNIT` (Program::Terrain disables parallax).
 */
export const TERRAIN_HEIGHT_UNIT = 11;

/**
 * The texture unit the instanced grass vertex shader reads its per-tile RGBA8
 * bend field (`u_grassBendMap`) from. Shares unit 11 with `HEIGHT_UNIT` and
 * `TERRAIN_HEIGHT_UNIT` (Program::Grass disables parallax).
 */
export const GRASS_BEND_UNIT = 11;

/**
 * The texture unit the tone-map pass reads its 32³ RGBA8 3D colour-grading
 * LUT (`u_gradingLut`) from. Shares unit 11 with `VOLUME_UNIT` (Program::Tonemap
 * never samples density volumes).
 */
export const GRADING_LUT_UNIT = 11;

/**
 * The texture unit the PBR shader reads a projector light's picture
 * (`u_projMap`) from. BindProjector binds an uploaded texture here; with
 * none bound it samples white.
 */
export const PROJECTOR_UNIT = 12;

/**
 * The texture unit the PBR shader reads the 2D volumetric cloud shadow map
 * (`u_cloudShadowMap`) from. Shares unit 12 with `PROJECTOR_UNIT`; unbound
 * resets to neutral white (`1.0`, unshadowed).
 */
export const CLOUD_SHADOW_UNIT = 12;

/**
 * The texture unit the PBR shader reads the 32×32 GGX directional-albedo LUT
 * (`u_essLut`) from during the mesh pass. BindLut binds an uploaded texture
 * here; with none bound it samples white (`E_ss = 1`, no-op).
 */
export const LUT_UNIT = 13;

/**
 * The texture unit the PBR shader reads a spectral conductor or thin-film
 * Fresnel lookup texture (`u_fresnelLut`) from during the mesh pass.
 * BindFresnelLut binds an uploaded texture here; with none bound it samples
 * neutral white.
 */
export const FRESNEL_LUT_UNIT = 14;

/**
 * What an empty slot samples: white for colour and metal/rough (so the
 * material's own values pass through unchanged) and a flat normal
 * (128, 128, 255) = (0, 0, 1) for the normal map.
 */
export const NEUTRAL = Object.freeze([[255, 255, 255, 255], [255, 255, 255, 255], [128, 128, 255, 255]]);

/** Points one compiled program's sampler uniforms at their fixed texture units. */
export function bindOneProgramSamplers(gl, prog) {
  gl.useProgram(prog);
  TEXTURE_SLOTS.forEach((name, k) => {
    const loc = gl.getUniformLocation(prog, name);
    if (loc) gl.uniform1i(loc, k);
  });
  PASS_SLOTS.forEach((name, k) => {
    const loc = gl.getUniformLocation(prog, name);
    if (loc) gl.uniform1i(loc, PASS_UNITS[k]);
  });
  const probes = gl.getUniformLocation(prog, "u_probes");
  if (probes) gl.uniform1i(probes, PROBE_UNIT);
  const bakedAtlas = gl.getUniformLocation(prog, "u_bakedAtlas");
  if (bakedAtlas) gl.uniform1i(bakedAtlas, BAKED_ATLAS_UNIT);
  const shadowMaps = gl.getUniformLocation(prog, SHADOW_SAMPLER);
  if (shadowMaps) gl.uniform1i(shadowMaps, SHADOW_UNIT);
  SHADOW_CUBE_SLOTS.forEach((name, s) => {
    const loc = gl.getUniformLocation(prog, name);
    if (loc) gl.uniform1i(loc, SHADOW_CUBE_UNIT + s);
  });
  const volume = gl.getUniformLocation(prog, "u_volume");
  if (volume) gl.uniform1i(volume, VOLUME_UNIT);
  const cloudDetail = gl.getUniformLocation(prog, "u_cloudDetail");
  if (cloudDetail) gl.uniform1i(cloudDetail, CLOUD_DETAIL_UNIT);
  const heightMap = gl.getUniformLocation(prog, "u_heightMap");
  if (heightMap) gl.uniform1i(heightMap, HEIGHT_UNIT);
  const terrainHeightMap = gl.getUniformLocation(prog, "u_terrainHeightMap");
  if (terrainHeightMap) gl.uniform1i(terrainHeightMap, TERRAIN_HEIGHT_UNIT);
  const grassBendMap = gl.getUniformLocation(prog, "u_grassBendMap");
  if (grassBendMap) gl.uniform1i(grassBendMap, GRASS_BEND_UNIT);
  const gradingLut = gl.getUniformLocation(prog, "u_gradingLut");
  if (gradingLut) gl.uniform1i(gradingLut, GRADING_LUT_UNIT);
  const projector = gl.getUniformLocation(prog, "u_projMap");
  if (projector) gl.uniform1i(projector, PROJECTOR_UNIT);
  const cloudShadow = gl.getUniformLocation(prog, "u_cloudShadowMap");
  if (cloudShadow) gl.uniform1i(cloudShadow, CLOUD_SHADOW_UNIT);
  const cloudCoverage = gl.getUniformLocation(prog, "u_cloudCoverageMap");
  if (cloudCoverage) gl.uniform1i(cloudCoverage, PROJECTOR_UNIT);
  const essLut = gl.getUniformLocation(prog, "u_essLut");
  if (essLut) gl.uniform1i(essLut, LUT_UNIT);
  const skyIbl = gl.getUniformLocation(prog, "u_skyIbl");
  if (skyIbl) gl.uniform1i(skyIbl, SKY_IBL_UNIT);
  const reflProbes = gl.getUniformLocation(prog, "u_reflProbes");
  if (reflProbes) gl.uniform1i(reflProbes, REFL_PROBES_UNIT);
  const fresnelLut = gl.getUniformLocation(prog, "u_fresnelLut");
  if (fresnelLut) gl.uniform1i(fresnelLut, FRESNEL_LUT_UNIT);
}

/** Points every compiled program's sampler uniforms at their fixed texture units. */
export function bindProgramSamplers(gl, programs) {
  for (const { prog } of programs) bindOneProgramSamplers(gl, prog);
  gl.useProgram(null);
}

/**
 * Unbinds pass, shadow and volume units at the start of a frame so no target
 * is both drawn into and sampled, and binds neutral white on projector & LUT
 * units (leaving `PROBE_UNIT` untouched).
 */
export function resetFrameTextures(gl, neutralWhite) {
  for (const unit of PASS_UNITS) {
    gl.activeTexture(gl.TEXTURE0 + unit);
    gl.bindTexture(gl.TEXTURE_2D, null);
  }
  gl.activeTexture(gl.TEXTURE0 + SHADOW_UNIT);
  gl.bindTexture(gl.TEXTURE_2D_ARRAY, null);
  for (let s = 0; s < SHADOW_CUBE_SLOTS.length; s++) {
    gl.activeTexture(gl.TEXTURE0 + SHADOW_CUBE_UNIT + s);
    gl.bindTexture(gl.TEXTURE_CUBE_MAP, null);
  }
  gl.activeTexture(gl.TEXTURE0 + VOLUME_UNIT);
  gl.bindTexture(gl.TEXTURE_3D, null);
  gl.bindTexture(gl.TEXTURE_2D, neutralWhite);
  gl.activeTexture(gl.TEXTURE0 + PROJECTOR_UNIT);
  gl.bindTexture(gl.TEXTURE_2D, neutralWhite);
  gl.activeTexture(gl.TEXTURE0 + LUT_UNIT);
  gl.bindTexture(gl.TEXTURE_2D, neutralWhite);
  gl.activeTexture(gl.TEXTURE0 + FRESNEL_LUT_UNIT);
  gl.bindTexture(gl.TEXTURE_2D, neutralWhite);
  gl.activeTexture(gl.TEXTURE0);
}

/** Binds material texture slots (albedo, metal/rough, normal) or their neutral defaults. */
export function bindTexturesSlot(gl, textures, neutral, ids) {
  ids.forEach((id, unit) => {
    if (id !== NO_TEXTURE && !textures.has(id)) {
      throw new CommandBufferError(`texture ${id} was never uploaded`);
    }
    const tex = id === NO_TEXTURE ? neutral[unit] : textures.get(id);
    gl.activeTexture(gl.TEXTURE0 + unit);
    gl.bindTexture(gl.TEXTURE_2D, tex);
  });
  gl.activeTexture(gl.TEXTURE0);
}

/** Binds a render-target attachment onto a full-screen pass texture slot. */
export function bindPassTexture(gl, target, unit, attachment, targetId) {
  const tex = target.textures[attachment];
  if (!tex) throw new CommandBufferError(`target ${targetId} has no image ${attachment}`);
  if (unit >= PASS_UNITS.length) throw new CommandBufferError(`no pass texture unit ${unit}`);
  gl.activeTexture(gl.TEXTURE0 + PASS_UNITS[unit]);
  gl.bindTexture(gl.TEXTURE_2D, tex);
  gl.activeTexture(gl.TEXTURE0);
}

/** Binds a shadow map (2D array on SHADOW_UNIT, or cube on SHADOW_CUBE_UNIT + slot). */
export function bindShadowTarget(gl, target, slot, targetId) {
  if (target.format !== TARGET_SHADOW && target.format !== TARGET_SHADOW_CUBE) {
    throw new CommandBufferError(`target ${targetId} is not a shadow map`);
  }
  if (target.cube) {
    gl.activeTexture(gl.TEXTURE0 + SHADOW_CUBE_UNIT + slot);
    gl.bindTexture(gl.TEXTURE_CUBE_MAP, target.textures[0]);
  } else {
    gl.activeTexture(gl.TEXTURE0 + SHADOW_UNIT);
    gl.bindTexture(gl.TEXTURE_2D_ARRAY, target.textures[0]);
  }
  gl.activeTexture(gl.TEXTURE0);
}

/** Binds an uploaded 2D texture onto `unit` (used for projector maps and the E_ss LUT). */
export function bindUploadedTexture(gl, textures, id, unit) {
  const tex = textures.get(id);
  if (!tex) throw new CommandBufferError(`texture ${id} was never uploaded`);
  gl.activeTexture(gl.TEXTURE0 + unit);
  gl.bindTexture(gl.TEXTURE_2D, tex);
  gl.activeTexture(gl.TEXTURE0);
}

/** Binds a render-target colour image onto `CLOUD_SHADOW_UNIT` for volumetric cloud shadows. */
export function bindCloudShadowTarget(gl, target, targetId) {
  const tex = target.textures[0];
  if (!tex) throw new CommandBufferError(`cloud shadow target ${targetId} has no colour image`);
  gl.activeTexture(gl.TEXTURE0 + CLOUD_SHADOW_UNIT);
  gl.bindTexture(gl.TEXTURE_2D, tex);
  gl.activeTexture(gl.TEXTURE0);
}

/** Binds an uploaded 3D density volume onto `VOLUME_UNIT`. */
export function bindUploadedVolume(gl, volumes, id) {
  const v = volumes.get(id);
  if (!v) throw new CommandBufferError(`volume ${id} was never uploaded`);
  gl.activeTexture(gl.TEXTURE0 + VOLUME_UNIT);
  gl.bindTexture(gl.TEXTURE_3D, v.tex);
  gl.activeTexture(gl.TEXTURE0);
}

/** Uploads or refreshes the clipmap terrain height atlas on `TERRAIN_HEIGHT_UNIT`. */
export function uploadTerrainAtlas(gl, terrain, cmd) {
  const same = Boolean(terrain && terrain.width === cmd.width && terrain.height === cmd.height);
  gl.activeTexture(gl.TEXTURE0 + TERRAIN_HEIGHT_UNIT);
  if (terrain && !same) gl.deleteTexture(terrain.tex);
  const tex = uploadTerrainTexture(gl, cmd.width, cmd.height, cmd.texels, same ? terrain.tex : null, same);
  gl.activeTexture(gl.TEXTURE0);
  return { tex, width: cmd.width, height: cmd.height };
}

/** Binds the uploaded clipmap terrain height atlas onto `TERRAIN_HEIGHT_UNIT`. */
export function bindTerrainAtlas(gl, terrain) {
  bind2dAtlas(gl, terrain, TERRAIN_HEIGHT_UNIT);
}

/** Uploads or refreshes the grass field's per-tile bend texture on `GRASS_BEND_UNIT`. */
export function uploadGrassBendAtlas(gl, grassBend, cmd) {
  const same = Boolean(grassBend && grassBend.width === cmd.width && grassBend.height === cmd.height);
  gl.activeTexture(gl.TEXTURE0 + GRASS_BEND_UNIT);
  if (grassBend && !same) gl.deleteTexture(grassBend.tex);
  const tex = uploadGrassTexture(gl, cmd.width, cmd.height, cmd.texels, same ? grassBend.tex : null, same);
  gl.activeTexture(gl.TEXTURE0);
  return { tex, width: cmd.width, height: cmd.height };
}

/** Binds the uploaded grass bend texture onto `GRASS_BEND_UNIT`. */
export function bindGrassBendAtlas(gl, grassBend) {
  bind2dAtlas(gl, grassBend, GRASS_BEND_UNIT);
}

/** Uploads or refreshes the 32³ 3D colour-grading LUT on `GRADING_LUT_UNIT`. */
export function uploadGradingLutAtlas(gl, gradingLut, cmd) {
  const same = Boolean(gradingLut && gradingLut.size === cmd.size);
  gl.activeTexture(gl.TEXTURE0 + GRADING_LUT_UNIT);
  if (gradingLut && !same) gl.deleteTexture(gradingLut.tex);
  const tex = uploadGradingLutTexture(gl, cmd.size, cmd.texels, same ? gradingLut.tex : null, same);
  gl.activeTexture(gl.TEXTURE0);
  return { tex, size: cmd.size };
}

/** Binds the uploaded 3D colour-grading LUT onto `GRADING_LUT_UNIT`. */
export function bindGradingLutAtlas(gl, gradingLut) {
  if (!gradingLut) return;
  gl.activeTexture(gl.TEXTURE0 + GRADING_LUT_UNIT);
  gl.bindTexture(gl.TEXTURE_3D, gradingLut.tex);
  gl.activeTexture(gl.TEXTURE0);
}

/** Uploads or refreshes the tileable `32³` 3D RGBA8 cloud detail + curl volume on `CLOUD_DETAIL_UNIT`. */
export function uploadCloudDetailAtlas(gl, cloudDetail, cmd) {
  const same = Boolean(cloudDetail && cloudDetail.size === cmd.size);
  gl.activeTexture(gl.TEXTURE0 + CLOUD_DETAIL_UNIT);
  if (cloudDetail && !same) gl.deleteTexture(cloudDetail.tex);
  const tex = uploadCloudDetailTexture(gl, cmd.size, cmd.texels, same ? cloudDetail.tex : null, same);
  gl.activeTexture(gl.TEXTURE0);
  return { tex, size: cmd.size };
}

/** Binds the uploaded 3D cloud detail + curl volume onto `CLOUD_DETAIL_UNIT`. */
export function bindCloudDetailAtlas(gl, cloudDetail) {
  if (!cloudDetail) return;
  gl.activeTexture(gl.TEXTURE0 + CLOUD_DETAIL_UNIT);
  gl.bindTexture(gl.TEXTURE_3D, cloudDetail.tex);
  gl.activeTexture(gl.TEXTURE0);
}

function uploadFloatAtlas(gl, current, cmd, unit) {
  const same = Boolean(current && current.width === cmd.width && current.height === cmd.height);
  gl.activeTexture(gl.TEXTURE0 + unit);
  if (current && !same) gl.deleteTexture(current.tex);
  const tex = uploadProbeTexture(gl, cmd.width, cmd.height, cmd.texels, same ? current.tex : null, same);
  gl.activeTexture(gl.TEXTURE0);
  return { tex, width: cmd.width, height: cmd.height };
}

function bind2dAtlas(gl, atlas, unit) {
  if (!atlas) return;
  gl.activeTexture(gl.TEXTURE0 + unit);
  gl.bindTexture(gl.TEXTURE_2D, atlas.tex);
  gl.activeTexture(gl.TEXTURE0);
}

/** Uploads or refreshes the irradiance probe atlas on `PROBE_UNIT`. */
export function uploadProbesAtlas(gl, probes, cmd) {
  return uploadFloatAtlas(gl, probes, cmd, PROBE_UNIT);
}

/** Uploads or refreshes a baked per-light `TEXTURE_2D_ARRAY` onto `unit`. */
export function uploadBakedArrayAtlas(gl, current, cmd, unit) {
  const same = Boolean(
    current && current.width === cmd.width && current.height === cmd.height && current.layers === cmd.layers,
  );
  gl.activeTexture(gl.TEXTURE0 + unit);
  if (current && !same) gl.deleteTexture(current.tex);
  const tex = uploadBakedArrayTexture(
    gl, cmd.width, cmd.height, cmd.layers, cmd.texels, same ? current.tex : null, same,
  );
  gl.activeTexture(gl.TEXTURE0);
  return { tex, width: cmd.width, height: cmd.height, layers: cmd.layers };
}

/** Uploads or refreshes the prefiltered sky IBL octahedral atlas on `SKY_IBL_UNIT`. */
export function uploadSkyIblAtlas(gl, skyIbl, cmd) {
  return uploadFloatAtlas(gl, skyIbl, cmd, SKY_IBL_UNIT);
}

/** Binds the uploaded sky IBL atlas onto `SKY_IBL_UNIT`. */
export function bindSkyIblAtlas(gl, skyIbl) {
  bind2dAtlas(gl, skyIbl, SKY_IBL_UNIT);
}

/** Uploads or refreshes the live local reflection-probe atlas on `REFL_PROBES_UNIT`. */
export function uploadReflProbesAtlas(gl, reflProbes, cmd) {
  return uploadFloatAtlas(gl, reflProbes, cmd, REFL_PROBES_UNIT);
}

/** Binds the uploaded live reflection-probe atlas onto `REFL_PROBES_UNIT`. */
export function bindReflProbesAtlas(gl, reflProbes) {
  bind2dAtlas(gl, reflProbes, REFL_PROBES_UNIT);
}

/** Uploads or refreshes the combined LTC + IES lighting LUT on `LUT_UNIT`. */
export function uploadLightLutAtlas(gl, lightLut, cmd) {
  return uploadFloatAtlas(gl, lightLut, cmd, LUT_UNIT);
}

/** Binds the uploaded LTC + IES lighting LUT onto `LUT_UNIT` for PBR programs. */
export function bindLightLutAtlas(gl, lightLut) {
  bind2dAtlas(gl, lightLut, LUT_UNIT);
}

/** Clears the bound framebuffer and zeros auxiliary scene/GI attachments. */
export function clearBoundTarget(gl, bound, rgba) {
  gl.depthMask(true);
  gl.clearColor(...rgba);
  gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT);
  if (bound?.format === TARGET_SCENE || bound?.format === TARGET_GI_SCENE) {
    for (let k = 1; k < colorImages(bound.format); k++) gl.clearBufferfv(gl.COLOR, k, [0, 0, 0, 0]);
  }
}

/** Binds an uploaded mesh VAO by id, throwing if never uploaded. */
export function bindUploadedMesh(gl, meshes, id) {
  const m = meshes.get(id);
  if (!m) throw new CommandBufferError(`mesh ${id} was never uploaded`);
  gl.bindVertexArray(m.vao);
}

/** Updates an uploaded mesh's vertex buffer in place, validating float count. */
export function updateUploadedMesh(gl, meshes, id, vertices) {
  const m = meshes.get(id);
  if (!m) throw new CommandBufferError(`mesh ${id} was never uploaded`);
  gl.bindVertexArray(null);
  if (!updateMeshVertices(gl, m, vertices)) {
    throw new CommandBufferError(`mesh ${id} has ${m.floats} vertex floats, update has ${vertices.length}`);
  }
}

/** Attaches one face of a cube render target and returns the target to mark bound. */
export function attachCubeFace(gl, target, targetId, face) {
  if (!target.cube) throw new CommandBufferError(`target ${targetId} is not a cube`);
  gl.bindFramebuffer(gl.FRAMEBUFFER, target.fbo);
  gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0, gl.TEXTURE_CUBE_MAP_POSITIVE_X + face, target.textures[0], 0);
  return target;
}

/** Attaches one layer of a flat shadow-map array target and returns the target to mark bound. */
export function attachShadowLayer(gl, target, targetId, layer) {
  if (!target.array) throw new CommandBufferError(`target ${targetId} is not a shadow array`);
  gl.bindFramebuffer(gl.FRAMEBUFFER, target.fbo);
  gl.framebufferTextureLayer(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0, target.textures[0], 0, layer);
  return target;
}

/** Validates and draws a full-screen triangle pass. */
export function drawFullscreenPass(gl, passPrograms, currentId, id) {
  if (!passPrograms.has(id)) {
    throw new CommandBufferError(`program ${id} is not a full-screen pass`);
  }
  if (id !== currentId) throw new CommandBufferError(`pass ${id} drawn while program ${currentId} is bound`);
  gl.bindVertexArray(null);
  gl.drawArrays(gl.TRIANGLES, 0, 3);
}

/** Uploads the PBR light array uniform on the currently bound program. */
export function setLightsUniform(gl, current, count, value) {
  if (!current) throw new CommandBufferError("lights set before any program");
  if (count > 0) gl.uniform4fv(current.lights, value);
  gl.uniform1i(current.lightCount, count);
}

/** Uploads or updates a 3D volume entry in `volumes` by id. */
export function upsertVolume(gl, volumes, id, width, height, depth, data, uploadVolumeTexture, repeat = false) {
  const old = volumes.get(id);
  if (old && old.width === width && old.height === height && old.depth === depth && Boolean(old.repeat) === Boolean(repeat)) {
    uploadVolumeTexture(gl, width, height, depth, data, old.tex, repeat);
    return;
  }
  if (old) gl.deleteTexture(old.tex);
  volumes.set(id, { tex: uploadVolumeTexture(gl, width, height, depth, data, null, repeat), width, height, depth, repeat: Boolean(repeat) });
}
