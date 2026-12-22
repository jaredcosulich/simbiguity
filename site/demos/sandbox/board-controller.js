// Pure/headless controller helpers for the Circuit Sandbox board.

/** Decodes the static UTF-8 output buffer from `simbiguity-circuits-view-wasm`. */
export function readOutBuffer(w) {
  const len = w.circuits_view_out_len();
  if (len <= 0) return "";
  const ptr = w.circuits_view_out_ptr();
  return new TextDecoder().decode(new Uint8Array(w.memory.buffer, ptr, len));
}

/** Seeds a clean 9 V battery + 9 V bulb closed loop when the sandbox opens without a share hash. */
export function seedStarterCircuit(w, handle) {
  w.circuits_view_sandbox_place(handle, 1, 0, 0, 90); // 9 V battery
  w.circuits_view_sandbox_place(handle, 3, 1, 0, 90); // 9 V 3 W bulb
  w.circuits_view_sandbox_place(handle, 4, 0, 0, 0);  // wire (0,0)->(1,0)
  w.circuits_view_sandbox_place(handle, 4, 0, 1, 0);  // wire (0,1)->(1,1)
}

/** Loads a share code from `hash` into `handle`, falling back to `seedStarterCircuit` if empty or invalid. */
export function loadInitialSandboxBoard(w, handle, hash) {
  if (typeof hash === "string" && hash.length > 1) {
    const code = hash.startsWith("#") ? hash.slice(1) : hash;
    const bytes = new TextEncoder().encode(code + "\0");
    const ptr = w.circuits_view_mem_alloc(bytes.length);
    new Uint8Array(w.memory.buffer, ptr, bytes.length).set(bytes);
    const status = w.circuits_view_sandbox_load_share(handle, ptr);
    w.circuits_view_mem_free(ptr, bytes.length);
    if (status >= 0) return "share";
  }
  seedStarterCircuit(w, handle);
  return "starter";
}

/** Computes bounded backing-store dimensions for the sandbox WebGL2 canvas. */
export function computeTargetCanvasSize(canvas, soft, devicePixelRatio = 1) {
  const dpr = soft ? 1 : Math.min(devicePixelRatio || 1, 2);
  const maxW = soft ? 640 : 1920;
  const rawW = canvas.clientWidth > 0 ? Math.round(canvas.clientWidth * dpr) : canvas.width;
  const rawH = canvas.clientHeight > 0 ? Math.round(canvas.clientHeight * dpr) : canvas.height;
  const scale = rawW > maxW ? maxW / rawW : 1;
  return {
    width: Math.max(1, Math.round(rawW * scale)),
    height: Math.max(1, Math.round(rawH * scale)),
  };
}

function readSandboxPartInfo(w, handle, cidPlus1, ptrs) {
  const k = w.circuits_view_sandbox_part_info(handle, cidPlus1, ptrs.v1, ptrs.voltage, ptrs.current);
  if (k <= 0) return null;
  const f64 = new Float64Array(w.memory.buffer);
  const hasCell = w.circuits_view_sandbox_part_cell(handle, cidPlus1, ptrs.x, ptrs.z);
  const i32 = new Int32Array(w.memory.buffer);
  const cell = hasCell > 0 ? { bx: i32[ptrs.x / 4], bz: i32[ptrs.z / 4] } : null;
  return {
    info: {
      kind: k,
      v1: f64[ptrs.v1 / 8],
      voltage: f64[ptrs.voltage / 8],
      current: f64[ptrs.current / 8],
    },
    cell,
  };
}

/**
 * Manages board sync, part inspection, toolbar actions, and canvas clicks
 * against a live `circuits_view` sandbox handle.
 */
export function createSandboxSession({
  w,
  handle,
  c3d,
  exec,
  errorEl = null,
  inspector = null,
  initialTool = { kind: 5, rotation: 90, mode: "place" },
  onShareUrl = null,
}) {
  let tool = { ...initialTool };
  let selectedCid = null;

  const ptrs = {
    x: w.circuits_view_mem_alloc(4),
    z: w.circuits_view_mem_alloc(4),
    v1: w.circuits_view_mem_alloc(8),
    voltage: w.circuits_view_mem_alloc(8),
    current: w.circuits_view_mem_alloc(8),
  };

  const syncBoard = () => {
    const camera = [25, 38, 8.5];
    c3d.setCamera(camera[0], camera[1], camera[2]);
    const uploadedMeshes = [];
    for (const m of c3d.meshes()) {
      exec.uploadMesh(m.id, m.vertices, m.indices);
      uploadedMeshes.push(m.id);
    }
    let issueText = "";
    if (errorEl) {
      const hasIssue = w.circuits_view_sandbox_issue_text(handle);
      issueText = hasIssue > 0 ? readOutBuffer(w) : "";
      errorEl.textContent = issueText;
    }
    return { camera, uploadedMeshes, issueText };
  };

  const readPartInfo = (cidPlus1) => readSandboxPartInfo(w, handle, cidPlus1, ptrs);

  const inspectCid = (cidPlus1) => {
    if (!inspector) return null;
    const res = cidPlus1 > 0 ? readPartInfo(cidPlus1) : null;
    if (!res) {
      selectedCid = null;
      inspector.showEmpty();
      return null;
    }
    selectedCid = cidPlus1;
    inspector.showPart(res.info, res.cell, {
      onValueChange: (val) => {
        if (!res.cell) return;
        w.circuits_view_sandbox_set_value(handle, res.cell.bx, res.cell.bz, val);
        syncBoard();
        inspectCid(selectedCid);
      },
      onRemove: () => {
        if (!res.cell) return;
        w.circuits_view_sandbox_remove(handle, res.cell.bx, res.cell.bz);
        syncBoard();
        inspectCid(0);
      },
    });
    return res;
  };

  const inspectFirstPart = () => {
    for (let cid = 1; cid <= 12; cid++) {
      const res = readPartInfo(cid);
      if (!res) break;
      if (res.info.kind !== 4) {
        return inspectCid(cid);
      }
    }
    return null;
  };

  const setTool = (next) => {
    tool = { ...tool, ...next };
  };

  const handleToolbarAction = (id) => {
    if (id === "btn-clear") {
      w.circuits_view_sandbox_reset(handle);
      syncBoard();
      inspectCid(0);
      return "Board cleared.";
    }
    if (id === "btn-undo") {
      w.circuits_view_sandbox_undo(handle);
      syncBoard();
      if (selectedCid) inspectCid(selectedCid);
      return "";
    }
    if (id === "btn-redo") {
      w.circuits_view_sandbox_redo(handle);
      syncBoard();
      if (selectedCid) inspectCid(selectedCid);
      return "";
    }
    if (id === "btn-share") {
      if (w.circuits_view_sandbox_share(handle) >= 0) {
        const code = readOutBuffer(w);
        onShareUrl?.(code);
        return `Share link updated in URL (#${code}).`;
      }
    }
    return null;
  };

  const handleBoardClick = (x, y, width, height) => {
    w.circuits_view_sandbox_pick_cell(handle, x, y, width, height, ptrs.x, ptrs.z);
    const i32 = new Int32Array(w.memory.buffer);
    const bx = i32[ptrs.x / 4];
    const bz = i32[ptrs.z / 4];

    if (tool.mode === "remove") {
      w.circuits_view_sandbox_remove(handle, bx, bz);
      syncBoard();
      inspectCid(0);
      return { action: "remove", bx, bz };
    }

    const hit = c3d.pick(x, y, width, height);
    if (hit > 0) {
      inspectCid(hit);
      return { action: "inspect", cid: hit, bx, bz };
    }
    w.circuits_view_sandbox_place(handle, tool.kind, bx, bz, tool.rotation);
    syncBoard();
    return { action: "place", kind: tool.kind, rotation: tool.rotation, bx, bz };
  };

  return {
    syncBoard,
    readPartInfo,
    inspectCid,
    inspectFirstPart,
    setTool,
    handleToolbarAction,
    handleBoardClick,
  };
}
