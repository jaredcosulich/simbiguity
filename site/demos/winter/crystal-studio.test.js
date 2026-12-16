import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  createCrystalStudio,
  formatCrystalReadouts,
  formatPathSummary,
} from "./crystal-studio.js";

describe("formatPathSummary", () => {
  // Formats single-layer and multi-layer atmospheric fall trajectories with arrow separators.
  it("formats cloud layer trajectories cleanly", () => {
    assert.equal(
      formatPathSummary([
        { tempC: -2, supersat: 0.12, steps: 14 },
        { tempC: -15, supersat: 0.25, steps: 220 },
      ]),
      "L1: -2 °C, σ=0.12 (14) → L2: -15 °C, σ=0.25 (220)",
    );
    assert.equal(formatPathSummary([]), "");
  });
});

describe("formatCrystalReadouts", () => {
  // Formats Reiter and Gravner-Griffeath telemetry into readout text pairs.
  it("formats Reiter and Gravner-Griffeath crystal telemetry", () => {
    const reiter = formatCrystalReadouts(
      {
        model: "reiter",
        habit: "dendrite",
        step_count: 360,
        frozen_cells: 620,
        max_radius: 32,
        fill_ratio: 0.245,
        c_to_a_ratio: 0.14,
        symmetry_error: 0,
        temp_c: -15,
        supersaturation: 0.24,
        reiter_beta: 0.42,
        reiter_gamma: 0.001,
        gg_rho: 0.4,
        gg_beta: 1.15,
      },
      [{ tempC: -15, supersat: 0.24, steps: 360 }],
    );
    assert.equal(reiter["c-habit"], "Dendrite");
    assert.equal(reiter["c-model"], "Reiter (2005)");
    assert.equal(reiter["c-sym"], "0.000000 (exact 60°)");
    assert.equal(reiter["c-params"], "β=0.42, γ=0.0010");

    const gg = formatCrystalReadouts(
      {
        model: "gravner-griffeath",
        habit: "plate",
        step_count: 80,
        frozen_cells: 90,
        max_radius: 8,
        fill_ratio: 0.8,
        c_to_a_ratio: 0.22,
        symmetry_error: 1e-12,
        temp_c: -2,
        supersaturation: 0.12,
        reiter_beta: 0.9,
        reiter_gamma: 0.04,
        gg_rho: 0.82,
        gg_beta: 1.06,
      },
      [{ tempC: -2, supersat: 0.12, steps: 80 }],
    );
    assert.equal(gg["c-model"], "Gravner–Griffeath (2009)");
    assert.equal(gg["c-params"], "ρ=0.82, β=1.06");
    assert.ok(gg["c-sym"].includes("e-12"));
  });
});

describe("createCrystalStudio", () => {
  // Loads presets, updates readouts, handles +10 steps and regrow, and frees handles cleanly.
  it("loads presets drives step and regrow buttons and updates readouts", () => {
    const prevImageData = globalThis.ImageData;
    globalThis.ImageData = class {
      constructor(data, width, height) {
        this.data = data;
        this.width = width;
        this.height = height;
      }
    };

    try {
      const elements = new Map();
      const makeEl = (id, extra = {}) => {
        const listeners = new Map();
        const attrs = new Map();
        const el = {
          id,
          textContent: "",
          value: "",
          dataset: {},
          setAttribute: (k, v) => attrs.set(k, v),
          getAttribute: (k) => attrs.get(k),
          addEventListener: (type, fn) => listeners.set(type, fn),
          emit: (type, ev) => listeners.get(type)?.(ev),
          ...extra,
        };
        elements.set(id, el);
        return el;
      };

      let putImageCalls = 0;
      makeEl("crystal-view", {
        width: 2,
        height: 2,
        getContext: () => ({ putImageData: () => { putImageCalls += 1; } }),
      });
      makeEl("crystal-model");
      const stepBtn = makeEl("crystal-step");
      const regrowBtn = makeEl("crystal-regrow");
      makeEl("scene-title");
      makeEl("scene-blurb");
      for (const id of [
        "c-habit", "c-model", "c-steps", "c-cells", "c-fill",
        "c-ratio", "c-sym", "c-temp", "c-sup", "c-params", "c-path",
      ]) {
        makeEl(id);
      }

      const presetBtn = makeEl("btn-plate", { dataset: { crystalPreset: "plate" } });
      const doc = {
        getElementById: (id) => elements.get(id) || null,
        querySelectorAll: () => [presetBtn],
      };

      const log = [];
      const snowApi = {
        crystal: (opts) => {
          log.push(["create", opts.model]);
          return {
            growThrough: (layers) => log.push(["growThrough", layers.length]),
            step: (n) => log.push(["step", n]),
            render: (w, h) => new Uint8ClampedArray(w * h * 4),
            readouts: () => ({
              model: opts.model,
              habit: "plate",
              step_count: 24,
              frozen_cells: 61,
              max_radius: 5,
              fill_ratio: 0.72,
              c_to_a_ratio: 0.22,
              symmetry_error: 0,
              temp_c: -2,
              supersaturation: 0.12,
              reiter_beta: 0.9,
              reiter_gamma: 0.04,
              gg_rho: 0.8,
              gg_beta: 1.05,
            }),
            free: () => log.push(["free"]),
          };
        },
      };

      const stateChanges = [];
      const studio = createCrystalStudio(doc, snowApi, (next) => stateChanges.push(next));
      studio.loadState("plate", "reiter");
      assert.equal(elements.get("c-habit").textContent, "Plate");
      assert.equal(presetBtn.getAttribute("aria-pressed"), "true");
      assert.equal(putImageCalls, 1);

      stepBtn.emit("click");
      assert.ok(log.some((e) => e[0] === "step" && e[1] === 10));
      regrowBtn.emit("click");
      presetBtn.emit("click");
      assert.deepEqual(stateChanges, [{ preset: "plate" }]);

      studio.free();
      assert.ok(log.some((e) => e[0] === "free"));
    } finally {
      globalThis.ImageData = prevImageData;
    }
  });
});
