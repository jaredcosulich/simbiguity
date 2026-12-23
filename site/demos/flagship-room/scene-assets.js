// Scene asset upload and initial camera/pose/upscaler helpers for flagship-room.

export function uploadSceneMeshes(exec, view) {
  const meshes = view.meshes();
  if (meshes && typeof meshes.then === "function") {
    return meshes.then((list) => {
      for (const m of list) {
        exec.uploadMesh(m.id, m.vertices, m.indices, m.surface, m.lightmapUvs, null, m.wear ?? null);
      }
    });
  }
  for (const m of meshes) {
    exec.uploadMesh(m.id, m.vertices, m.indices, m.surface, m.lightmapUvs, null, m.wear ?? null);
  }
}

/** Updates only the per-vertex RGBA8 wear streams on `exec` (fast slider path). */
export function uploadSceneMeshWears(exec, view, precomputedWears = null) {
  const apply = (list) => {
    if (!Array.isArray(list)) return;
    for (const m of list) {
      if (m.wear && typeof exec.updateMeshWear === "function") {
        exec.updateMeshWear(m.id, m.wear);
      }
    }
  };
  if (Array.isArray(precomputedWears)) {
    apply(precomputedWears);
    return;
  }
  if (typeof view.meshWears !== "function") {
    return uploadSceneMeshes(exec, view);
  }
  const wears = view.meshWears();
  if (wears && typeof wears.then === "function") {
    return wears.then(apply);
  }
  apply(wears);
}

export function uploadSceneAssets(exec, view) {
  const meshRes = uploadSceneMeshes(exec, view);
  const texRes = view.textures();
  if ((meshRes && typeof meshRes.then === "function") || (texRes && typeof texRes.then === "function")) {
    return Promise.all([meshRes, texRes]).then(([, list]) => {
      for (const t of list) {
        exec.uploadTexture(t.id, t.width, t.height, t.pixels, t.srgb);
      }
    });
  }
  for (const t of texRes) {
    exec.uploadTexture(t.id, t.width, t.height, t.pixels, t.srgb);
  }
}

/**
 * Uploads pre-built meshes and textures to `exec`, yielding to the browser
 * event loop whenever a slice exceeds `budgetMs` so no single upload task
 * blocks the main thread during cold load.
 */
export async function uploadAssetsTimeSliced(
  exec,
  meshes,
  textures = null,
  {
    budgetMs = 14,
    nowMs = () => performance.now(),
    yieldTask = () => new Promise((r) => setTimeout(r, 0)),
  } = {},
) {
  let sliceStart = nowMs();
  if (Array.isArray(meshes)) {
    for (const m of meshes) {
      exec.uploadMesh(m.id, m.vertices, m.indices, m.surface, m.lightmapUvs, null, m.wear ?? null);
      if (nowMs() - sliceStart >= budgetMs) {
        await yieldTask();
        sliceStart = nowMs();
      }
    }
  }
  if (Array.isArray(textures)) {
    for (const t of textures) {
      exec.uploadTexture(t.id, t.width, t.height, t.pixels, t.srgb);
      if (nowMs() - sliceStart >= budgetMs) {
        await yieldTask();
        sliceStart = nowMs();
      }
    }
  }
}

export function advanceInitialCurtain(view, state) {
  if (state.t <= 0 || (state.mode !== "room" && state.mode !== "reflections")) return;
  let rem = state.t;
  while (rem > 0) {
    const dt = Math.min(rem, 0.05);
    view.step(0, 0, dt);
    rem -= dt;
  }
}

export function applyInitialCameraPose(view, state, pose) {
  if (state.mode !== "room" && state.mode !== "reflections") return;
  if (pose.fwd !== 0 || pose.str !== 0) {
    const walkSpeed = 2.6;
    const dist = Math.hypot(pose.fwd, pose.str);
    const totalT = dist / walkSpeed;
    const fwdAxis = pose.fwd / dist;
    const strAxis = pose.str / dist;
    let rem = totalT;
    while (rem > 0) {
      const dt = Math.min(rem, 0.05);
      view.step(fwdAxis, strAxis, dt);
      rem -= dt;
    }
  }
  if (pose.yaw !== 0 || pose.pitch !== 0) {
    view.look((pose.yaw * Math.PI) / 180, (pose.pitch * Math.PI) / 180);
  }
}

export function warmUpscalerHistory(exec, view, canvas, lockedScale, onDone) {
  if (lockedScale === null) return;
  if (view?.isWorker) {
    return (async () => {
      for (let i = 0; i < 16; i++) {
        const words = await view.frame(canvas.width, canvas.height);
        if (typeof exec.executePaced === "function") await exec.executePaced(words);
        else exec.execute(words);
      }
      onDone();
    })();
  }
  // Accumulate jittered temporal-upscaler frames into native-resolution history
  // so deep-linked `#scale=0.67` captures demonstrate full reconstructed detail.
  for (let i = 0; i < 16; i++) {
    exec.execute(view.frame(canvas.width, canvas.height));
  }
  onDone();
}

/**
 * Replays a short sequence of rendered walking / turning frames so deep-linked
 * in-motion scenarios capture genuine live TAA history and velocity feedback.
 */
export function replayMotionFrames(exec, view, canvas, motion, alreadyWarmed, onDone) {
  if (!motion || !motion.frames) return;
  const yawRad = (motion.yawDeg * Math.PI) / 180;
  // Frame 0 was already rendered by boot; render one additional still frame
  // when history wasn't pre-warmed so frame 1 of motion reprojects valid history.
  const warmupCount = alreadyWarmed ? 0 : 1;
  const runStep = (doMove) => {
    if (doMove) {
      if (motion.fwd !== 0 || motion.str !== 0) {
        view.step(motion.fwd, motion.str, motion.dt);
      }
      if (yawRad !== 0) {
        view.look(yawRad, 0);
      }
    }
  };
  if (view?.isWorker) {
    return (async () => {
      for (let i = 0; i < warmupCount; i++) {
        const words = await view.frame(canvas.width, canvas.height);
        if (typeof exec.executePaced === "function") await exec.executePaced(words);
        else exec.execute(words);
      }
      for (let i = 0; i < motion.frames; i++) {
        runStep(true);
        const words = await view.frame(canvas.width, canvas.height);
        if (typeof exec.executePaced === "function") await exec.executePaced(words);
        else exec.execute(words);
      }
      onDone();
    })();
  }
  for (let i = 0; i < warmupCount; i++) {
    exec.execute(view.frame(canvas.width, canvas.height));
  }
  for (let i = 0; i < motion.frames; i++) {
    runStep(true);
    exec.execute(view.frame(canvas.width, canvas.height));
  }
  onDone();
}
