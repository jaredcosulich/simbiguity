//! Starter demo page templates (`index.html`, `demo.js`, `demo.toml`) for
//! `cargo xtask new-engine <name>`.

use crate::new_engine::EngineSpec;
use crate::new_engine_templates::render;

/// Renders `site/demos/<name>/index.html`.
pub fn site_demo_index_html(spec: &EngineSpec) -> String {
    render(SITE_DEMO_INDEX_HTML, spec, "")
}

/// Renders `site/demos/<name>/demo.js`.
pub fn site_demo_js(spec: &EngineSpec) -> String {
    render(SITE_DEMO_JS, spec, "")
}

/// Renders `site/demos/<name>/demo.toml` with computed `order` and `manifest_order`.
pub fn site_demo_toml(spec: &EngineSpec, order: u32, manifest_order: u32) -> String {
    render(SITE_DEMO_TOML, spec, "")
        .replace("{{order}}", &order.to_string())
        .replace("{{manifest_order}}", &manifest_order.to_string())
}

const SITE_DEMO_INDEX_HTML: &str = r#"<!doctype html>
<html lang="en">
  <head>
    <meta charset="utf-8" />
    <meta name="viewport" content="width=device-width, initial-scale=1" />
    <title>{{title}} — simbiguity</title>
    <style>
      body {
        font-family: system-ui, -apple-system, sans-serif;
        margin: 0;
        padding: 1.5rem;
        background: #0f1419;
        color: #e6edf3;
      }
      main {
        max-width: 720px;
        margin: 0 auto;
      }
      canvas {
        display: block;
        width: 100%;
        height: 220px;
        background: #161d26;
        border: 1px solid #2b3644;
        border-radius: 8px;
      }
      .controls {
        display: flex;
        gap: 0.75rem;
        margin: 1rem 0;
      }
      button {
        padding: 0.5rem 1rem;
        border: 1px solid #3c4d63;
        border-radius: 6px;
        background: #1f2a37;
        color: #e6edf3;
        cursor: pointer;
      }
      pre {
        background: #161d26;
        padding: 0.75rem 1rem;
        border-radius: 6px;
        overflow-x: auto;
      }
    </style>
    <!-- simbiguity:preload:begin -->
    <!-- simbiguity:preload:end -->
  </head>
  <body>
    <main>
      <h1>{{title}}</h1>
      <p>{{blurb}}</p>
      <canvas id="view" width="680" height="220"></canvas>
      <div class="controls">
        <button id="step-btn" type="button">Step (+10)</button>
        <button id="reset-btn" type="button">Reset</button>
      </div>
      <pre id="readout">Loading WebAssembly bridge…</pre>
    </main>
    <script type="module" src="./demo.js"></script>
    <script type="module" src="../../js/sw-register.js"></script>
  </body>
</html>
"#;

const SITE_DEMO_JS: &str = r##"// demo.js — minimal 2D readout page for the {{title}} starter engine.

import { boot } from "../../js/boot.js";
import { markReadyAfterFirstFrame } from "../../js/frame-pacer.js";
import { load{{Name}} } from "../../js/engines/{{name}}.js";

async function main() {
  const canvas = document.getElementById("view");
  const ctx = canvas.getContext("2d");
  const readoutEl = document.getElementById("readout");
  const stepBtn = document.getElementById("step-btn");
  const resetBtn = document.getElementById("reset-btn");

  const api = await load{{Name}}(
    new URL("../../pkg/simbiguity_{{name}}_wasm.wasm", import.meta.url),
  );
  let sim = api.create(42);
  let history = [0];

  function draw() {
    const ro = sim.readouts();
    const fp = sim.fingerprint();
    if (ro) {
      history.push(ro.positionM);
      if (history.length > 120) history = history.slice(-120);
      readoutEl.textContent =
        `position = ${ro.positionM.toFixed(3)} m  |  t = ${ro.timeS.toFixed(2)} s  |  steps = ${ro.steps}  |  fp = ${fp}`;
    }

    const w = canvas.width;
    const h = canvas.height;
    ctx.clearRect(0, 0, w, h);
    ctx.strokeStyle = "#38bdf8";
    ctx.lineWidth = 2;
    ctx.beginPath();
    const maxVal = Math.max(10, ...history.map((v) => Math.abs(v)));
    history.forEach((v, i) => {
      const x = (i / Math.max(1, history.length - 1)) * (w - 40) + 20;
      const y = h / 2 - (v / maxVal) * (h * 0.38);
      if (i === 0) ctx.moveTo(x, y);
      else ctx.lineTo(x, y);
    });
    ctx.stroke();
  }

  stepBtn.addEventListener("click", () => {
    sim.step(10);
    draw();
  });

  resetBtn.addEventListener("click", () => {
    sim.free();
    sim = api.create(42);
    history = [0];
    draw();
  });

  sim.step(10);
  draw();
  markReadyAfterFirstFrame();
}

boot(main);
"##;

const SITE_DEMO_TOML: &str = r#"title = "{{title}}"
order = {{order}}
crates = ["simbiguity-{{name}}", "simbiguity-{{name}}-wasm"]
blurb = """
{{blurb}}
([`crates/simbiguity-{{name}}`](crates/simbiguity-{{name}});
bridge: [`crates/simbiguity-{{name}}-wasm`](crates/simbiguity-{{name}}-wasm)).
"""
manifest_order = {{manifest_order}}
manifest_title = "{{title}}"
capabilities = ["{{name}}.starter.particle"]
description = "{{blurb}}"

[interaction]
kind = "click:#step-btn"
"#;
