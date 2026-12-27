"""Build a self-contained Chinese desktop prototype from verified offline runs."""
import argparse
import base64
import json
import os
from pathlib import Path
import subprocess

from report import data

ASSETS = Path(__file__).with_name("studio")


def wasm_module():
    repo = ASSETS.parents[1]
    target = "wasm32-unknown-unknown"
    subprocess.run(["cargo", "build", "--release", "--frozen", "--target", target,
                    "-p", "wl-studio", "--lib"], cwd=repo, check=True)
    directory = repo / os.environ.get("CARGO_TARGET_DIR", "target")
    wasm = directory / target / "release" / "wl_studio.wasm"
    return base64.b64encode(wasm.read_bytes()).decode("ascii")


def build(root, live=False):
    def read(name):
        return (ASSETS / name).read_text(encoding="utf-8")

    study = data(root)
    study["window"] = json.loads((root / "design" / "input.json").read_text(encoding="utf-8"))
    payload = json.dumps(study, allow_nan=False, separators=(",", ":")).replace("<", r"\u003c")
    module = wasm_module() if live else ""
    css = "\n".join(read(name) for name in ("style.css", "winding.css", "live.css"))
    scripts = "\n".join(read(name) for name in ("winding.js", "live.js", "app.js"))
    page = (read("index.html").replace("/*CSS*/", css)
            .replace("/*MODEL*/", read("model.js"))
            .replace("/*APP*/", scripts.replace("/*WASM*/", module))
            .replace("/*ICONS*/", read("icons.json")).replace("/*DATA*/", payload))
    out = root / ("studio-live.html" if live else "studio.html")
    out.write_text(page + "\n<!--\n" + read("LICENSE-lucide") + "\n-->\n", encoding="utf-8")
    print(out)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path, help="directory produced by tools/reproduce.py")
    parser.add_argument("--live", action="store_true", help="embed the Rust WebAssembly solver in studio-live.html")
    args = parser.parse_args()
    build(args.root, args.live)
