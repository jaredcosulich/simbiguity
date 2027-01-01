import { test, mock } from "node:test";
import assert from "node:assert";
import fs from "node:fs";

// Verified test behavior
test("demo.js history.replaceState hash write", async () => {
    const elements = {};
    global.document = {
        querySelector: () => null,
        getElementById: (id) => {
            if (!elements[id]) {
                elements[id] = {
                    getContext: () => ({
                        // The glowing circuit is drawn in HDR, which needs
                        // float render targets: report the extension present
                        // and every framebuffer complete.
                        FRAMEBUFFER_COMPLETE: 36053,
                        getExtension: (name) => (name === "EXT_color_buffer_float" ? {} : null),
                        createTexture: () => ({}),
                        deleteTexture: () => {},
                        createFramebuffer: () => ({}),
                        createRenderbuffer: () => {},
                        bindFramebuffer: () => {},
                        bindRenderbuffer: () => {},
                        bindTexture: () => {},
                        texImage2D: () => {},
                        texImage3D: () => {},
                        texParameteri: () => {},
                        renderbufferStorage: () => {},
                        framebufferTexture2D: () => {},
                        framebufferTextureLayer: () => {},
                        framebufferRenderbuffer: () => {},
                        drawBuffers: () => {},
                        checkFramebufferStatus: () => 36053,
                        enable: () => {}, cullFace: () => {}, createShader: () => ({}),
                        shaderSource: () => {}, compileShader: () => {},
                        getShaderParameter: () => true, createProgram: () => ({}),
                        attachShader: () => {}, linkProgram: () => {},
                        getProgramParameter: () => true, getUniformLocation: () => ({}),
                        createVertexArray: () => {}, bindVertexArray: () => {},
                        createBuffer: () => {}, bindBuffer: () => {}, bufferData: () => {},
                        enableVertexAttribArray: () => {}, vertexAttribPointer: () => {},
                        disableVertexAttribArray: () => {}, vertexAttribDivisor: () => {},
                        drawElementsInstanced: () => {}, drawElements: () => {},
                        clearColor: () => {}, clear: () => {}, clearBufferfv: () => {}, viewport: () => {},
                        useProgram: () => {}, uniformMatrix4fv: () => {},
                        uniform4fv: () => {}, uniform1f: () => {}, uniform1i: () => {}, uniform2f: () => {},
                        disable: () => {}, blendFunc: () => {}, depthMask: () => {},
                        activeTexture: () => {}, drawArrays: () => {},
                        vertexAttrib2f: () => {}, vertexAttrib4f: () => {},
                        pixelStorei: () => {}, generateMipmap: () => {}
                    }),
                    clientWidth: 100, clientHeight: 100, value: '',
                    style: {}, addEventListener: () => {}, replaceChildren: () => {},
                    appendChild: () => {}
                };
            }
            return elements[id];
        },
        createElement: () => ({ style: {}, getContext: () => ({}) }),
        body: { prepend: () => {}, dataset: {} }
    };
    global.window = { devicePixelRatio: 1, addEventListener: () => {} };
    global.location = { hash: '#closed&v=10', pathname: '/demo', search: '' };
    global.history = { replaceState: mock.fn() };
    global.performance = { now: () => 0 };
    global.requestAnimationFrame = () => {};
    global.ResizeObserver = class { observe() {} };
    
    const originalFetch = global.fetch;
    global.fetch = async (url) => {
        const path = new URL(url).pathname;
        if (path.endsWith(".wasm")) {
            return new Response(fs.readFileSync(path), { headers: { "content-type": "application/wasm" } });
        }
        return new Response(fs.readFileSync(path, "utf-8"));
    };

    try {
        await import("../demos/circuit-3d/demo.js");
        // Wait for main() async WASM + shader initialization to wire the toggle handler.
        const deadline = Date.now() + 5000;
        while (typeof elements["toggle"]?.onclick !== "function" && Date.now() < deadline) {
            await new Promise(r => setTimeout(r, 20));
        }

        elements["toggle"].onclick();
        
        assert.strictEqual(global.history.replaceState.mock.callCount(), 1, "history.replaceState was called");
        const call = global.history.replaceState.mock.calls[0];
        assert.strictEqual(call.arguments[2], "/demo#v=10");
    } finally {
        global.fetch = originalFetch;
    }
});
