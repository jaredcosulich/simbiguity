// wgpu-resources.js — GPU resource allocation, uploads, render targets,
// neutral placeholders, and shared samplers for WebGPUExecutor.

import {
  MAX_SHADOWS,
  TARGET_GI_SCENE,
  TARGET_SCENE,
  TARGET_SHADOW,
  TARGET_SHADOW_CUBE,
} from "./command-decode.js";
import {
  alignBufferBytes,
  buildDefaultLightmapUvs,
  buildDefaultSurface,
  generateMipChain,
  packRgba16f,
} from "./wgpu-texture-pack.js";

const TEX_USAGE_SAMPLE = () =>
  globalThis.GPUTextureUsage.TEXTURE_BINDING |
  globalThis.GPUTextureUsage.COPY_DST |
  (globalThis.GPUTextureUsage.COPY_SRC ?? 0);
const TEX_USAGE_RENDER = () =>
  globalThis.GPUTextureUsage.RENDER_ATTACHMENT |
  globalThis.GPUTextureUsage.TEXTURE_BINDING |
  (globalThis.GPUTextureUsage.COPY_SRC ?? 0);

function createUploadedBuffer(device, typedArray, usage) {
  const byteLength = typedArray.byteLength;
  const size = alignBufferBytes(byteLength);
  const buf = device.createBuffer({ size, usage: usage | globalThis.GPUBufferUsage.COPY_DST });
  const bytes = new Uint8Array(typedArray.buffer, typedArray.byteOffset, byteLength);
  if (size === byteLength) {
    device.queue.writeBuffer(buf, 0, bytes);
  } else {
    const padded = new Uint8Array(size);
    padded.set(bytes);
    device.queue.writeBuffer(buf, 0, padded);
  }
  return buf;
}

/** Creates the 4 shared samplers bound in Group 0 for all WebGPU programs. */
export function createSharedSamplers(device) {
  return {
    linearRepeat: device.createSampler({
      magFilter: "linear",
      minFilter: "linear",
      mipmapFilter: "linear",
      addressModeU: "repeat",
      addressModeV: "repeat",
      maxAnisotropy: 8,
    }),
    linearClamp: device.createSampler({
      magFilter: "linear",
      minFilter: "linear",
      mipmapFilter: "nearest",
      addressModeU: "clamp-to-edge",
      addressModeV: "clamp-to-edge",
      addressModeW: "clamp-to-edge",
    }),
    nearestClamp: device.createSampler({
      magFilter: "nearest",
      minFilter: "nearest",
      mipmapFilter: "nearest",
      addressModeU: "clamp-to-edge",
      addressModeV: "clamp-to-edge",
      addressModeW: "clamp-to-edge",
    }),
    linearRepeat3d: device.createSampler({
      magFilter: "linear",
      minFilter: "linear",
      mipmapFilter: "nearest",
      addressModeU: "repeat",
      addressModeV: "repeat",
      addressModeW: "repeat",
    }),
  };
}

/** Creates GPU vertex/surface/lightmap/wear/skin/index buffers for one uploaded mesh. */
export function createWgpuMesh(
  device,
  vertices,
  indices,
  surface = null,
  lightmapUvs = null,
  skin = null,
  wear = null,
) {
  const U = globalThis.GPUBufferUsage;
  const vertexCount = Math.max(1, Math.floor(vertices.length / 6));
  const surfData = surface && surface.length > 0 ? surface : buildDefaultSurface(vertexCount);
  const lmData = lightmapUvs && lightmapUvs.length > 0 ? lightmapUvs : buildDefaultLightmapUvs(vertexCount);
  const wearData = wear && wear.length === vertexCount * 4 ? wear : new Uint8Array(vertexCount * 4);
  const idxData = indices instanceof Uint32Array ? indices : new Uint32Array(indices);
  return {
    vbo: createUploadedBuffer(device, vertices, U.VERTEX),
    sbo: createUploadedBuffer(device, surfData, U.VERTEX),
    lmbo: createUploadedBuffer(device, lmData, U.VERTEX),
    wearbo: createUploadedBuffer(device, wearData, U.VERTEX),
    skbo: skin && skin.length > 0 ? createUploadedBuffer(device, skin, U.VERTEX) : null,
    ibo: createUploadedBuffer(device, idxData, U.INDEX),
    floats: vertices.length,
    wearBytes: wearData.length,
    indexCount: idxData.length,
  };
}

/** Releases a mesh's GPU buffers safely. */
export function destroyWgpuMesh(mesh) {
  if (!mesh) return;
  mesh.vbo?.destroy?.();
  mesh.sbo?.destroy?.();
  mesh.lmbo?.destroy?.();
  mesh.wearbo?.destroy?.();
  mesh.skbo?.destroy?.();
  mesh.ibo?.destroy?.();
}

/** Updates a mesh's normalized RGBA8 wear vertex buffer in place when byte count matches. */
export function updateWgpuMeshWear(device, mesh, wear) {
  if (!mesh || !mesh.wearbo || !wear || wear.length !== mesh.wearBytes) return false;
  const bytes = wear instanceof Uint8Array
    ? wear
    : new Uint8Array(wear.buffer, wear.byteOffset, wear.byteLength);
  device.queue.writeBuffer(mesh.wearbo, 0, bytes);
  return true;
}

/** Updates a mesh's position+normal vertex buffer in place when float count matches. */
export function updateWgpuMesh(device, mesh, vertices) {
  if (vertices.length !== mesh.floats) return false;
  device.queue.writeBuffer(
    mesh.vbo,
    0,
    new Uint8Array(vertices.buffer, vertices.byteOffset, vertices.byteLength),
  );
  return true;
}

/** Uploads an RGBA8 or SRGB8_ALPHA8 2D texture with its full mipmap chain. */
export function createWgpuTexture(device, width, height, pixels, srgb) {
  const levels = generateMipChain(width, height, pixels, srgb);
  const texture = device.createTexture({
    size: [width, height, 1],
    mipLevelCount: levels.length,
    format: srgb ? "rgba8unorm-srgb" : "rgba8unorm",
    usage: TEX_USAGE_SAMPLE(),
  });
  for (let mip = 0; mip < levels.length; mip++) {
    const lvl = levels[mip];
    device.queue.writeTexture(
      { texture, mipLevel: mip },
      lvl.data,
      { bytesPerRow: lvl.width * 4, rowsPerImage: lvl.height },
      [lvl.width, lvl.height, 1],
    );
  }
  return { texture, view: texture.createView(), width, height, srgb: Boolean(srgb) };
}

/** Uploads an explicit uncompressed RGBA8/sRGB mip chain (finest at index 0). */
export function createWgpuMipChainTexture(device, mips, srgb) {
  const base = mips[0];
  const texture = device.createTexture({
    size: [base.width, base.height, 1],
    mipLevelCount: mips.length,
    format: srgb ? "rgba8unorm-srgb" : "rgba8unorm",
    usage: TEX_USAGE_SAMPLE(),
  });
  for (let mip = 0; mip < mips.length; mip++) {
    const lvl = mips[mip];
    device.queue.writeTexture(
      { texture, mipLevel: mip },
      lvl.data,
      { bytesPerRow: lvl.width * 4, rowsPerImage: lvl.height },
      [lvl.width, lvl.height, 1],
    );
  }
  return { texture, view: texture.createView(), width: base.width, height: base.height, srgb: Boolean(srgb) };
}

import { wgpuCompressedFormat } from "./wgpu-streamed-texture.js";

export {
  allocateWgpuStreamedTexture,
  wgpuCompressedFormat,
  writeWgpuStreamedLevel,
} from "./wgpu-streamed-texture.js";

/** Uploads a pre-compressed GPU mip chain (`bc3`, `etc2`, or `astc`, 4×4 blocks of 16 bytes). */
export function createWgpuCompressedTexture(device, mips, formatTag, srgb) {
  const base = mips[0];
  const format = wgpuCompressedFormat(formatTag, srgb);
  const texture = device.createTexture({
    size: [base.width, base.height, 1],
    mipLevelCount: mips.length,
    format,
    usage: TEX_USAGE_SAMPLE(),
  });
  for (let mip = 0; mip < mips.length; mip++) {
    const lvl = mips[mip];
    const bw = Math.max(1, Math.ceil(lvl.width / 4));
    const bh = Math.max(1, Math.ceil(lvl.height / 4));
    device.queue.writeTexture(
      { texture, mipLevel: mip },
      lvl.data,
      { bytesPerRow: bw * 16, rowsPerImage: bh },
      [bw * 4, bh * 4, 1],
    );
  }
  return { texture, view: texture.createView(), width: base.width, height: base.height, srgb: Boolean(srgb) };
}

/** Uploads or updates an R8 3D density volume texture. */
export function uploadWgpuVolume(device, width, height, depth, data, existing = null, repeat = false) {
  const bytes = data instanceof Uint8Array
    ? data
    : new Uint8Array(data.buffer, data.byteOffset, data.byteLength);
  const same = Boolean(
    existing &&
      !existing.external &&
      existing.width === width &&
      existing.height === height &&
      existing.depth === depth &&
      Boolean(existing.repeat) === Boolean(repeat),
  );
  let entry = existing;
  if (!same) {
    if (existing && !existing.external) existing.texture?.destroy?.();
    const texture = device.createTexture({
      size: [width, height, depth],
      dimension: "3d",
      format: "r8unorm",
      usage: TEX_USAGE_SAMPLE(),
    });
    entry = { texture, view: texture.createView({ dimension: "3d" }), width, height, depth, repeat: Boolean(repeat) };
  }
  device.queue.writeTexture(
    { texture: entry.texture },
    bytes,
    { bytesPerRow: width, rowsPerImage: height },
    [width, height, depth],
  );
  return entry;
}

/** Uploads or updates a 2D `rgba16float` texture directly from pre-packed binary16 `Uint16Array` words. */
export function uploadWgpuHalfFloat2d(device, width, height, halfPixels, existing = null) {
  const same = Boolean(
    existing && !existing.external && existing.halfFloat && existing.width === width && existing.height === height,
  );
  let entry = existing;
  if (!same) {
    if (existing && !existing.external) existing.texture?.destroy?.();
    const texture = device.createTexture({
      size: [width, height, 1],
      format: "rgba16float",
      usage: TEX_USAGE_SAMPLE(),
    });
    entry = { texture, view: texture.createView(), width, height, srgb: false, halfFloat: true };
  }
  device.queue.writeTexture(
    { texture: entry.texture },
    halfPixels,
    { bytesPerRow: width * 8, rowsPerImage: height },
    [width, height, 1],
  );
  return entry;
}

/** Uploads or updates a 2D `rgba16float` texture (probes, sky IBL, LTC/IES light LUT). */
export function uploadWgpuFloat2d(device, width, height, f32Texels, existing = null) {
  const half = packRgba16f(f32Texels);
  const same = Boolean(existing && existing.width === width && existing.height === height);
  let entry = existing;
  if (!same) {
    existing?.texture?.destroy?.();
    const texture = device.createTexture({
      size: [width, height, 1],
      format: "rgba16float",
      usage: TEX_USAGE_SAMPLE(),
    });
    entry = { texture, view: texture.createView(), width, height };
  }
  device.queue.writeTexture(
    { texture: entry.texture },
    half,
    { bytesPerRow: width * 8, rowsPerImage: height },
    [width, height, 1],
  );
  return entry;
}

/** Uploads or updates a `2d-array` `rgba16float` texture (baked per-light atlas). */
export function uploadWgpuFloat2dArray(device, width, height, layers, f32Texels, existing = null) {
  const half = packRgba16f(f32Texels);
  const same = Boolean(
    existing && existing.width === width && existing.height === height && existing.layers === layers,
  );
  let entry = existing;
  if (!same) {
    existing?.texture?.destroy?.();
    const texture = device.createTexture({
      size: [width, height, layers],
      format: "rgba16float",
      usage: TEX_USAGE_SAMPLE(),
    });
    entry = {
      texture,
      view: texture.createView({ dimension: "2d-array", baseArrayLayer: 0, arrayLayerCount: layers }),
      width,
      height,
      layers,
    };
  }
  device.queue.writeTexture(
    { texture: entry.texture },
    half,
    { bytesPerRow: width * 8, rowsPerImage: height },
    [width, height, layers],
  );
  return entry;
}

/** Uploads or updates a packed RGBA8 2D texture from `Uint32Array` words (terrain, grass). */
export function uploadWgpuPacked2d(device, width, height, words, existing = null) {
  const bytes = new Uint8Array(words.buffer, words.byteOffset, words.byteLength);
  const same = Boolean(existing && existing.width === width && existing.height === height);
  let entry = existing;
  if (!same) {
    existing?.texture?.destroy?.();
    const texture = device.createTexture({
      size: [width, height, 1],
      format: "rgba8unorm",
      usage: TEX_USAGE_SAMPLE(),
    });
    entry = { texture, view: texture.createView(), width, height };
  }
  device.queue.writeTexture(
    { texture: entry.texture },
    bytes,
    { bytesPerRow: width * 4, rowsPerImage: height },
    [width, height, 1],
  );
  return entry;
}

/** Uploads or updates a `size^3` 3D RGBA8 colour-grading LUT from `Uint32Array` words. */
export function uploadWgpuGradingLut3d(device, size, words, existing = null) {
  const bytes = new Uint8Array(words.buffer, words.byteOffset, words.byteLength);
  const same = Boolean(existing && existing.size === size);
  let entry = existing;
  if (!same) {
    existing?.texture?.destroy?.();
    const texture = device.createTexture({
      size: [size, size, size],
      dimension: "3d",
      format: "rgba8unorm",
      usage: TEX_USAGE_SAMPLE(),
    });
    entry = { texture, view: texture.createView({ dimension: "3d" }), size };
  }
  device.queue.writeTexture(
    { texture: entry.texture },
    bytes,
    { bytesPerRow: size * 4, rowsPerImage: size },
    [size, size, size],
  );
  return entry;
}

/** Allocates a WebGPU render target mirroring `gl-setup.js::createTarget` formats 0..4. */
export function createWgpuTarget(device, width, height, format) {
  const usage = TEX_USAGE_RENDER();
  if (format === TARGET_SHADOW || format === TARGET_SHADOW_CUBE) {
    const cube = format === TARGET_SHADOW_CUBE;
    const layers = cube ? 6 : MAX_SHADOWS;
    const colorTex = device.createTexture({ size: [width, height, layers], format: "r32float", usage });
    const depthTex = device.createTexture({
      size: [width, height, 1],
      format: "depth32float",
      usage: globalThis.GPUTextureUsage.RENDER_ATTACHMENT,
    });
    const sliceViews = Array.from({ length: layers }, (_, k) =>
      colorTex.createView({ dimension: "2d", baseArrayLayer: k, arrayLayerCount: 1 }),
    );
    const sampleView = colorTex.createView({
      dimension: cube ? "cube" : "2d-array",
      baseArrayLayer: 0,
      arrayLayerCount: layers,
    });
    return {
      format,
      width,
      height,
      cube,
      array: !cube,
      colorFormat: "r32float",
      colorCount: 1,
      hasDepth: true,
      textures: [colorTex, depthTex],
      attachments: [sampleView],
      sliceViews,
      sampleView,
      depthView: depthTex.createView(),
    };
  }

  const colorCount = format === TARGET_GI_SCENE ? 4 : format === TARGET_SCENE ? 2 : 1;
  const hasDepth = colorCount > 1;
  const textures = [];
  const colorViews = [];
  for (let k = 0; k < colorCount; k++) {
    const tex = device.createTexture({ size: [width, height, 1], format: "rgba16float", usage });
    textures.push(tex);
    colorViews.push(tex.createView());
  }
  let depthView = null;
  if (hasDepth) {
    const dTex = device.createTexture({ size: [width, height, 1], format: "depth32float", usage });
    textures.push(dTex);
    depthView = dTex.createView({ aspect: "depth-only" });
  }
  // Match WebGL2 attachment indices: 0=light, 1=glow, 2=depth, 3=surface, 4=indirect.
  const attachments = hasDepth
    ? [colorViews[0], colorViews[1], depthView, ...colorViews.slice(2)]
    : [colorViews[0]];
  return {
    format,
    width,
    height,
    cube: false,
    array: false,
    colorFormat: "rgba16float",
    colorCount,
    hasDepth,
    textures,
    attachments,
    colorViews,
    depthView,
  };
}

/** Destroys every GPU texture owned by a WebGPU render target. */
export function deleteWgpuTarget(target) {
  if (!target) return;
  for (const t of target.textures) t?.destroy?.();
}

/** Creates 1x1 placeholder textures so unbound slots always hold valid views. */
export function createNeutralResources(device) {
  const whiteSrgb = createWgpuTexture(device, 1, 1, new Uint8Array([255, 255, 255, 255]), true);
  const whiteLin = createWgpuTexture(device, 1, 1, new Uint8Array([255, 255, 255, 255]), false);
  const flatNormal = createWgpuTexture(device, 1, 1, new Uint8Array([128, 128, 255, 255]), false);
  const zeroFloat2d = uploadWgpuFloat2d(device, 1, 1, new Float32Array(4));
  const zeroFloat2dArray = uploadWgpuFloat2dArray(device, 1, 1, 1, new Float32Array(4));
  const zeroVolume3d = uploadWgpuVolume(device, 1, 1, 1, new Uint8Array([0]), null, false);
  const identityLut3d = uploadWgpuGradingLut3d(device, 1, new Uint32Array([0xff000000]));
  const neutralCloudDetail3d = uploadWgpuGradingLut3d(device, 1, new Uint32Array([0x80808080]));

  const far4 = new Float32Array([1e30, 1e30, 1e30, 1e30]);
  const shadowArrayTex = device.createTexture({
    size: [1, 1, MAX_SHADOWS],
    format: "r32float",
    usage: TEX_USAGE_SAMPLE(),
  });
  device.queue.writeTexture({ texture: shadowArrayTex }, far4, { bytesPerRow: 4, rowsPerImage: 1 }, [1, 1, MAX_SHADOWS]);
  const shadowArray = {
    texture: shadowArrayTex,
    view: shadowArrayTex.createView({ dimension: "2d-array", baseArrayLayer: 0, arrayLayerCount: MAX_SHADOWS }),
  };

  const far6 = new Float32Array([1e30, 1e30, 1e30, 1e30, 1e30, 1e30]);
  const shadowCubeTex = device.createTexture({
    size: [1, 1, 6],
    format: "r32float",
    usage: TEX_USAGE_SAMPLE(),
  });
  device.queue.writeTexture({ texture: shadowCubeTex }, far6, { bytesPerRow: 4, rowsPerImage: 1 }, [1, 1, 6]);
  const shadowCube = {
    texture: shadowCubeTex,
    view: shadowCubeTex.createView({ dimension: "cube", baseArrayLayer: 0, arrayLayerCount: 6 }),
  };

  const depthOneTex = device.createTexture({
    size: [1, 1, 1],
    format: "r32float",
    usage: TEX_USAGE_SAMPLE(),
  });
  device.queue.writeTexture({ texture: depthOneTex }, new Float32Array([1.0]), { bytesPerRow: 4, rowsPerImage: 1 }, [1, 1, 1]);
  const depthOne = { texture: depthOneTex, view: depthOneTex.createView() };

  return {
    neutral: [whiteSrgb, whiteLin, flatNormal],
    whiteLin,
    zeroFloat2d,
    zeroFloat2dArray,
    zeroVolume3d,
    identityLut3d,
    neutralCloudDetail3d,
    shadowArray,
    shadowCube,
    depthOne,
    destroy() {
      for (const e of [
        whiteSrgb, whiteLin, flatNormal, zeroFloat2d, zeroFloat2dArray,
        zeroVolume3d, identityLut3d, neutralCloudDetail3d, shadowArray, shadowCube, depthOne,
      ]) {
        e.texture?.destroy?.();
      }
    },
  };
}
