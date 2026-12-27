"""Compare native exports with independent wl-cli invocations of the same Rust solvers."""
import argparse
from collections import Counter
import csv
import hashlib
import json
import math
from pathlib import Path
import subprocess
import tempfile
import zipfile

ROOT = Path(__file__).resolve().parents[1]
AC_FILES = ("ac-foil.wlproj", "ac-input.json", "ac-results.json", "ac-loss.csv")


def records(path):
    with path.open(encoding="utf-8", newline="") as f:
        return list(csv.DictReader(f))


def compare(a, b, key):
    if a == b:
        return
    if not a or not b or not math.isclose(float(a), float(b), rel_tol=1e-10, abs_tol=1e-9):
        raise ValueError(f"{key} differs for the same input, desktop {a!r}, CLI {b!r}")


def check_gaps(rows, design):
    assert len(rows) == len(design)
    for actual, ref in zip(rows, design):
        assert actual["source"] == "simulation"
        compare(actual["gap_mm"], str(1.5 + float(ref["offset_mm"])), "gap_mm")
        for k in ("leakage_uh", "status", "phase_deg", "peak_a", "rms_a", "pout_w", "p90_w"):
            compare(actual[k], ref[k], k)


def check_iterations(folder, base, gaps):
    rows = records(folder / "iterations.csv")
    assert len(rows) == len({float(r["gap_mm"]) for r in rows}) == len(gaps) + 6
    for row, original in zip(rows, gaps):
        assert row == dict(original, selection="seed", prior_leakage_uh="", iteration="0")
    for i, row in enumerate(rows[len(gaps):], 1):
        assert int(row["iteration"]) == i
        assert row["selection"] == ("explore" if i % 3 == 0 else "min_rms")
        assert 0 < float(row["prior_leakage_uh"]) < math.inf
        assert 0.5 < float(row["gap_mm"]) < 5

    case = json.loads((ROOT / "fixtures/mft/v1/design.json").read_bytes())
    case["secondary_offsets_mm"] = [float(row["gap_mm"]) - 1.5 for row in rows]
    path = base / "iterations.json"
    path.write_text(json.dumps(case), encoding="utf-8")
    subprocess.run(["cargo", "run", "--release", "--locked", "-p", "wl-cli", "--",
                    "run", str(path), "--out", str(base / "iterations")], cwd=ROOT, check=True)
    check_gaps(rows, records(base / "iterations" / "designs.csv"))
    best = min((r for r in rows if r["status"] == "PASS"), key=lambda r: float(r["rms_a"]))
    assert best["selection"] == "min_rms"
    print(len(rows), "FEM + DAB designs, lowest feasible RMS", best["rms_a"], "A at", best["gap_mm"], "mm")


def run_engine(case):
    run = subprocess.run(["cargo", "run", "--release", "--locked", "-p", "wl-studio",
                          "--bin", "wl-engine"], cwd=ROOT, check=True,
                         input=case, stdout=subprocess.PIPE)
    result = json.loads(run.stdout)
    assert "error" not in result, result.get("error")
    return result


def check_replay(path, core):
    """Check the capture of the default repeated solve, independently of UI playback."""
    job = json.loads(path.read_bytes())
    assert job["schema"] == "wl.replay.v1" and job["source"] == "simulation"
    assert job["id"] == 2 and job["state"] == "Complete"
    project = json.loads((path.parent / "assembly.wlproj").read_bytes())
    assert job["design"] == project["design"] and job["baseline"] == project["reference"]
    assert [s["name"] for s in job["stages"]] == [
        "输入与材料", "窗口粗网格", "窗口细网格", "DAB 工作点", "基准方案 A", "非线性磁芯"]
    durations = [s["elapsed_ms"] for s in job["stages"]]
    assert all(0 <= dt < math.inf for dt in durations)
    assert math.isclose(sum(durations), job["elapsed_ms"], abs_tol=1e-9)
    data = job["recording"]
    assert len(data["windows"]) == len(data["window_ms"]) == 2
    fields = data["fields"]
    assert len(fields) == len(data["field_ms"]) == core["iterations"] + 1
    times = data["window_ms"] + data["field_ms"]
    assert times == sorted(times) and 0 <= times[0] <= times[-1] <= job["elapsed_ms"]
    # Worker timestamps are from task start. Stage durations are differences.
    for i, t in enumerate(data["window_ms"], 1):
        assert sum(durations[:i]) - 1e-9 <= t <= sum(durations[:i+1]) + 1e-9
    assert data["field_ms"][0] >= sum(durations[:-1]) - 1e-9

    case = json.loads((ROOT / "fixtures/mft/v1/design.json").read_bytes())
    case["secondary_offsets_mm"] = [0]
    fine = run_engine(json.dumps(case).encode())
    case["mesh_mm"] *= 2
    coarse = run_engine(json.dumps(case).encode())
    for mesh, reference, is_fine in zip(data["windows"], (coarse, fine), (False, True)):
        assert mesh["fine"] is is_fine
        for axis in ("x_mm", "y_mm"):
            assert mesh[axis] == reference[axis], (is_fine, axis)
    assert 2 * len(coarse["field"]) == fine["coarse_elements"]
    for key in ("leakage_uh", "coarse_uh", "peak_a", "status"):
        compare(str(data["metrics"][key]), str(fine[key]), key)

    topology = data["topology"]
    cells = core["cells"]
    assert topology["points_mm"] == core["points_mm"]
    assert topology["cells"] == [c["ids"] for c in cells]
    assert topology["air"] == [c["air"] for c in cells]
    tolerance = max(1e-11, fields[0]["residual_a"] * 1e-9)
    for i, frame in enumerate(fields):
        assert frame["step"] == i and 0 <= frame["residual_a"] < math.inf
        assert math.isclose(frame["tolerance_a"], tolerance)
        assert (frame["residual_a"] <= frame["tolerance_a"]) == (i == core["iterations"])
        assert len(frame["magnitude_mt"]) == len(cells)
        assert all(0 <= b < math.inf for b in frame["magnitude_mt"])
    assert fields[0]["magnitude_mt"] != fields[-1]["magnitude_mt"]
    assert math.isclose(fields[-1]["residual_a"], core["residual_a"], abs_tol=1e-16)
    # The archive stores display magnitudes as f32, the engine returns f64 vectors.
    for i, (b, cell) in enumerate(zip(fields[-1]["magnitude_mt"], cells)):
        assert math.isclose(b, math.hypot(*cell["b_mt"]), rel_tol=1.2e-7, abs_tol=1e-7), i
    print("Verified replay #002, both window meshes,", len(fields), "Newton frames and",
          len(cells), "final cell magnitudes")


def check_core(folder):
    result = run_engine((folder / "core-input.json").read_bytes())
    rows = records(folder / "core-field.csv")
    assert len(rows) == len(result["cells"]) > 0
    for i, (row, cell) in enumerate(zip(rows, result["cells"])):
        assert row["source"] == "simulation" and int(row["element"]) == i
        assert row["region"] == ("air" if cell["air"] else "N87")
        points = []
        for j, node in enumerate(cell["ids"]):
            x, y = result["points_mm"][node]
            values = [x, y, result["az_wb_m"][node]]
            labels = (f"x{j}_mm", f"y{j}_mm", f"Az{j}_Wb_m")
            for k, value in zip(labels, values):
                compare(row[k], str(value), k)
            points.append([float(row[k]) for k in labels])
        # Independently recover curl(Az) in mT from the three exported vertices in mm.
        (x0, y0, a0), (x1, y1, a1), (x2, y2, a2) = points
        det = (x1-x0)*(y2-y0) - (x2-x0)*(y1-y0)
        assert det > 0
        bx = ((x1-x0)*(a2-a0) - (x2-x0)*(a1-a0)) * 1e6 / det
        by = ((a2-a0)*(y1-y0) - (a1-a0)*(y2-y0)) * 1e6 / det
        for k, v, reconstructed in zip(("Bx_mT", "By_mT"), cell["b_mt"], (bx, by)):
            compare(row[k], str(v), k)
            assert abs(float(row[k]) - reconstructed) < 1e-7, (i, k)
        compare(row["B_mT"], str(math.hypot(bx, by)), "B_mT")
        compare(row["H_A_m"], str(cell["h_a_m"]), "H_A_m")
    print(len(rows), "core elements, peak", result["max_core_mt"], "mT")
    if (folder / "solve-replay.json").is_file():
        check_replay(folder / "solve-replay.json", result)
    if (folder / "assembly.obj").is_file():
        check_cad(folder, result)
    if (folder / "interleaved.obj").is_file():
        check_cad(folder, result, "interleaved")


def check_cad(folder, field, stem="assembly"):
    """Check the exported surface itself, including its registration to the 2D field."""
    design = json.loads((folder / (stem + ".wlproj")).read_bytes())["design"]
    parts = {}
    vertices = []
    for line in (folder / (stem + ".obj")).read_text(encoding="utf-8").splitlines():
        tag, *args = line.split()
        if tag == "o":
            part = args[0]
            assert part not in parts
            parts[part] = ([], [])
        elif tag == "v":
            point = tuple(map(float, args))
            assert len(point) == 3 and all(map(math.isfinite, point))
            vertices.append(point)
            parts[part][0].append(point)
        elif tag == "f":
            ids = tuple(int(i) - 1 for i in args)
            assert len(set(ids)) == len(ids) == 3
            assert len(vertices)-len(parts[part][0]) <= min(ids) <= max(ids) < len(vertices)
            parts[part][1].append(ids)
    if stem == "interleaved":
        assert list(parts) == ["core", "primary", "interlayer_space", "secondary",
                               "interlayer_space_2", "primary_2"]
        thicknesses = [design["tp"]/2, design["gap"], design["ts"], design["gap"], design["tp"]/2]
    else:
        assert list(parts) == ["core", "primary", "interlayer_space", "secondary"]
        thicknesses = [design["tp"], design["gap"], design["ts"]]
    depth = design["area"] / design["geometry"]["wall_mm"]
    assert math.isclose(depth, field["depth_mm"])
    end = design["edge"]
    builds = iter(thicknesses)
    for name, (points, faces) in parts.items():
        edges = Counter((face[i], face[(i+1) % 3]) for face in faces for i in range(3))
        assert edges and all(n == edges[b, a] == 1 for (a, b), n in edges.items())
        spans = [max(axis)-min(axis) for axis in zip(*points)]
        wall = design["geometry"]["wall_mm"]
        if name == "core":
            expected = [design["height"] + 2*wall, depth, design["width"] + 2*wall]
        else:
            end += next(builds)
            expected = [design["coil"], depth + 2*end, wall + 2*end]
        assert all(math.isclose(a, b) for a, b in zip(spans, expected)), (name, spans, expected)

    def triangle(points):
        return tuple(sorted((round(x, 9), round(y, 9)) for x, y in points))

    front = Counter()
    for face in parts["core"][1]:
        pts = [vertices[i] for i in face]
        if all(math.isclose(y, -depth/2) for _, y, _ in pts):
            front[triangle((z, x) for x, _, z in pts)] += 1
    fem = Counter(triangle(field["points_mm"][i] for i in cell["ids"])
                  for cell in field["cells"] if not cell["air"])
    assert front == fem
    print(len(parts), "closed OBJ groups,", sum(front.values()), "faces registered to core FEM")


def check_winding(folder, base):
    project = json.loads((folder / "interleaved.wlproj").read_bytes())
    assert project["winding_mode"] and project["view"] == "Section"
    config = project["design"]["winding"]
    assert config["count"] == 3 and config["order"][:3] == ["Primary", "Secondary", "Primary"]
    assert config["primary"] == "Litz" and config["secondary"] == "Foil"
    case = (folder / "interleaved.json").resolve()
    layers = json.loads(case.read_bytes())["layers"]
    assert [l["turns"] for l in layers] == [10, -10, 10]
    assert [l["thickness_mm"] for l in layers] == [3, 6, 3]
    output = base / "interleaved"
    subprocess.run(["cargo", "run", "--release", "--locked", "-p", "wl-cli", "--",
                    "run", str(case), "--out", str(output)], cwd=ROOT, check=True)
    ref, = records(output / "designs.csv")
    result = json.loads((folder / "interleaved-results.json").read_bytes())
    for key in ("leakage_uh", "status", "phase_deg", "peak_a", "rms_a", "pout_w"):
        compare(str(result[key]), ref[key], key)
    assert result["ratio"] == 2 and result["status"] == "PEAK_LIMIT"
    log = (folder / "solve-log.txt").read_text(encoding="utf-8")
    assert "输入未变" in log and "PEAK_LIMIT" in log
    for stage in range(1, 7):
        assert log.count(f"  {stage}/6   ") == 3
    print("Verified three 6-stage runs and P-S-P window FEM + DAB")


def check_ac_grid(h, case, result):
    """Reintegrate one harmonic from the exported Q1 cell moments in engineering units."""
    window = case["window"]
    sigma, length = result["conductivity_s_m"], result["path_mm"]
    turns, copper = [], []
    for layer in window["layers"]:
        n = abs(layer["turns"])
        turns.extend([layer["turns"] > 0] * n)
        copper.extend([layer["thickness_mm"] * case["settings"]["fill"] * layer["height_mm"] / n] * n)
    assert h["primary"] == turns and len(h["turn_loss_w"]) == len(turns)
    x, y = h["x_mm"], h["y_mm"]
    assert x[0] == y[0] == 0 and math.isclose(x[-1], window["width_mm"])
    assert math.isclose(y[-1], window["height_mm"])
    assert len(h["cells"]) == (len(x) - 1) * (len(y) - 1)
    current = [0j] * len(turns)
    area, loss, eddy = ([0.] * len(turns) for _ in range(3))
    b2_volume = 0.
    for k, c in enumerate(h["cells"]):
        j, i = divmod(k, len(x) - 1)
        dx, dy = x[i+1] - x[i], y[j+1] - y[j]
        assert dx > 0 and dy > 0
        volume_cm3 = dx * dy * length / 1000
        b2_volume += c["b_mt"]**2 * volume_cm3 * 1e-12  # T² m³
        turn = c["turn"]
        avg = complex(c["j_mean_re_a_mm2"], c["j_mean_im_a_mm2"])
        if turn is None:
            assert avg == c["j_a_mm2"] == c["eddy_a_mm2"] == c["loss_w_cm3"] == 0
            continue
        assert 0 <= turn < len(turns) and c["eddy_a_mm2"] >= 0
        # |mean J|² omits the variation inside a cell. Loss uses mean |J|².
        assert abs(avg) <= c["j_a_mm2"] + 1e-9
        assert math.isclose(c["j_a_mm2"]**2 * 1e6 / sigma, c["loss_w_cm3"])
        current[turn] += avg * dx * dy
        area[turn] += dx * dy
        loss[turn] += c["loss_w_cm3"] * volume_cm3
        eddy[turn] += c["eddy_a_mm2"]**2 * 1e6 / sigma * volume_cm3

    dc = 0.
    for t, primary in enumerate(turns):
        expected = h["rms_a"] * (1 if primary else -result["ratio"])
        assert math.isclose(area[t], copper[t])
        assert abs(current[t] - expected) <= abs(expected) * 1e-7, (h["order"], t)
        assert math.isclose(loss[t], h["turn_loss_w"][t], rel_tol=1e-8)
        uniform = expected**2 * length * 1e3 / (area[t] * sigma)
        assert math.isclose(uniform + eddy[t], loss[t], rel_tol=1e-7), (h["order"], t)
        dc += uniform
    assert math.isclose(dc, h["dc_w"]) and math.isclose(sum(loss), h["loss_w"])
    inductance_uh = 1e6 * b2_volume / (4e-7 * math.pi * h["rms_a"]**2)
    assert math.isclose(inductance_uh, h["leakage_uh"])
    return sum(w for w, primary in zip(loss, turns) if primary)


def check_ac(folder, design):
    project = json.loads((folder / "ac-foil.wlproj").read_bytes())
    raw = (folder / "ac-input.json").read_bytes()
    case = json.loads(raw)
    fixture = json.loads((ROOT / "fixtures/ac/foil.json").read_bytes())
    settings = case["settings"]
    assert settings["resolution"] in (2, 4)
    fixture["settings"]["resolution"] = settings["resolution"]
    assert case == fixture and project["ac_mode"] and project["ac"] == settings
    assert project["design"] == json.loads((folder / "assembly.wlproj").read_bytes())["design"]
    output = json.loads((folder / "ac-results.json").read_bytes())
    assert output["schema"] == "wl.ac-foil-results.v1" and output["source"] == "simulation"
    reference = run_engine(raw)
    for key in ("conductivity_s_m", "path_mm", "ratio", "total_rms_a", "included_i2_fraction",
                "excitation_status", "loss_w", "dc_w", "primary_w", "secondary_w"):
        compare(str(output[key]), str(reference[key]), key)
    # The default fixed DAB working point is the unshifted wl-cli design.
    base, = (r for r in design if float(r["offset_mm"]) == 0)
    assert output["excitation_status"] == base["status"]
    assert math.isclose(output["ratio"], float(base["ratio"]))
    assert math.isclose(output["total_rms_a"], float(base["rms_a"]))
    phi = math.radians(float(base["phase_deg"]))
    dab = case["window"]["dab"]
    assert dab["resistance_mohm"] == dab["external_uh"] == 0
    v1, v2 = dab["vin_v"], output["ratio"] * dab["vout_v"]
    harmonic = output["harmonics"]
    assert [h["order"] for h in harmonic] == list(range(1, settings["max_order"] + 1, 2))
    rows = records(folder / "ac-loss.csv")
    assert len(rows) == len(harmonic) == len(reference["harmonics"])
    included_i2 = primary = 0.
    for h, row, ref in zip(harmonic, rows, reference["harmonics"]):
        assert row["schema"] == "wl.ac-loss.v1" and row["source"] == "simulation"
        for key in ("order", "frequency_hz", "rms_a", "skin_mm", "rac_mohm", "rdc_mohm",
                    "leakage_uh", "loss_w", "dc_w", "coarse_w", "balance_error", "current_error"):
            compare(str(h[key]), str(ref[key]), key)
            compare(row["primary_rms_a" if key == "rms_a" else key], str(ref[key]), key)
        assert h["x_mm"] == ref["x_mm"] and h["y_mm"] == ref["y_mm"]
        assert 0 <= h["balance_error"] < 1e-7 and 0 <= h["current_error"] < 1e-7
        n = h["order"]
        assert h["frequency_hz"] == n * dab["frequency_hz"]
        voltage_sq = 8 * (v1*v1 + v2*v2 - 2*v1*v2*math.cos(n*phi)) / (math.pi*n)**2
        reactance = math.tau * h["frequency_hz"] * float(base["leakage_uh"]) * 1e-6
        i2 = voltage_sq / reactance**2
        assert math.isclose(h["rms_a"]**2, i2)
        assert math.isclose(h["loss_w"], i2 * h["rac_mohm"] / 1000)
        assert math.isclose(h["dc_w"], i2 * h["rdc_mohm"] / 1000)
        included_i2 += i2
        primary += check_ac_grid(h, case, output)
    coverage = included_i2 / float(base["rms_a"])**2
    assert 0 < coverage < 1 and math.isclose(coverage, output["included_i2_fraction"])
    assert math.isclose(primary, output["primary_w"])
    assert math.isclose(primary + output["secondary_w"], output["loss_w"])
    for key in ("loss_w", "dc_w"):
        assert math.isclose(sum(h[key] for h in harmonic), output[key])
    print("Verified AC foil currents and power for", len(rows), "harmonics,",
          f"{coverage:.6%} of DAB mean-square current")


def check(folder):
    with tempfile.TemporaryDirectory() as tmp:
        base = Path(tmp)
        for name, case in (("design", "mft/v1/design"), ("dab", "dab/v1/case")):
            subprocess.run(["cargo", "run", "--release", "--locked", "-p", "wl-cli", "--",
                            "run", f"fixtures/{case}.json", "--out", str(base / name)],
                           cwd=ROOT, check=True)
        gaps = records(folder / "gap-dataset.csv")
        design = records(base / "design" / "designs.csv")
        dab = records(folder / "dab-dataset.csv")
        expected = records(base / "dab" / "sweep.csv")
        assert len(gaps) == len(design) == 7
        assert len(dab) == len(expected) == 324
        check_gaps(gaps, design)
        check_iterations(folder, base, gaps)
        check_core(folder)
        if (folder / "interleaved.wlproj").is_file():
            check_winding(folder, base)
        if any((folder / f).is_file() for f in AC_FILES):
            check_ac(folder, design)
        for actual, ref in zip(dab, expected):
            assert actual["source"] == "simulation"
            for k, v in ref.items():
                compare(actual[k], v, k)
        for rows in (gaps, dab):
            print(len(rows), dict(Counter(row["status"] for row in rows)))


def bundle(folder):
    """Only include the known synthetic examples, never unrelated files in the run folder."""
    names = ("MFT-100kW.wlproj", "core-input.json", "core-field.csv",
             "gap-dataset.csv", "iterations.csv", "dab-dataset.csv")
    files = {name: (folder / name).read_bytes() for name in names}
    if (folder / "assembly.obj").is_file():
        for name in ("assembly.obj", "assembly.wlproj"):
            files[name] = (folder / name).read_bytes()
    if (folder / "interleaved.wlproj").is_file():
        for name in ("interleaved.wlproj", "interleaved.obj", "interleaved.json",
                     "interleaved-results.json", "solve-log.txt"):
            files[name] = (folder / name).read_bytes()
    if (folder / "solve-replay.json").is_file():
        files["solve-replay.json"] = (folder / "solve-replay.json").read_bytes()
    if (folder / "ac-input.json").is_file():
        for name in AC_FILES:
            files[name] = (folder / name).read_bytes()
    for name in ("fixtures/mft/v1/design.json", "fixtures/dab/v1/case.json",
                 "docs/validation.md", "desktop/README.md"):
        files[name] = (ROOT / name).read_bytes()
    manifest = {
        "schema": "wl.desktop-samples.v1",
        "source": "simulation",
        "engine_version": records(folder / "iterations.csv")[0]["engine_version"],
        "notes": [
            "Synthetic examples only. No measurements or manufacturing qualification.",
            "core-field.csv contains triangles from ONE nonlinear N87 run, not separate designs.",
            "iterations.csv includes all seven seed rows in gap-dataset.csv. Do not double count.",
            "prior_leakage_uh is a prediction. leakage_uh is the window FEM result.",
            "dab-dataset.csv is an independent circuit sweep without transformer FEM.",
            "See desktop/README.md and docs/validation.md for units, assumptions and sources.",
        ],
        "files": {name: {"sha256": hashlib.sha256(data).hexdigest(),
                         **({"rows": len(records(folder / name))} if name.endswith(".csv") else {})}
                  for name, data in files.items()},
    }
    if "solve-replay.json" in files:
        manifest["notes"].append(
            "solve-replay.json contains Newton iterates of one static field solve. "
            "Timestamps measure solver runtime. These frames are not a physical time series.")
    if "ac-input.json" in files:
        manifest["notes"].append(
            "AC foil losses cover a finite set of harmonics at a fixed DAB working point. "
            "Current-squared coverage does not indicate loss coverage. No physical validation.")
    dest = folder / "WattLattice-core-data.zip"
    with zipfile.ZipFile(dest, "w", compression=zipfile.ZIP_DEFLATED) as out:
        out.writestr("manifest.json", json.dumps(manifest, indent=2) + "\n")
        for name, data in files.items():
            out.writestr(name, data)
    print(dest)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folder", type=Path)
    parser.add_argument("--bundle", action="store_true", help="package verified smoke examples")
    args = parser.parse_args()
    check(args.folder)
    if args.bundle:
        bundle(args.folder)
