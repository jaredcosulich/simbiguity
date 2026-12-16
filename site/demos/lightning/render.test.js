import assert from "node:assert/strict";
import { describe, it } from "node:test";

import { playThunderCue, StormAnimator } from "./animator.js";
import { resizeCanvas, thunderWaveStatus, Viewport3D, worldToCanvas } from "./render.js";

function makeMockApi() {
  let meshVer = 1;
  let texVer = 1;
  const commands = new Uint32Array([1, 2, 3]);
  return {
    bumpVersions() {
      meshVer += 1;
      texVer += 1;
    },
    cloudVolume: () => ({ size: 4, data: new Uint8Array(64) }),
    textureVersion: () => texVer,
    textureCount: () => 2,
    textureWidth: () => 8,
    textureHeight: () => 8,
    texturePixels: () => new Uint8Array(256),
    textureSrgb: (i) => i === 0,
    meshVersion: () => meshVer,
    meshCount: () => 2,
    meshVertices: () => new Float32Array(18),
    meshIndices: () => new Uint32Array([0, 1, 2]),
    meshSurface: () => new Float32Array(0),
    renderFrame: () => commands,
  };
}

function makeMockExec() {
  const calls = { volumes: 0, textures: 0, meshes: 0, executes: 0 };
  return {
    calls,
    uploadVolume() {
      calls.volumes += 1;
    },
    uploadTexture() {
      calls.textures += 1;
    },
    uploadMesh() {
      calls.meshes += 1;
    },
    execute() {
      calls.executes += 1;
    },
  };
}

describe("worldToCanvas", () => {
  // Maps world coordinates into padded canvas space with upward Y axis
  it("maps world coordinates into canvas space with +Y pointing upward", () => {
    const pad = { left: 20, right: 20, top: 10, bottom: 10 };
    const bot = worldToCanvas(0, 0, 100, 100, 240, 220, pad);
    const top = worldToCanvas(100, 100, 100, 100, 240, 220, pad);
    assert.equal(bot.scale, 2);
    assert.equal(bot.x, 20);
    assert.equal(bot.y, 210);
    assert.equal(top.x, 220);
    assert.equal(top.y, 10);
  });
});

describe("resizeCanvas", () => {
  // Resizes canvas backing store with DPR clamping and 960 px max width cap
  it("clamps backing buffer dimensions to 960 px width and 320x240 floor", () => {
    const hiRes = { clientWidth: 1000, clientHeight: 625, width: 0, height: 0 };
    const [w, h] = resizeCanvas(hiRes, 2);
    assert.equal(w, 960);
    assert.equal(h, 600);

    const tiny = { clientWidth: 100, clientHeight: 80, width: 0, height: 0 };
    const [tw, th] = resizeCanvas(tiny, 1);
    assert.equal(tw, 320);
    assert.equal(th, 240);
  });
});

describe("thunderWaveStatus", () => {
  // Formats approaching wavefront, rolling thunder overhead, and empty states
  it("reports advancing wavefront, rolling overhead, and clears after rumble", () => {
    assert.equal(thunderWaveStatus(-1, 3.0, 0.5), "");
    assert.equal(thunderWaveStatus(0.5, 0, 0.5), "");
    const advancing = thunderWaveStatus(1.0, 3.0, 0.6);
    assert.ok(advancing.includes("343 m"));
    assert.ok(advancing.includes("2.0 s"));
    assert.equal(thunderWaveStatus(3.1, 3.0, 0.6), "Thunder rolling overhead");
    assert.equal(thunderWaveStatus(4.5, 3.0, 0.6), "");
  });
});

describe("Viewport3D", () => {
  // Uploads cloud volume once, caches meshes/textures across versions, and re-uploads on reset
  it("syncs cloud volume, PBR textures, and meshes on demand and executes commands", () => {
    const canvas = { clientWidth: 640, clientHeight: 400, width: 0, height: 0 };
    const api = makeMockApi();
    const exec = makeMockExec();
    const vp = new Viewport3D(canvas, api, exec);

    vp.render(1);
    assert.equal(exec.calls.volumes, 1);
    assert.equal(exec.calls.textures, 2);
    assert.equal(exec.calls.meshes, 2);
    assert.equal(exec.calls.executes, 1);

    // Second frame with unchanged versions skips re-uploads.
    vp.render(1);
    assert.equal(exec.calls.volumes, 1);
    assert.equal(exec.calls.textures, 2);
    assert.equal(exec.calls.meshes, 2);
    assert.equal(exec.calls.executes, 2);

    // Version bump or reset triggers fresh uploads without re-uploading cloud volume.
    api.bumpVersions();
    vp.render(1);
    assert.equal(exec.calls.textures, 4);
    assert.equal(exec.calls.meshes, 4);

    vp.reset();
    vp.render(1);
    assert.equal(exec.calls.volumes, 1);
    assert.equal(exec.calls.textures, 6);
    assert.equal(exec.calls.meshes, 6);
  });
});

describe("playThunderCue", () => {
  // Schedules low-pass filtered Web Audio thunder rumble at currentTime + delayS and no-ops when unavailable
  it("schedules filtered thunder audio at delayS and no-ops without AudioContext", () => {
    assert.equal(playThunderCue(-1, 1.0, () => null), false);
    assert.equal(playThunderCue(1.5, 1.0, () => null), false);

    let startedAt = null;
    let stoppedAt = null;
    const mockCtx = {
      sampleRate: 8000,
      currentTime: 2.0,
      destination: {},
      resume: () => Promise.resolve(),
      createBuffer: (_ch, len) => ({ getChannelData: () => new Float32Array(len) }),
      createBufferSource: () => ({
        buffer: null,
        connect() {},
        start(t) {
          startedAt = t;
        },
        stop(t) {
          stoppedAt = t;
        },
      }),
      createBiquadFilter: () => ({ type: "", frequency: { value: 0 }, connect() {} }),
      createGain: () => ({ gain: { value: 0 }, connect() {} }),
    };

    const ok = playThunderCue(3.0, 1.2, () => mockCtx);
    assert.equal(ok, true);
    assert.equal(startedAt, 5.0);
    assert.ok(Math.abs(stoppedAt - 6.2) < 1e-6);
  });
});

describe("StormAnimator", () => {
  // Drives stepped-leader descent, return-stroke flash, thunder audio cue, and cloud drift ticks when idle
  it("animates return stroke decay, stops cleanly, and ticks cloud drift when idle", () => {
    let clock = 1000;
    const ticks = [];
    const statuses = [];
    const frames = new Map();
    let nextId = 1;
    const timers = new Map();
    const anim = new StormAnimator({
      onTick: (dt) => ticks.push(dt),
      onStatus: (s) => statuses.push(s),
      playThunder: () => true,
      isHidden: () => false,
      now: () => clock,
      requestFrame: (cb) => {
        const id = nextId++;
        frames.set(id, cb);
        return id;
      },
      cancelFrame: (id) => frames.delete(id),
      setTimer: (cb) => {
        const id = nextId++;
        timers.set(id, cb);
        return id;
      },
      clearTimer: (id) => timers.delete(id),
    });

    anim.startReturnStroke("storm", { thunderDelayS: 1.0, thunderDurationS: 0.4 });
    assert.equal(anim.isFlashing(), true);
    assert.equal(anim.lastLeaderStart, -0.16);
    assert.equal(anim.lastThunderCue, null);
    assert.ok(statuses[0].includes("Stepped leader"));

    // Frame during stepped-leader descent before contact.
    clock = 1060;
    const leaderCb = frames.values().next().value;
    frames.clear();
    leaderCb(clock);
    assert.equal(anim.lastThunderCue, null);

    // Frame after contact triggers thunder audio cue and wavefront status.
    clock = 1260;
    const postCb = frames.values().next().value;
    frames.clear();
    postCb(clock);
    assert.deepEqual(anim.lastThunderCue, { delayS: 1.0, durationS: 0.4 });
    assert.ok(statuses.at(-1).includes("Thunder wavefront"));

    // Past end of thunder window stops animation.
    clock = 3700;
    const endCb = frames.values().next().value;
    frames.clear();
    endCb(clock);
    assert.equal(anim.isFlashing(), false);
    assert.equal(statuses.at(-1), "");

    // Cloud drift ticks when idle and snapshot exists.
    anim.startCloudDrift(() => true);
    clock = 6200;
    const timerCb = timers.values().next().value;
    timers.clear();
    timerCb();
    assert.equal(ticks.length, 4);
    anim.dispose();
    assert.equal(timers.size, 0);
  });
});
