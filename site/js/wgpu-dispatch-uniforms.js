// wgpu-dispatch-uniforms.js — uniform, lights, light-spectra, and bone-palette
// dispatch helpers for `wgpu-dispatch.js` (word-stream and decoded-command paths).

import {
  CommandBufferError,
  LIGHT_SPECTRAL_STRIDE,
  LIGHT_STRIDE,
} from "./command-decode.js";
import {
  writeUniformBones,
  writeUniformBonesAt,
  writeUniformF32,
  writeUniformLightSpectra,
  writeUniformLightSpectraAt,
  writeUniformLights,
  writeUniformLightsAt,
  writeUniformMat4,
  writeUniformMat4At,
  writeUniformVec4,
  writeUniformVec4At,
} from "./wgpu-uniforms.js";

/** Dispatches word-stream uniform, light, light-spectra, and bone-palette opcodes; returns true when handled. */
export function dispatchWgpuUniformWord(exec, frame, op, words, f32, p, len, markUniformDirty) {
  const s = exec.state;
  switch (op) {
    case 4: // mat4
      if (s.currentId < 0) throw new CommandBufferError("uniform set before any program");
      markUniformDirty(frame, words[p], writeUniformMat4At(exec.uniformBank[s.currentId], words[p], f32, p + 1));
      return true;
    case 5: // vec4
      if (s.currentId < 0) throw new CommandBufferError("uniform set before any program");
      markUniformDirty(frame, words[p], writeUniformVec4At(exec.uniformBank[s.currentId], words[p], f32, p + 1));
      return true;
    case 6: // f32
      if (s.currentId < 0) throw new CommandBufferError("uniform set before any program");
      markUniformDirty(frame, words[p], writeUniformF32(exec.uniformBank[s.currentId], words[p], f32[p + 1]));
      return true;
    case 13: // lights
      if (s.currentId < 0) throw new CommandBufferError("lights set before any program");
      if (writeUniformLightsAt(exec.uniformBank[s.currentId], len / LIGHT_STRIDE, f32, p)) {
        frame.passDirty = true;
      }
      return true;
    case 51: // lightSpectra
      if (s.currentId < 0) throw new CommandBufferError("light spectra set before any program");
      if (writeUniformLightSpectraAt(exec.uniformBank[s.currentId], len / LIGHT_SPECTRAL_STRIDE, f32, p)) {
        frame.passDirty = true;
      }
      return true;
    case 42: // bonePalette
      if (s.currentId < 0) throw new CommandBufferError("bone palette set before any program");
      exec.state.bonePalette = f32.subarray(p, p + len);
      if (writeUniformBonesAt(exec.uniformBank[s.currentId], len / 16, f32, p)) {
        frame.passDirty = true;
      }
      return true;
    default:
      return false;
  }
}

/** Dispatches decoded-command uniform, light, light-spectra, and bone-palette opcodes; returns true when handled. */
export function dispatchWgpuUniformCommand(exec, frame, c, markUniformDirty) {
  const s = exec.state;
  switch (c.op) {
    case "mat4":
      if (s.currentId < 0) throw new CommandBufferError("uniform set before any program");
      markUniformDirty(frame, c.slot, writeUniformMat4(exec.uniformBank[s.currentId], c.slot, c.value));
      return true;
    case "vec4":
      if (s.currentId < 0) throw new CommandBufferError("uniform set before any program");
      markUniformDirty(frame, c.slot, writeUniformVec4(exec.uniformBank[s.currentId], c.slot, c.value));
      return true;
    case "f32":
      if (s.currentId < 0) throw new CommandBufferError("uniform set before any program");
      markUniformDirty(frame, c.slot, writeUniformF32(exec.uniformBank[s.currentId], c.slot, c.value));
      return true;
    case "lights":
      if (s.currentId < 0) throw new CommandBufferError("lights set before any program");
      if (writeUniformLights(exec.uniformBank[s.currentId], c.count, c.value)) {
        frame.passDirty = true;
      }
      return true;
    case "lightSpectra":
      if (s.currentId < 0) throw new CommandBufferError("light spectra set before any program");
      if (writeUniformLightSpectra(exec.uniformBank[s.currentId], c.count, c.value)) {
        frame.passDirty = true;
      }
      return true;
    case "bonePalette":
      if (s.currentId < 0) throw new CommandBufferError("bone palette set before any program");
      exec.state.bonePalette = c.matrices;
      if (writeUniformBones(exec.uniformBank[s.currentId], c.matrices)) {
        frame.passDirty = true;
      }
      return true;
    default:
      return false;
  }
}
