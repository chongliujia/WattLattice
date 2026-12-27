"""Run the four reference studies in a new directory. Requires a cached Cargo workspace."""
import argparse
import os
from pathlib import Path
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]


def run(*args):
    subprocess.run(args, cwd=ROOT, check=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("out", type=Path, help="new parent directory for runs, report.html and studio.html")
    parser.add_argument("--reference", type=Path, help="optional original 324-point DAB sweep CSV")
    args = parser.parse_args()
    out = args.out.resolve()
    if out.exists():
        parser.error("output directory already exists; choose a new one")
    run("cargo", "build", "--release", "--frozen", "-p", "wl-cli")
    binary = Path(os.environ.get("CARGO_TARGET_DIR", ROOT / "target")) / "release"
    cli = binary / ("wl-cli.exe" if os.name == "nt" else "wl-cli")
    out.mkdir(parents=True)
    for name, case in (("dab", "dab/v1/case"), ("design", "mft/v1/design"),
                       ("ferrite", "mft/v1/ferrite"), ("nano", "mft/v1/nanocrystalline")):
        run(cli, "run", f"fixtures/{case}.json", "--out", out/name)
        run(cli, "verify", out/name)
        if name in ("ferrite", "nano"):
            run(sys.executable, "tools/check_window.py", out/name)
    if args.reference:
        run(sys.executable, "tools/compare_dab.py", args.reference.resolve(), out/"dab/sweep.csv")
    run(sys.executable, "tools/report.py", out)
    run(sys.executable, "tools/studio.py", out)


if __name__ == "__main__":
    main()
