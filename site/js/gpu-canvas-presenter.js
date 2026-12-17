// gpu-canvas-presenter.js — Full-screen WebGPU canvas blitter presenting a
// compute-written `rgba8unorm` storage texture directly to a 2D `<canvas>`
// with zero CPU readback.

const BLIT_WGSL = /* wgsl */ `
  @group(0) @binding(0) var src_tex: texture_2d<f32>;
  @group(0) @binding(1) var src_samp: sampler;
  struct VsOut { @builtin(position) pos: vec4<f32>, @location(0) uv: vec2<f32> };
  @vertex fn vs(@builtin(vertex_index) vid: u32) -> VsOut {
    var pos = array<vec2<f32>, 3>(vec2<f32>(-1.0, -3.0), vec2<f32>(3.0, 1.0), vec2<f32>(-1.0, 1.0));
    var uv = array<vec2<f32>, 3>(vec2<f32>(0.0, 2.0), vec2<f32>(2.0, 0.0), vec2<f32>(0.0, 0.0));
    var o: VsOut;
    o.pos = vec4<f32>(pos[vid], 0.0, 1.0);
    o.uv = uv[vid];
    return o;
  }
  @fragment fn fs(in: VsOut) -> @location(0) vec4<f32> {
    return textureSample(src_tex, src_samp, in.uv);
  }
`;

/**
 * Full-screen WebGPU canvas blitter presenting a compute-written `rgba8unorm`
 * storage texture directly to a 2D `<canvas>` without any CPU readback.
 */
export class GpuCanvasPresenter {
  static async create(device, canvas, { gpu = globalThis.navigator?.gpu } = {}) {
    const context = canvas.getContext("webgpu");
    if (!context) throw new Error("Could not acquire WebGPU canvas context for 2D presenter");
    const format = gpu?.getPreferredCanvasFormat?.() ?? "bgra8unorm";
    context.configure({ device, format, alphaMode: "opaque" });

    const module = device.createShaderModule({ label: "sim-canvas-blit", code: BLIT_WGSL });
    const pipeline = device.createRenderPipeline({
      label: "sim-canvas-blit-pipe",
      layout: "auto",
      vertex: { module, entryPoint: "vs" },
      fragment: { module, entryPoint: "fs", targets: [{ format }] },
      primitive: { topology: "triangle-list" },
    });
    const sampler = device.createSampler({ magFilter: "linear", minFilter: "linear" });
    return new GpuCanvasPresenter(device, context, pipeline, sampler);
  }

  constructor(device, context, pipeline, sampler) {
    this.device = device;
    this.context = context;
    this.pipeline = pipeline;
    this.sampler = sampler;
    this.cachedView = null;
    this.cachedBg = null;
  }

  present(textureView) {
    if (textureView !== this.cachedView) {
      this.cachedView = textureView;
      this.cachedBg = this.device.createBindGroup({
        layout: this.pipeline.getBindGroupLayout(0),
        entries: [
          { binding: 0, resource: textureView },
          { binding: 1, resource: this.sampler },
        ],
      });
    }
    const enc = this.device.createCommandEncoder();
    const pass = enc.beginRenderPass({
      colorAttachments: [{
        view: this.context.getCurrentTexture().createView(),
        loadOp: "clear",
        storeOp: "store",
        clearValue: { r: 0, g: 0, b: 0, a: 1 },
      }],
    });
    pass.setPipeline(this.pipeline);
    pass.setBindGroup(0, this.cachedBg);
    pass.draw(3);
    pass.end();
    this.device.queue.submit([enc.finish()]);
  }

  destroy() {
    this.cachedView = null;
    this.cachedBg = null;
  }
}
