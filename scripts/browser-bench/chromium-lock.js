// Cross-process reader-writer file lock coordinating headless Chromium runs.
//
// Visual/shader parity tests take a `"shared"` lock so they still run in
// parallel with each other. Timing/repeatability benchmarks take an
// `"exclusive"` lock so no sibling SwiftShader Chromium processes contend for
// CPU cores during measurement. Dead PIDs and abandoned locks are reclaimed.

import { AsyncLocalStorage } from "node:async_hooks";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";

const DEFAULT_LOCK_DIR = path.join(os.tmpdir(), "simbiguity-chromium-rwlock");
const DEFAULT_POLL_MS = 50;
const DEFAULT_TIMEOUT_MS = 1_800_000;
const DEFAULT_STALE_MS = 1_800_000;
const INIT_GRACE_MS = 2_000;

const lockContext = new AsyncLocalStorage();
let readerSeq = 0;

function sleep(ms) {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

function isPidAlive(pid) {
  if (!Number.isInteger(pid) || pid <= 0) return false;
  try {
    process.kill(pid, 0);
    return true;
  } catch (err) {
    return err?.code === "EPERM";
  }
}

function parseOwnerFile(filePath) {
  try {
    const raw = fs.readFileSync(filePath, "utf8").trim();
    const [pidStr, tsStr] = raw.split(/\s+/);
    const pid = Number.parseInt(pidStr, 10);
    const ts = Number.parseInt(tsStr, 10);
    return { pid, ts };
  } catch {
    return null;
  }
}

function isOwnerStale(owner, staleMs, now) {
  if (!owner || !Number.isInteger(owner.pid) || owner.pid <= 0) return true;
  if (!isPidAlive(owner.pid)) return true;
  if (Number.isFinite(owner.ts) && now - owner.ts > staleMs) return true;
  return false;
}

function reclaimStaleExclusive(exclusiveDir, staleMs) {
  let stat;
  try {
    stat = fs.statSync(exclusiveDir);
  } catch {
    return;
  }
  const now = Date.now();
  const owner = parseOwnerFile(path.join(exclusiveDir, "owner.pid"));
  if (!owner) {
    if (now - stat.mtimeMs > INIT_GRACE_MS) {
      fs.rmSync(exclusiveDir, { recursive: true, force: true });
    }
    return;
  }
  if (isOwnerStale(owner, staleMs, now)) {
    fs.rmSync(exclusiveDir, { recursive: true, force: true });
  }
}

function hasLiveReaders(lockDir, staleMs) {
  let entries;
  try {
    entries = fs.readdirSync(lockDir);
  } catch {
    return false;
  }
  const now = Date.now();
  let live = false;
  for (const name of entries) {
    if (!name.startsWith("reader-") || !name.endsWith(".pid")) continue;
    const full = path.join(lockDir, name);
    const owner = parseOwnerFile(full);
    if (isOwnerStale(owner, staleMs, now)) {
      fs.rmSync(full, { force: true });
    } else {
      live = true;
    }
  }
  return live;
}

async function acquireExclusive(lockDir, { pollMs, timeoutMs, staleMs }) {
  fs.mkdirSync(lockDir, { recursive: true });
  const exclusiveDir = path.join(lockDir, "exclusive.lock");
  const deadline = Date.now() + timeoutMs;
  while (true) {
    // Wait for active shared readers to drain BEFORE creating exclusive.lock so
    // long-running sibling suites (200-430s) do not hold exclusive.lock closed
    // and stall unrelated short shared tests behind a convoy.
    if (hasLiveReaders(lockDir, staleMs)) {
      if (Date.now() >= deadline) {
        throw new Error(`Timed out waiting for shared Chromium readers to drain in ${lockDir}`);
      }
      await sleep(pollMs);
      continue;
    }
    try {
      fs.mkdirSync(exclusiveDir);
      fs.writeFileSync(path.join(exclusiveDir, "owner.pid"), `${process.pid} ${Date.now()}\n`);
    } catch (err) {
      if (err?.code !== "EEXIST") throw err;
      reclaimStaleExclusive(exclusiveDir, staleMs);
      if (Date.now() >= deadline) {
        throw new Error(`Timed out waiting for exclusive Chromium lock at ${exclusiveDir}`);
      }
      await sleep(pollMs);
      continue;
    }
    // Re-check after publishing exclusive.lock in case a reader raced in; if so,
    // yield exclusive.lock immediately rather than stalling subsequent readers.
    if (!hasLiveReaders(lockDir, staleMs)) {
      return () => {
        fs.rmSync(exclusiveDir, { recursive: true, force: true });
      };
    }
    fs.rmSync(exclusiveDir, { recursive: true, force: true });
    if (Date.now() >= deadline) {
      throw new Error(`Timed out waiting for shared Chromium readers to drain in ${lockDir}`);
    }
    await sleep(pollMs);
  }
}

async function acquireShared(lockDir, { pollMs, timeoutMs, staleMs }) {
  fs.mkdirSync(lockDir, { recursive: true });
  const exclusiveDir = path.join(lockDir, "exclusive.lock");
  const readerPath = path.join(
    lockDir,
    `reader-${process.pid}-${++readerSeq}-${Math.random().toString(36).slice(2, 8)}.pid`,
  );
  const deadline = Date.now() + timeoutMs;
  while (true) {
    reclaimStaleExclusive(exclusiveDir, staleMs);
    if (!fs.existsSync(exclusiveDir)) {
      fs.writeFileSync(readerPath, `${process.pid} ${Date.now()}\n`);
      if (!fs.existsSync(exclusiveDir)) {
        return () => {
          fs.rmSync(readerPath, { force: true });
        };
      }
      fs.rmSync(readerPath, { force: true });
    }
    if (Date.now() >= deadline) {
      throw new Error(`Timed out waiting for shared Chromium lock in ${lockDir}`);
    }
    await sleep(pollMs);
  }
}

/**
 * Acquires a `"shared"` or `"exclusive"` cross-process headless-Chromium lock
 * and returns a release callback. Prefer `withChromiumLock` for scoped usage.
 */
export async function acquireChromiumLock(mode, options = {}) {
  if (mode !== "shared" && mode !== "exclusive") {
    throw new Error(`withChromiumLock: unknown mode ${JSON.stringify(mode)}`);
  }
  const lockDir = options.lockDir || DEFAULT_LOCK_DIR;
  const cfg = {
    pollMs: options.pollMs ?? DEFAULT_POLL_MS,
    timeoutMs: options.timeoutMs ?? DEFAULT_TIMEOUT_MS,
    staleMs: options.staleMs ?? DEFAULT_STALE_MS,
  };
  return mode === "exclusive"
    ? acquireExclusive(lockDir, cfg)
    : acquireShared(lockDir, cfg);
}

/**
 * Runs `fn()` while holding either a `"shared"` or `"exclusive"` cross-process
 * headless-Chromium advisory lock so timing benchmarks do not contend with
 * sibling SwiftShader browsers. Re-entrant within the same async execution
 * chain so callers holding `"exclusive"` can invoke helpers that also lock.
 */
export async function withChromiumLock(mode, fn, options = {}) {
  if (mode !== "shared" && mode !== "exclusive") {
    throw new Error(`withChromiumLock: unknown mode ${JSON.stringify(mode)}`);
  }
  const lockDir = options.lockDir || DEFAULT_LOCK_DIR;
  const heldMap = lockContext.getStore();
  const held = heldMap?.get(lockDir);
  if (held === "exclusive" || (held === "shared" && mode === "shared")) {
    return fn();
  }
  if (held === "shared" && mode === "exclusive") {
    throw new Error(`withChromiumLock: cannot upgrade shared lock to exclusive in ${lockDir}`);
  }
  const release = await acquireChromiumLock(mode, options);
  const nextMap = new Map(heldMap);
  nextMap.set(lockDir, mode);
  try {
    return await lockContext.run(nextMap, fn);
  } finally {
    release();
  }
}
