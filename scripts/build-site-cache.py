#!/usr/bin/env python3
"""Incremental content-hashed build planner and stamp recorder for scripts/build-site.sh."""

import glob
import hashlib
import json
import os
import subprocess
import sys

SKIP_CRATE_DIRS = {"target", "tests", "examples", "benches", ".git"}

GLOBAL_INPUT_FILES = (
    "Cargo.toml",
    "Cargo.lock",
    "rust-toolchain.toml",
    "rust-toolchain",
    ".cargo/config.toml",
    ".cargo/config",
    "scripts/build-site.sh",
    "scripts/build-site-mt.sh",
    "scripts/build-site-cache.py",
)

BUDGET_SCRIPT_FILES = (
    "scripts/check-budgets.sh",
    "scripts/check-budget-allowances.sh",
    "scripts/check-release-baseline.awk",
)


def sha256_file(path):
    """Returns the lowercase hex SHA-256 digest of a file."""
    h = hashlib.sha256()
    with open(path, "rb") as fh:
        while True:
            chunk = fh.read(65536)
            if not chunk:
                break
            h.update(chunk)
    return h.hexdigest()


def hash_optional_files(h, paths):
    """Feeds presence-tagged digests for repo-relative file paths into `h`."""
    for rel in paths:
        h.update(rel.encode("utf-8"))
        h.update(b"\0")
        if os.path.isfile(rel):
            h.update(b"1")
            h.update(sha256_file(rel).encode("ascii"))
        else:
            h.update(b"0")
        h.update(b"\0")


def hash_crate_dir(cdir):
    """Digests all build-relevant files under `cdir`, skipping test/example/bench/target dirs."""
    h = hashlib.sha256()
    for walk_root, dirs, files in os.walk(cdir):
        dirs[:] = sorted(d for d in dirs if d not in SKIP_CRATE_DIRS)
        for fname in sorted(files):
            fpath = os.path.join(walk_root, fname)
            rel = os.path.relpath(fpath, cdir)
            h.update(rel.encode("utf-8"))
            h.update(b"\0")
            with open(fpath, "rb") as fh:
                h.update(fh.read())
            h.update(b"\0")
    return h.hexdigest()


def transitive_ws_deps(nodes, ws_ids, pkgs, root_pid):
    """Returns sorted workspace package IDs reachable via normal or build deps from `root_pid`."""
    seen = {root_pid}
    stack = [root_pid]
    while stack:
        cur = stack.pop()
        for dep in nodes.get(cur, {}).get("deps", []):
            kinds = [dk.get("kind") for dk in dep.get("dep_kinds", [])]
            if any(k in (None, "build") for k in kinds) or not kinds:
                did = dep["pkg"]
                if did in ws_ids and did not in seen:
                    seen.add(did)
                    stack.append(did)
    return sorted(seen, key=lambda pid: pkgs[pid]["name"])


def compute_global_digest():
    """Digests rustc version, RUSTFLAGS, root Cargo/toolchain config, and build-site scripts."""
    rustc_ver = subprocess.check_output(["rustc", "-vV"]).decode("utf-8", "replace")
    global_h = hashlib.sha256()
    global_h.update(b"build-site-cache-v1\0")
    global_h.update(rustc_ver.encode("utf-8"))
    global_h.update(b"\0")
    global_h.update(os.environ.get("RUSTFLAGS", "").encode("utf-8"))
    global_h.update(b"\0")
    hash_optional_files(global_h, GLOBAL_INPUT_FILES)
    return global_h.hexdigest()


def stamp_is_fresh(cache_dir, bridge_name, expected_hash, force_build):
    """Returns True iff the cached stamp matches `expected_hash` and both shipped WASM artifacts."""
    if force_build:
        return False
    stamp_path = os.path.join(cache_dir, f"{bridge_name}.stamp")
    if not os.path.isfile(stamp_path):
        return False
    try:
        with open(stamp_path, "r", encoding="utf-8") as fh:
            lines = [line.strip() for line in fh.readlines()]
    except OSError:
        return False
    if len(lines) != 3 or lines[0] != expected_hash:
        return False
    stem = bridge_name.replace("-", "_")
    scalar_path = os.path.join("site", "pkg", f"{stem}.wasm")
    simd_path = os.path.join("site", "pkg", f"{stem}.simd.wasm")
    if not (os.path.isfile(scalar_path) and os.path.isfile(simd_path)):
        return False
    return sha256_file(scalar_path) == lines[1] and sha256_file(simd_path) == lines[2]


def compute_dirty_bridges(
    bridge_list, name_to_id, nodes, ws_ids, pkgs, global_digest, cache_dir, force_build, get_crate_hash
):
    """Determines which WASM bridges need rebuilding and returns `(dirty, pending_rows)`."""
    dirty = []
    pending_rows = []
    for bname in bridge_list:
        pid = name_to_id.get(bname)
        if pid is None:
            dirty.append(bname)
            continue
        bh = hashlib.sha256()
        bh.update(global_digest.encode("ascii"))
        bh.update(b"\0")
        bh.update(bname.encode("utf-8"))
        bh.update(b"\0")
        for dep_id in transitive_ws_deps(nodes, ws_ids, pkgs, pid):
            bh.update(pkgs[dep_id]["name"].encode("utf-8"))
            bh.update(b"=")
            bh.update(get_crate_hash(dep_id).encode("ascii"))
            bh.update(b"\0")
        b_digest = bh.hexdigest()
        if not stamp_is_fresh(cache_dir, bname, b_digest, force_build):
            dirty.append(bname)
            pending_rows.append(f"{bname}\t{b_digest}\n")
    return dirty, pending_rows


def compute_xtask_hashes(global_digest, name_to_id, nodes, ws_ids, pkgs, get_crate_hash):
    """Computes content digests for xtask bench and realism-floor budget checks."""
    xtask_pid = name_to_id.get("xtask")
    if xtask_pid is None:
        return "", ""

    xh = hashlib.sha256()
    xh.update(global_digest.encode("ascii"))
    xh.update(b"\0")
    hash_optional_files(xh, BUDGET_SCRIPT_FILES)
    for dep_id in transitive_ws_deps(nodes, ws_ids, pkgs, xtask_pid):
        xh.update(pkgs[dep_id]["name"].encode("utf-8"))
        xh.update(b"=")
        xh.update(get_crate_hash(dep_id).encode("ascii"))
        xh.update(b"\0")
    xtask_base = xh.hexdigest()

    bh = hashlib.sha256()
    bh.update(xtask_base.encode("ascii"))
    bh.update(b"\0")
    hash_optional_files(bh, ["site/bench-budget.txt"])
    xtask_bench_hash = bh.hexdigest()

    rh = hashlib.sha256()
    rh.update(xtask_base.encode("ascii"))
    rh.update(b"\0")
    realism_assets = sorted(
        set(
            ["site/realism-floor.txt"]
            + glob.glob("site/models/*.sbmesh")
            + glob.glob("site/demos/**/ref/*.sbbake", recursive=True)
            + [p for p in glob.glob("site/assets/materials/**", recursive=True) if os.path.isfile(p)]
        )
    )
    hash_optional_files(rh, realism_assets)
    xtask_realism_hash = rh.hexdigest()
    return xtask_bench_hash, xtask_realism_hash


def cmd_plan(plan_out, pending_out, force_flag, bridges_raw):
    """Computes the incremental build plan and writes `plan_out` and `pending_out`."""
    force_build = force_flag == "1"
    bridge_list = bridges_raw.split()

    meta = json.loads(subprocess.check_output(["cargo", "metadata", "--format-version", "1"]))
    target_dir = meta["target_directory"]
    cache_dir = os.path.join(target_dir, "build-site-cache")
    ws_ids = set(meta["workspace_members"])
    pkgs = {p["id"]: p for p in meta["packages"]}
    name_to_id = {pkgs[pid]["name"]: pid for pid in ws_ids}
    nodes = {n["id"]: n for n in meta["resolve"]["nodes"]}

    global_digest = compute_global_digest()
    crate_hashes = {}

    def get_crate_hash(pid):
        digest = crate_hashes.get(pid)
        if digest is None:
            digest = hash_crate_dir(os.path.dirname(pkgs[pid]["manifest_path"]))
            crate_hashes[pid] = digest
        return digest

    dirty, pending_rows = compute_dirty_bridges(
        bridge_list,
        name_to_id,
        nodes,
        ws_ids,
        pkgs,
        global_digest,
        cache_dir,
        force_build,
        get_crate_hash,
    )
    xtask_bench_hash, xtask_realism_hash = compute_xtask_hashes(
        global_digest, name_to_id, nodes, ws_ids, pkgs, get_crate_hash
    )

    with open(pending_out, "w", encoding="utf-8") as fh:
        fh.writelines(pending_rows)

    with open(plan_out, "w", encoding="utf-8") as fh:
        fh.write(f"{target_dir}\n")
        fh.write(f"{' '.join(dirty)}\n")
        fh.write(f"{len(dirty)}\n")
        fh.write(f"{len(bridge_list)}\n")
        fh.write(f"{xtask_bench_hash}\n")
        fh.write(f"{xtask_realism_hash}\n")


def cmd_record(cache_dir, pending_path):
    """Atomically records bridge stamps for every pending bridge with shipped artifacts."""
    with open(pending_path, "r", encoding="utf-8") as fh:
        rows = [line.rstrip("\n").split("\t") for line in fh if "\t" in line]

    pid = os.getpid()
    for bridge_name, input_hash in rows:
        stem = bridge_name.replace("-", "_")
        scalar_path = os.path.join("site", "pkg", f"{stem}.wasm")
        simd_path = os.path.join("site", "pkg", f"{stem}.simd.wasm")
        if not (os.path.isfile(scalar_path) and os.path.isfile(simd_path)):
            continue
        scalar_hash = sha256_file(scalar_path)
        simd_hash = sha256_file(simd_path)
        tmp_path = os.path.join(cache_dir, f"{bridge_name}.stamp.tmp.{pid}")
        final_path = os.path.join(cache_dir, f"{bridge_name}.stamp")
        with open(tmp_path, "w", encoding="utf-8") as out:
            out.write(f"{input_hash}\n{scalar_hash}\n{simd_hash}\n")
        os.replace(tmp_path, final_path)


def main(argv):
    if len(argv) < 2:
        sys.stderr.write("Usage: build-site-cache.py plan|record ...\n")
        return 2
    subcmd = argv[1]
    if subcmd == "plan" and len(argv) == 6:
        cmd_plan(argv[2], argv[3], argv[4], argv[5])
        return 0
    if subcmd == "record" and len(argv) == 4:
        cmd_record(argv[2], argv[3])
        return 0
    sys.stderr.write("Usage: build-site-cache.py plan|record ...\n")
    return 2


if __name__ == "__main__":
    sys.exit(main(sys.argv))
