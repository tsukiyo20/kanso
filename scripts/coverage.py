#!/usr/bin/env python3
"""Measure LLVM source-based line coverage across all Kanso workspace crates."""
import json
import os
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
os.chdir(ROOT)

sysroot = subprocess.check_output(["rustc", "--print", "sysroot"], text=True).strip()
host_dir = next(Path(sysroot, "lib", "rustlib").glob("*/bin"))
llvm_profdata = host_dir / "llvm-profdata"
llvm_cov = host_dir / "llvm-cov"

if not llvm_profdata.exists() or not llvm_cov.exists():
    sys.exit("llvm-tools not installed; run: rustup component add llvm-tools-preview")

with tempfile.TemporaryDirectory(prefix="kanso-cov-") as tmp:
    prof_dir = Path(tmp)
    env = dict(
        os.environ,
        RUSTFLAGS="-C instrument-coverage",
        LLVM_PROFILE_FILE=str(prof_dir / "kanso-%p-%m.profraw"),
        CARGO_TARGET_DIR=str(ROOT / "target" / "coverage"),
    )
    # Build and collect test binaries via JSON output.
    proc = subprocess.run(
        ["cargo", "test", "--workspace", "--no-run", "--message-format=json"],
        env=env,
        capture_output=True,
        text=True,
        check=True,
    )
    binaries = []
    for line in proc.stdout.splitlines():
        if not line.startswith("{"):
            continue
        msg = json.loads(line)
        if msg.get("reason") == "compiler-artifact" and msg.get("profile", {}).get("test"):
            exe = msg.get("executable")
            if exe:
                binaries.append(exe)

    # Run tests to generate .profraw files.
    subprocess.run(["cargo", "test", "--workspace"], env=env, check=True)

    profraws = [str(p) for p in prof_dir.glob("*.profraw")]
    profdata = str(prof_dir / "merged.profdata")
    subprocess.run([str(llvm_profdata), "merge", "-sparse", *profraws, "-o", profdata], check=True)

    cmd = [str(llvm_cov), "export", "--summary-only", f"--instr-profile={profdata}"]
    for i, b in enumerate(binaries):
        cmd.extend([b] if i == 0 else ["--object", b])
    cmd.extend(["--ignore-filename-regex", r"(\.cargo|rustc|tests\.rs)"])
    export_out = subprocess.check_output(cmd, text=True)
    data = json.loads(export_out)["data"][0]

    buckets = {}
    for f in data["files"]:
        rel = os.path.relpath(f["filename"], ROOT)
        if rel.startswith(".."):
            continue
        crate = rel.split(os.sep)[1] if rel.startswith("crates" + os.sep) else "kanso (app)"
        lines = f["summary"]["lines"]
        cov, cnt = buckets.get(crate, (0, 0))
        buckets[crate] = (cov + lines["covered"], cnt + lines["count"])

    print(f"{'Crate':<18} {'Covered':>8} {'Lines':>8} {'Coverage':>9}")
    print("-" * 47)
    tot_cov = tot_cnt = 0
    for crate in sorted(buckets):
        cov, cnt = buckets[crate]
        tot_cov += cov
        tot_cnt += cnt
        pct = (100.0 * cov / cnt) if cnt else 0.0
        print(f"{crate:<18} {cov:>8} {cnt:>8} {pct:>8.1f}%")
    print("-" * 47)
    pct = (100.0 * tot_cov / tot_cnt) if tot_cnt else 0.0
    print(f"{'TOTAL':<18} {tot_cov:>8} {tot_cnt:>8} {pct:>8.1f}%")
