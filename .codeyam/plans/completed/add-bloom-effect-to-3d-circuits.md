---
title: "Add bloom effect to 3D circuits"
mode: ui
createdAt: "2026-12-02T14:45:53Z"
source: manual
---

## Summary

Add a post-processing bloom effect to the custom WebGL2 renderer to make glowing bulbs, halos, and moving charges look far more realistic. We will use Multiple Render Targets (MRT) to extract emissive pixels during the main render pass, blur them, and composite them back onto the final image.

## Key Decisions

- **Bloom entirely in WebGL2Executor (JS)**: The Rust command buffer does not need to know about post-processing. `WebGL2Executor` will be updated to manage an offscreen Framebuffer, run the Rust commands into it, and then run a fixed blur + composite pass before presenting to the canvas.
- **Multiple Render Targets (MRT)**: We will update the existing fragment shaders (`lit.frag`, `glow.frag`, `instanced.frag`, `unlit.frag`) to output the main color to `layout(location = 0)` and the bloom threshold/emissive light to `layout(location = 1)`.
- **FBO resizing on Viewport commands**: The command buffer sends a `viewport` command every frame. We will detect size changes during execution to dynamically resize the offscreen FBOs.

## Implementation

### 1. Update fragment shaders for MRT

**File**: `site/js/shaders/lit.frag`

Update the shader to output two colors: `o_color` at `layout(location = 0)` and `o_emissive` at `layout(location = 1)`. Output the emissive component (from `u_emissive`) to `o_emissive`.

**File**: `site/js/shaders/glow.frag`

Update similarly to output its glowing color to both `o_color` and `o_emissive`.

**File**: `site/js/shaders/instanced.frag`

Update similarly, extracting its emissive component (which represents the charges/particles) to `o_emissive`.

**File**: `site/js/shaders/unlit.frag`

Update to support MRT. `o_emissive` can just be `vec4(0.0, 0.0, 0.0, 0.0)`.

### 2. Add post-processing shaders

**New file**: `site/js/shaders/fullscreen.vert`

A simple vertex shader that draws a fullscreen quad/triangle using `gl_VertexID`, requiring no VBO.

**New file**: `site/js/shaders/blur.frag`

A shader that samples a texture and performs a Gaussian blur. A uniform will control the blur direction (horizontal or vertical).

**New file**: `site/js/shaders/composite.frag`

A shader that samples the main color texture and the blurred emissive texture, and additively blends them to produce the final output.

### 3. Implement Bloom in WebGL2Executor

**File**: `site/js/webgl2-executor.js`

- Load the new post-processing shaders in `PROGRAMS` and compile them during `create()`.
- Add an MRT Framebuffer (main scene color + emissive color) and two ping-pong framebuffers for the blur passes.
- In `execute(words)`, intercept the `viewport` command to resize the framebuffers if the dimensions change.
- Before replaying the commands, bind the MRT Framebuffer so the scene renders offscreen.
- After replaying the commands, unbind the MRT Framebuffer. Bind the ping-pong FBOs and draw the fullscreen quad using `blur.frag` for a few iterations.
- Finally, bind the default framebuffer (canvas) and draw the fullscreen quad using `composite.frag`.

## Reused existing code

- `WebGL2Executor` from `site/js/webgl2-executor.js` (glossary entry: `WebGL2Executor`)