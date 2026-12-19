import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { withChromiumLock } from "../../scripts/browser-bench/chromium-lock.js";

const FNV_OFFSET_BASIS = 0xcbf29ce484222325n;
const FNV_PRIME = 0x100000001b3n;
const CANONICAL_NAN_BITS = 0x7ff8000000000000n;

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const REPO_ROOT = path.resolve(__dirname, "../..");
const CRATES_DIR = path.join(REPO_ROOT, "crates");
const PKG_DIR = path.join(REPO_ROOT, "site/pkg");

function fnv1aBytes(bytes, state = FNV_OFFSET_BASIS) {
    let hash = state;
    for (const b of bytes) {
        hash ^= BigInt(b);
        hash = BigInt.asUintN(64, hash * FNV_PRIME);
    }
    return hash;
}

function hashF64s(vals) {
    let hash = FNV_OFFSET_BASIS;
    const buf = new ArrayBuffer(8);
    const f64 = new Float64Array(buf);
    const u64 = new BigUint64Array(buf);
    const u8 = new Uint8Array(buf);

    for (const v of vals) {
        if (Number.isNaN(v)) {
            u64[0] = CANONICAL_NAN_BITS;
        } else {
            f64[0] = v;
        }
        hash = fnv1aBytes(u8, hash);
    }
    return hash.toString();
}

function stripComment(line) {
    let inQuotes = false;
    let escaped = false;
    for (let i = 0; i < line.length; i++) {
        const ch = line[i];
        if (inQuotes) {
            if (escaped) {
                escaped = false;
            } else if (ch === "\\") {
                escaped = true;
            } else if (ch === '"') {
                inQuotes = false;
            }
        } else if (ch === '"') {
            inQuotes = true;
        } else if (ch === "#") {
            return line.slice(0, i);
        }
    }
    return line;
}

function parseQuoted(raw, lineNo) {
    const trimmed = raw.trim();
    if (trimmed.length < 2 || !trimmed.startsWith('"') || !trimmed.endsWith('"')) {
        throw new Error(`line ${lineNo}: expected quoted string, got ${trimmed}`);
    }
    return JSON.parse(trimmed);
}

function parseUint(raw, key, lineNo) {
    const clean = raw.trim().replaceAll("_", "");
    if (!/^\d+$/.test(clean)) {
        throw new Error(`line ${lineNo}: invalid integer for ${key}: ${raw}`);
    }
    return Number(clean);
}

function parseGoldenToml(text) {
    let kind = "stateful";
    let reason = null;
    const cases = [];
    let current = null;

    const flush = () => {
        if (!current) return;
        for (const req of ["scenario", "seed", "steps", "k", "fingerprint", "what"]) {
            if (current[req] === undefined) {
                throw new Error(`missing \`${req}\` in [[case]]`);
            }
        }
        cases.push(current);
        current = null;
    };

    const lines = text.split(/\r?\n/);
    for (let i = 0; i < lines.length; i++) {
        const lineNo = i + 1;
        const line = stripComment(lines[i]).trim();
        if (!line) continue;
        if (line === "[[case]]") {
            flush();
            current = {};
            continue;
        }
        const eq = line.indexOf("=");
        if (eq < 0) {
            throw new Error(`line ${lineNo}: expected key = value, got ${line}`);
        }
        const key = line.slice(0, eq).trim();
        const val = line.slice(eq + 1).trim();
        if (!current) {
            if (key === "kind") kind = parseQuoted(val, lineNo);
            else if (key === "reason") reason = parseQuoted(val, lineNo);
            else throw new Error(`line ${lineNo}: unknown top-level key ${key}`);
        } else if (key === "scenario" || key === "seed" || key === "steps" || key === "k") {
            current[key] = parseUint(val, key, lineNo);
        } else if (key === "fingerprint") {
            const fpStr = parseQuoted(val, lineNo);
            if (!/^\d+$/.test(fpStr)) {
                throw new Error(`line ${lineNo}: invalid u64 fingerprint ${fpStr}`);
            }
            current.fingerprint = BigInt(fpStr);
        } else if (key === "what") {
            current.what = parseQuoted(val, lineNo);
        } else {
            throw new Error(`line ${lineNo}: unknown [[case]] key ${key}`);
        }
    }
    flush();

    if (cases.length === 0) {
        throw new Error("determinism.toml contains no [[case]] entries");
    }
    return { kind, reason, cases };
}

function discoverBridgeGoldens() {
    const entries = fs.readdirSync(CRATES_DIR, { withFileTypes: true });
    const bridges = [];
    for (const entry of entries) {
        if (!entry.isDirectory()) continue;
        if (!entry.name.startsWith("simbiguity-") || !entry.name.endsWith("-wasm")) continue;
        const middle = entry.name.slice("simbiguity-".length, -"-wasm".length);
        const engine = middle.replaceAll("-", "_");
        const tomlPath = path.join(CRATES_DIR, entry.name, "determinism.toml");
        bridges.push({
            crateName: entry.name,
            engine,
            wasmStem: `simbiguity_${engine}_wasm`,
            tomlPath,
        });
    }
    bridges.sort((a, b) => a.engine.localeCompare(b.engine));
    return bridges;
}

async function verifyBridgeBuild(bridge, buildLabel, wasmPath, cases) {
    const failures = [];
    if (!fs.existsSync(wasmPath)) {
        failures.push(
            `${bridge.engine} [${buildLabel}]: missing ${path.relative(REPO_ROOT, wasmPath)} — run scripts/build-site.sh`,
        );
        return failures;
    }
    const bytes = fs.readFileSync(wasmPath);
    const { instance } = await WebAssembly.instantiate(bytes, {});
    const exports = instance.exports;
    const probeFn = exports[`${bridge.engine}_det_probe`];
    const replayFn = exports[`${bridge.engine}_det_replay`];

    if (typeof probeFn !== "function") {
        failures.push(`${bridge.engine} [${buildLabel}]: missing export ${bridge.engine}_det_probe`);
        return failures;
    }
    if (typeof replayFn !== "function") {
        failures.push(`${bridge.engine} [${buildLabel}]: missing export ${bridge.engine}_det_replay`);
        return failures;
    }

    for (const c of cases) {
        if (c.fingerprint === 0n || c.fingerprint === FNV_OFFSET_BASIS) {
            failures.push(
                `${bridge.engine} [${buildLabel}] case "${c.what}": invalid placeholder golden ${c.fingerprint}`,
            );
            continue;
        }
        const got = BigInt.asUintN(64, probeFn(c.scenario, c.seed, c.steps));
        if (got !== c.fingerprint) {
            failures.push(
                `${bridge.engine} [${buildLabel}] case "${c.what}" (scenario=${c.scenario}, seed=${c.seed}, steps=${c.steps}): expected ${c.fingerprint}, got ${got}: if the physics change is intended, set fingerprint = "${got}" in crates/${bridge.crateName}/determinism.toml`,
            );
        }
        const expectedAfterK = BigInt.asUintN(64, probeFn(c.scenario, c.seed, c.steps + c.k));
        const replayed = BigInt.asUintN(64, replayFn(c.scenario, c.seed, c.steps, c.k));
        if (replayed === 0n || replayed !== expectedAfterK) {
            failures.push(
                `${bridge.engine} [${buildLabel}] case "${c.what}" replay (k=${c.k}): expected ${expectedAfterK}, got ${replayed}`,
            );
        }
    }
    return failures;
}

// Verifies JS FNV-1a vectors, canonical NaN handling, and distinct -0.0 match Rust.
test("JS hashF64s matches Rust FNV-1a vectors, canonical NaN, and distinct -0.0", () => {
    assert.strictEqual(hashF64s([]), "14695981039346656037");
    assert.strictEqual(fnv1aBytes(new TextEncoder().encode("a")).toString(), "12638187200555641996");
    assert.strictEqual(hashF64s([Number.NaN]), hashF64s([0 / 0]));
    assert.notStrictEqual(hashF64s([0.0]), hashF64s([-0.0]));
});

// Verifies every bridge's scalar and SIMD WASM builds match its committed determinism.toml goldens and replay checks.
test("wasm_matches_native_golden_for_every_bridge", async () => {
    await withChromiumLock("shared", async () => {
        const started = performance.now();
        const bridges = discoverBridgeGoldens();
        assert.ok(bridges.length > 0, "expected at least one bridge crate");

        const allFailures = [];
        for (const bridge of bridges) {
            if (!fs.existsSync(bridge.tomlPath)) {
                allFailures.push(`${bridge.engine}: missing crates/${bridge.crateName}/determinism.toml`);
                continue;
            }
            let parsed;
            try {
                parsed = parseGoldenToml(fs.readFileSync(bridge.tomlPath, "utf8"));
            } catch (err) {
                allFailures.push(`${bridge.engine}: invalid determinism.toml: ${err.message}`);
                continue;
            }

            const builds = [
                ["scalar", path.join(PKG_DIR, `${bridge.wasmStem}.wasm`)],
                ["simd", path.join(PKG_DIR, `${bridge.wasmStem}.simd.wasm`)],
            ];
            for (const [label, wasmPath] of builds) {
                const failures = await verifyBridgeBuild(bridge, label, wasmPath, parsed.cases);
                allFailures.push(...failures);
            }
        }

        const elapsedMs = Math.round(performance.now() - started);
        console.log(
            `determinism: verified ${bridges.length} bridges (scalar + simd) in ${elapsedMs} ms`,
        );
        assert.strictEqual(
            allFailures.length,
            0,
            `determinism mismatches across ${allFailures.length} check(s):\n${allFailures.join("\n")}`,
        );
    });
});

// Verifies mutating a golden fingerprint's last bit causes verification to fail.
test("determinism_golden_rejects_off_by_one", async () => {
    const bridges = discoverBridgeGoldens();
    const circuits = bridges.find((b) => b.engine === "circuits");
    assert.ok(circuits, "circuits bridge exists");
    const parsed = parseGoldenToml(fs.readFileSync(circuits.tomlPath, "utf8"));
    const mutated = parsed.cases.map((c, idx) =>
        idx === 0 ? { ...c, fingerprint: c.fingerprint ^ 1n } : c,
    );
    const failures = await verifyBridgeBuild(
        circuits,
        "scalar",
        path.join(PKG_DIR, `${circuits.wasmStem}.wasm`),
        mutated,
    );
    assert.ok(failures.length >= 1, "off-by-one golden edit must fail verification");
});
