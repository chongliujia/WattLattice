"""Package a native release or a cross-compiled Windows/Linux desktop build."""
import argparse
import hashlib
from pathlib import Path
import platform
import plistlib
import shutil
import struct
import subprocess
import sys
import tarfile
import tempfile
import zipfile

ROOT = Path(__file__).resolve().parents[1]
ASSETS = ROOT / "desktop" / "assets"
CROSS_TARGETS = {
    "x86_64-pc-windows-gnu": ("Windows", "x64"),
    "x86_64-pc-windows-msvc": ("Windows", "x64"),
    "x86_64-unknown-linux-gnu": ("Linux", "x64"),
}


def bundle_macos(stage: Path, executable: Path, version: str):
    contents = stage / "WattLattice.app" / "Contents"
    binary = contents / "MacOS" / "wattlattice"
    resources = contents / "Resources"
    binary.parent.mkdir(parents=True)
    resources.mkdir()
    shutil.copy2(executable, binary)
    # Store a lossless 512 px PNG in the ic09 slot.
    png = (ASSETS / "brand.png").read_bytes()
    icon = struct.pack(">4sI4sI", b"icns", len(png) + 16, b"ic09", len(png) + 8) + png
    (resources / "Studio.icns").write_bytes(icon)
    info = {
        "CFBundleExecutable": binary.name, "CFBundleIdentifier": "org.wattlattice.studio",
        "CFBundleName": "WattLattice Studio", "CFBundleDisplayName": "WattLattice Studio",
        "CFBundlePackageType": "APPL", "CFBundleShortVersionString": version,
        "CFBundleVersion": version, "CFBundleIconFile": "Studio.icns",
        "NSHighResolutionCapable": True
    }
    (contents / "Info.plist").write_bytes(plistlib.dumps(info))
    return resources


def check_binary(exe: Path, os_name: str, arch: str):
    """Reject mislabelled binaries before publishing a portable archive."""
    if os_name == "macOS":
        return  # codesign validates the bundle below.
    with exe.open("rb") as f:
        header = f.read(64)
        if os_name == "Windows":
            if header[:2] != b"MZ" or len(header) < 64:
                raise SystemExit(f"Expected a Windows executable: {exe}")
            f.seek(int.from_bytes(header[60:64], "little"))
            pe = f.read(6)
            valid = pe[:4] == b"PE\0\0" and (arch != "x64" or pe[4:] == b"\x64\x86")
        else:
            valid = header[:4] == b"\x7fELF" and (
                arch != "x64" or (header[4:6] == b"\x02\x01" and header[18:20] == b"\x3e\x00")
            )
    if not valid:
        raise SystemExit(f"Expected a {os_name} {arch} executable: {exe}")


def package(output: Path, target=None):
    build = ROOT / "target"
    if target:
        build = build / target
        os_name, arch = CROSS_TARGETS[target]
    else:
        os_name = {"darwin": "macOS", "win32": "Windows", "linux": "Linux"}[sys.platform]
        machine = platform.machine().lower()
        arch = {"amd64": "x64", "x86_64": "x64", "aarch64": "arm64"}.get(machine, machine)
    mac = os_name == "macOS"
    windows = os_name == "Windows"
    name = "wattlattice.exe" if windows else "wattlattice"
    exe = build / "release" / name
    if not exe.is_file():
        suffix = f" --target {target}" if target else ""
        raise SystemExit("Build first with cargo build --locked --release -p wl-desktop" + suffix)
    check_binary(exe, os_name, arch)
    version = next(line.split('"')[1] for line in (ROOT / "Cargo.toml").read_text().splitlines()
                   if line.startswith("version = "))
    label = f"WattLattice-{os_name}-{arch}"
    output.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=output) as temp:
        stage = Path(temp)
        if mac:
            assets = bundle_macos(stage, exe, version)
        else:
            assets = stage / label
            assets.mkdir()
            shutil.copy2(exe, assets / name)
            if not windows:
                (assets / name).chmod(0o755)
        for file in ("OFL.txt", "LICENSE-lucide"):
            shutil.copyfile(ASSETS / file, assets / file)
        shutil.copytree(ASSETS / "font-licenses", assets / "font-licenses")
        manual = (ROOT / "desktop" / "README.md").read_text(encoding="utf-8")
        examples = assets / "examples"
        examples.mkdir()
        for fixture in ("circuit/bridge-jitter.wlproj", "circuit/bridge-turnoff.wlproj",
                        "ac/dab-foil.wlproj", "ac/dab-thermal.wlproj", "ac/dab-heat.wlproj",
                        "ac/turn-feedback.wlproj", "ac/transient.wlproj", "ac/assembly.wlproj",
                        "ac/local-loss.wlproj", "ac/fringing.wlproj", "ac/loaded-gap.wlproj",
                        "sst/v1/50kw.wlproj", "sst/v1/50kw-switched.wlproj",
                        "sst/v1/50kw-bench.wlproj"):
            shutil.copyfile(ROOT / "fixtures" / fixture, examples / Path(fixture).name)
            manual = manual.replace(f"](../fixtures/{fixture})", f"](examples/{Path(fixture).name})")
        manual = manual.replace("](../docs/", "](https://github.com/chongliujia/WattLattice/blob/main/docs/")
        (assets / "README.zh-CN.md").write_text(manual, encoding="utf-8")
        shutil.copyfile(ROOT / "desktop" / "QUICKSTART.md", assets / "README.md")
        if mac:
            app = stage / "WattLattice.app"
            subprocess.run(["codesign", "--force", "--sign", "-", str(app)], check=True)
            subprocess.run(["codesign", "--verify", "--strict", str(app)], check=True)
            archive = output / f"{label}.zip"
            subprocess.run(["ditto", "-c", "-k", "--keepParent", str(app), str(archive)], check=True)
            dest = output / app.name
            if not dest.exists():
                app.rename(dest)
        elif windows:
            archive = output / f"{label}.zip"
            with zipfile.ZipFile(archive, "w", compression=zipfile.ZIP_DEFLATED) as bundle:
                for child in sorted(stage.rglob("*")):
                    if child.is_file():
                        bundle.write(child, child.relative_to(stage).as_posix())
        else:
            # Preserve the executable bit without embedding local account details.
            def anonymous(info):
                info.uid = info.gid = 0
                info.uname = info.gname = ""
                return info

            archive = output / f"{label}.tar.gz"
            with tarfile.open(archive, "w:gz") as bundle:
                bundle.add(assets, arcname=label, filter=anonymous)
    digest = hashlib.sha256(archive.read_bytes()).hexdigest()
    archive.with_name(archive.name + ".sha256").write_text(
        f"{digest}  {archive.name}\n", encoding="ascii"
    )
    print(archive)
    return archive


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path, nargs="?", default=ROOT / "runs" / "desktop")
    parser.add_argument("--target", choices=CROSS_TARGETS, help="read target/TRIPLE/release/")
    args = parser.parse_args()
    package(args.output.resolve(), args.target)
