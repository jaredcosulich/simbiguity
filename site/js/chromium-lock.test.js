import { describe, it } from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";

import { withChromiumLock } from "../../scripts/browser-bench/chromium-lock.js";

describe("withChromiumLock", () => {
  // Rejects unknown lock modes and allows multiple shared readers concurrently while keeping exclusive writers mutually exclusive with readers.
  it("coordinates shared readers and exclusive writers without overlap", async () => {
    const lockDir = fs.mkdtempSync(path.join(os.tmpdir(), "chromium-lock-test-"));
    try {
      await assert.rejects(
        () => withChromiumLock("invalid", async () => {}),
        /unknown mode/,
      );

      let activeReaders = 0;
      let peakReaders = 0;
      const events = [];

      const r1 = withChromiumLock(
        "shared",
        async () => {
          activeReaders += 1;
          peakReaders = Math.max(peakReaders, activeReaders);
          events.push("r1-enter");
          await new Promise((r) => setTimeout(r, 80));
          events.push("r1-exit");
          activeReaders -= 1;
          return "r1";
        },
        { lockDir, pollMs: 10 },
      );

      const r2 = withChromiumLock(
        "shared",
        async () => {
          activeReaders += 1;
          peakReaders = Math.max(peakReaders, activeReaders);
          events.push("r2-enter");
          await new Promise((r) => setTimeout(r, 80));
          events.push("r2-exit");
          activeReaders -= 1;
          return "r2";
        },
        { lockDir, pollMs: 10 },
      );

      await new Promise((r) => setTimeout(r, 20));
      const w = withChromiumLock(
        "exclusive",
        async () => {
          assert.equal(activeReaders, 0, "exclusive writer must not overlap active readers");
          events.push("w-enter");
          await new Promise((r) => setTimeout(r, 40));
          events.push("w-exit");
          return "w";
        },
        { lockDir, pollMs: 10 },
      );

      const results = await Promise.all([r1, r2, w]);
      assert.deepEqual(results, ["r1", "r2", "w"]);
      assert.equal(peakReaders, 2, "shared readers should execute concurrently");
      const wEnter = events.indexOf("w-enter");
      assert.ok(wEnter > events.indexOf("r1-exit"), `writer entered before r1 exited: ${events}`);
      assert.ok(wEnter > events.indexOf("r2-exit"), `writer entered before r2 exited: ${events}`);
    } finally {
      fs.rmSync(lockDir, { recursive: true, force: true });
    }
  });

  // Reclaims dead-PID exclusive and shared lock files so crashed processes cannot wedge subsequent runs.
  it("reclaims stale dead-PID lock entries automatically", async () => {
    const lockDir = fs.mkdtempSync(path.join(os.tmpdir(), "chromium-lock-stale-"));
    try {
      const deadPid = 999_999_999;
      const excl = path.join(lockDir, "exclusive.lock");
      fs.mkdirSync(excl, { recursive: true });
      fs.writeFileSync(path.join(excl, "owner.pid"), `${deadPid} ${Date.now()}\n`);
      fs.writeFileSync(path.join(lockDir, `reader-${deadPid}-1.pid`), `${deadPid} ${Date.now()}\n`);

      const out = await withChromiumLock("exclusive", async () => "ok", {
        lockDir,
        pollMs: 10,
        timeoutMs: 2_000,
      });
      assert.equal(out, "ok");
      assert.equal(fs.existsSync(excl), false);
    } finally {
      fs.rmSync(lockDir, { recursive: true, force: true });
    }
  });
});
