// Scene asset upload and initial camera/pose/upscaler helpers for flagship-room.

export function uploadSceneMeshes(exec, view) {
  for (const m of view.meshes()) {
    exec.uploadMesh(m.id, m.vertices, m.indices, m.surface, m.lightmapUvs);
  }
}

export function uploadSceneAssets(exec, view) {
  uploadSceneMeshes(exec, view);
  for (const t of view.textures()) {
    exec.uploadTexture(t.id, t.width, t.height, t.pixels, t.srgb);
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
  // Accumulate jittered temporal-upscaler frames into native-resolution history
  // so deep-linked `#scale=0.67` captures demonstrate full reconstructed detail.
  for (let i = 0; i < 16; i++) {
    exec.execute(view.frame(canvas.width, canvas.height));
  }
  onDone();
}
