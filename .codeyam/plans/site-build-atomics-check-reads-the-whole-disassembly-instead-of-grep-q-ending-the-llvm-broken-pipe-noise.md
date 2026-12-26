---
title: "Site build atomics check reads the whole disassembly instead of grep -q, ending the LLVM broken-pipe noise"
mode: backend
createdAt: "2026-12-26T22:22:39Z"
source: manual
---

## Summary

Every site build prints `LLVM ERROR: IO failure on output stream: Broken pipe` just before `LTO check passed`. A reader scanning a red `site` log sees an LLVM error that is not the failure. The cause is the atomics check in `check_mt_bridges` (`scripts/build-site.sh:221`): `"$cmb_objdump" -d "$cmb_file" | grep -q 'memory\.atomic\.'`. `grep -q` exits on the first match and closes the pipe while `llvm-objdump` is still writing the disassembly, so llvm-objdump reports the broken pipe on stderr. The fix changes how the check reads the disassembly so that llvm-objdump always writes to completion. It keeps what the check means: fail when a `.mt.wasm` has no `memory.atomic.*` instructions. A repo rule then keeps the `| grep -q` shape out of the build scripts.

## Investigation

- **Quoted from CI run 51870783960, job `site` (160367333571), on `main`:**
  `2026-12-26T01:47:41.9417515Z LLVM ERROR: IO failure on output stream: Broken pipe`
  `2026-12-26T01:47:41.9649921Z LTO check passed: all shipped bridges stripped and opt-level = 3 SIMD floors met.`
  It appears once per build, in both attempts of that run, and the step still succeeds.
- **The offending line** is `scripts/build-site.sh:221`, inside `check_mt_bridges`, which runs once for each multithreaded bridge in `MT_BRIDGES`. A full `llvm-objdump -d` of a release `.mt.wasm` is large. The first `memory.atomic.` match comes early, `grep -q` exits, and llvm-objdump's next write fails. That is the LLVM ERROR line. It was introduced in 66f76f22 (fast-sim-9, multithreaded fluids).
- **The neighbouring checks in the same file already avoid this.** Both `-h` section checks (`scripts/build-site.sh:153` and `:217`) pipe into `awk '… END { exit !found }'`, which reads all of its input. The SIMD floor check (`scripts/build-site.sh:188`) uses `chf_ops="$("$chf_objdump" -d "$chf_file" | grep -cE '…' || true)"`, and `grep -c` also reads all of its input. Line 221 is the only `| grep -q` in any tracked `*.sh` in the repo (`git grep -n "| *grep -q" -- '*.sh'` returns that single line).
- **POSIX `sh` has no `pipefail`**, so today's `if ! objdump … | grep -q …` judges only grep's status. Under the current code, an llvm-objdump that prints an atomic opcode and then crashes would still pass. A switch to `grep -c` keeps the same exit semantics, and its count also covers the "printed nothing" failure path.
- Shell-shape rules already live in `repo-rules/src/shell_script_tests.rs` (for example `check_all_stages_and_browser_tests_partition_site_tests`), which is the natural home for the guard.

## Key Decisions

- **Count with `grep -c`, mirroring the SIMD floor check at line 188.** Use `cmb_atomics="$("$cmb_objdump" -d "$cmb_file" | grep -c 'memory\.atomic\.' || true)"`, then fail when `[ "${cmb_atomics:-0}" -eq 0 ]` with the existing error message. grep reads the whole stream, llvm-objdump never sees a closed pipe, and the file stays internally consistent: one idiom for every disassembly check.
- **Considered and declined:** redirecting `grep` (without `-q`) to `/dev/null`. It works, but it is a third idiom where two already exist. Also declined: capturing the disassembly to a `mktemp` file to keep llvm-objdump's exit status. That status is lost in the SIMD check too, and fixing that is not this plan's concern. A zero count already fails loudly.
- **Do not suppress stderr.** `2>/dev/null` on llvm-objdump would also hide real errors (a corrupt module, a missing file). The point is to stop producing the noise, not to hide the stream.
- **Guard the shape, not the tool.** The repo rule refuses `| grep -q` in tracked `scripts/*.sh`. The one existing case is this bug, and the rule's failure message names the `grep -c` / `awk … END` alternatives. No legitimate caller is excluded today.

## Implementation

### 1. Read the whole disassembly in the atomics check

**File**: `scripts/build-site.sh`

In `check_mt_bridges`, replace the `if ! "$cmb_objdump" -d "$cmb_file" | grep -q 'memory\.atomic\.'` test with the `grep -c` count described in Key Decisions. Keep the existing `ERROR: … contains no WebAssembly atomic instructions (expected wasm32-wasip1-threads build)` message and exit code verbatim.

### 2. Repo rule: no early-closing `grep -q` pipelines in build scripts

**File**: `repo-rules/src/shell_script_tests.rs`

Add a `#[test]` that walks tracked `scripts/*.sh` from `repo_root()` and fails on any non-comment line containing `| grep -q` (allowing whitespace around `|`). The failure message names each `file:line` and suggests `grep -c … || true` or `awk '… END { exit !found }'`. Give the test a `///` description comment, as the audit requires.

## Reused existing code

- The `grep -c … || true` idiom from the SIMD floor check in `scripts/build-site.sh:188`
- `repo_root` from `repo-rules/src/lib.rs` and the file-walking style of the existing tests in `repo-rules/src/shell_script_tests.rs`
- Nothing equivalent exists: no current repo rule inspects pipelines in shell scripts (surveyed `repo-rules/src/shell_script_tests.rs` and `repo-rules/src/repo_hygiene_tests.rs`)

## Reproduction Test

Static guard that pins the SIGPIPE shape. It is red today because of `scripts/build-site.sh:221`.

**Target**: `repo-rules/src/shell_script_tests.rs`. Run with `codeyam-editor editor refresh-tests --test build_scripts_never_pipe_into_grep_q`.

```rust
/// Build scripts must not pipe a producer into `grep -q`: grep exits on the
/// first match and closes the pipe, so a large producer such as
/// `llvm-objdump -d` dies with "LLVM ERROR: IO failure on output stream:
/// Broken pipe", which buries real failures in CI logs. Read the whole stream
/// instead (`grep -c … || true`, or `awk '… END { exit !found }'`).
#[test]
fn build_scripts_never_pipe_into_grep_q() {
    let root = repo_root();
    let mut offenders = Vec::new();
    for entry in fs::read_dir(root.join("scripts")).expect("scripts/ is readable") {
        let path = entry.expect("dir entry").path();
        if path.extension().and_then(|e| e.to_str()) != Some("sh") {
            continue;
        }
        let text = fs::read_to_string(&path).expect("script is readable");
        for (i, line) in text.lines().enumerate() {
            let code = line.trim_start();
            if code.starts_with('#') {
                continue;
            }
            let squashed: String = code.split_whitespace().collect::<Vec<_>>().join(" ");
            if squashed.contains("| grep -q") {
                offenders.push(format!("{}:{}", path.display(), i + 1));
            }
        }
    }
    assert!(
        offenders.is_empty(),
        "pipe into `grep -q` closes the producer early (SIGPIPE noise); use `grep -c … || true` or `awk '… END {{ exit !found }}'`: {offenders:?}"
    );
}
```

Status: PROPOSED. Confirm red at execution. The expected failure lists `scripts/build-site.sh:221`. The behavioural proof is the next `site` job log: `LTO check passed` with no `LLVM ERROR` line before it.

## Scenarios to Demonstrate

- A `site` job log on the fix branch: `LTO check passed …` with no `LLVM ERROR: IO failure on output stream: Broken pipe` line
- A deliberately non-threaded `.mt.wasm` (local only: build one bridge without `wasm32-wasip1-threads`), which still fails with the existing "contains no WebAssembly atomic instructions" error
- The new repo rule red on the current tree, naming `scripts/build-site.sh:221`, and green after step 1