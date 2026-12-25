// wgpu-streamed-texture.js — Allocate-once WebGPU mipmapped texture streaming
// (`bc3`, `etc2`, `astc`, or `rgba8`) and `WebGPUExecutor` slot lifecycle helpers.

const TEX_USAGE_SAMPLE = () =>
  globalThis.GPUTextureUsage.TEXTURE_BINDING | globalThis.GPUTextureUsage.COPY_DST;

/** Maps a `.sbtex` format tag (`bc3`, `etc2`, `astc`) and sRGB flag to a WebGPU texture format. */
export function wgpuCompressedFormat(formatTag, srgb) {
  if (formatTag === "bc3") return srgb ? "bc3-rgba-unorm-srgb" : "bc3-rgba-unorm";
  if (formatTag === "etc2") return srgb ? "etc2-rgba8unorm-srgb" : "etc2-rgba8unorm";
  if (formatTag === "astc") return srgb ? "astc-4x4-unorm-srgb" : "astc-4x4-unorm";
  throw new Error(`Unsupported WebGPU compressed format tag: ${formatTag}`);
}

/**
 * Allocates a mipmapped WebGPU 2D texture once for coarse-to-fine streaming
 * (`bc3`, `etc2`, `astc`, or `rgba8`), with its initial view clamped to the
 * coarsest mip level until finer levels are written.
 */
export function allocateWgpuStreamedTexture(device, formatTag, srgb, topDim, levels) {
  const normFmt = formatTag || "rgba8";
  const dim = Math.max(4, topDim | 0);
  const mipLevelCount = Math.max(1, levels | 0);
  const format =
    normFmt === "rgba8"
      ? srgb
        ? "rgba8unorm-srgb"
        : "rgba8unorm"
      : wgpuCompressedFormat(normFmt, srgb);
  const texture = device.createTexture({
    size: [dim, dim, 1],
    mipLevelCount,
    format,
    usage: TEX_USAGE_SAMPLE(),
  });
  const coarsest = mipLevelCount - 1;
  const view = texture.createView({ baseMipLevel: coarsest, mipLevelCount: 1 });
  return {
    texture,
    view,
    width: dim,
    height: dim,
    srgb: Boolean(srgb),
    formatTag: normFmt,
    levels: mipLevelCount,
    streamed: true,
    baseMipLevel: mipLevelCount,
    viewBaseMipLevel: coarsest,
  };
}

/**
 * Writes one mip level into a texture allocated by `allocateWgpuStreamedTexture`
 * and updates its cached `GPUTextureView` whenever a finer level arrives.
 * Returns `true` when the view changed (requiring bind-group cache invalidation).
 */
export function writeWgpuStreamedLevel(device, entry, level, mip) {
  const lvl = Math.max(0, Math.min(entry.levels - 1, level | 0));
  if (entry.formatTag === "rgba8") {
    device.queue.writeTexture(
      { texture: entry.texture, mipLevel: lvl },
      mip.data,
      { bytesPerRow: mip.width * 4, rowsPerImage: mip.height },
      [mip.width, mip.height, 1],
    );
  } else {
    const bw = Math.max(1, Math.ceil(mip.width / 4));
    const bh = Math.max(1, Math.ceil(mip.height / 4));
    device.queue.writeTexture(
      { texture: entry.texture, mipLevel: lvl },
      mip.data,
      { bytesPerRow: bw * 16, rowsPerImage: bh },
      [bw * 4, bh * 4, 1],
    );
  }
  if (lvl < entry.baseMipLevel) {
    entry.baseMipLevel = lvl;
    entry.viewBaseMipLevel = lvl;
    entry.view = entry.texture.createView({
      baseMipLevel: lvl,
      mipLevelCount: entry.levels - lvl,
    });
    return true;
  }
  return false;
}

/** Allocates streamed WebGPU storage on `exec.textures[id]` unless already matching. */
export function allocateWgpuStreamedSlot(exec, id, formatTag, srgb, topDim, levels, replaceTex) {
  const existing = exec.textures.get(id);
  const normFmt = formatTag || "rgba8";
  const normDim = Math.max(4, topDim | 0);
  const normLevels = Math.max(1, levels | 0);
  if (
    existing?.streamed &&
    existing.formatTag === normFmt &&
    existing.srgb === Boolean(srgb) &&
    existing.width === normDim &&
    existing.levels === normLevels
  ) {
    return;
  }
  const entry = allocateWgpuStreamedTexture(exec.device, normFmt, srgb, normDim, normLevels);
  replaceTex(exec, id, entry);
}

/** Writes one mip level into streamed WebGPU slot `id`, invalidating bind groups when view changes. */
export function writeWgpuStreamedSlot(exec, id, level, mip, invalidateBindGroups) {
  const entry = exec.textures.get(id);
  if (!entry?.streamed) throw new Error(`streamed texture ${id} is not allocated`);
  if (writeWgpuStreamedLevel(exec.device, entry, level, mip)) {
    invalidateBindGroups(exec);
  }
}

/** Releases or shrinks streamed WebGPU slot `id` (`keepTopDim > 0` reallocates smaller). */
export function releaseWgpuStreamedSlot(exec, id, keepTopDim, replaceTex, invalidateBindGroups) {
  const existing = exec.textures.get(id);
  if (!existing) return;
  const keep = Math.max(0, keepTopDim | 0);
  if (keep > 0 && existing.streamed) {
    if (existing.width === keep) return;
    const levels = Math.max(1, Math.round(Math.log2(Math.max(4, keep) / 4)) + 1);
    const entry = allocateWgpuStreamedTexture(
      exec.device,
      existing.formatTag,
      existing.srgb,
      keep,
      levels,
    );
    replaceTex(exec, id, entry);
    return;
  }
  if (!existing.external) existing.texture?.destroy?.();
  exec.textures.delete(id);
  invalidateBindGroups(exec);
}
