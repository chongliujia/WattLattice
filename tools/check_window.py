"""Independent Neumann cosine-series check for the two published short-circuit cases."""
import argparse
import csv
import json
from math import pi, sin
from pathlib import Path


def mean_cosine(n, length, start, size):
    if not n:
        return 1.0
    k = pi * n / length
    return (sin(k * (start + size)) - sin(k * start)) / (k * size)


def spectral(case, index, modes):
    # Integrate J against normalized cosine modes directly, with no FEM mesh.
    w, h = case["width_mm"], case["height_mm"]
    x0, y0 = [(0, 0), (0, h/2), (w, case["path_mm"][2])][index]
    w, h = w * (1 + index), h + 2*y0
    layers = case["layers"]
    turns = [l["turns"] for l in layers]
    ratio = sum(max(t, 0) for t in turns) / sum(max(-t, 0) for t in turns)
    xs, ys = [], []
    for layer in layers:
        x0 += layer.get("outside_gap_before_mm", layer["gap_before_mm"]) if index else layer["gap_before_mm"]
        t = layer["turns"]
        ni = t if t > 0 else t * ratio
        xs.append([ni * mean_cosine(m, w, x0, layer["thickness_mm"]) for m in range(modes)])
        ys.append([mean_cosine(n, h, y0 + layer["bottom_mm"], layer["height_mm"]) for n in range(modes)])
        x0 += layer["thickness_mm"]
    energy = 0.0
    for m, x in enumerate(zip(*xs)):
        for n, y in enumerate(zip(*ys)):
            if not m and not n:
                continue
            j = sum(a*b for a, b in zip(x, y))
            energy += (2 if m else 1) * (2 if n else 1) * j*j / ((pi*m/w)**2 + (pi*n/h)**2)
    return 0.4*pi * energy / (w*h)  # µH/m, with the length units cancelling


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("run", type=Path, help="ferrite or nanocrystalline output directory")
    parser.add_argument("--modes", type=int, default=384)
    args = parser.parse_args()
    case = json.loads((args.run/"input.json").read_text())
    fixtures = Path(__file__).resolve().parents[1] / "fixtures/mft/v1"
    keys = {"ferrite": "ferrite", "nanocrystalline": "nano"}
    key = next((key for name, key in keys.items()
                if case == json.loads((fixtures/f"{name}.json").read_text())), None)
    if not key or args.modes < 2:
        parser.error("expected one of the two published study inputs and at least two modes")
    paper = json.loads((fixtures/"reference.json").read_text())[key]
    with (args.run/"sections.csv").open() as f:
        rows = list(csv.DictReader(f))
    if [r["section"] for r in rows] != ["inside", "side", "end"]:
        parser.error("unexpected sections")
    total = 0.0
    for index, row in enumerate(rows):
        ref = spectral(case, index, args.modes)
        value = float(row["fine_uh_per_m"])
        error = (value/ref - 1)*100
        total += value * case["path_mm"][index] / 1000
        delta = (value / paper["paper_section_uh_per_m"][index] - 1) * 100
        print(f'{row["section"]:8} FEM {value:9.5f}  Fourier {ref:9.5f} µH/m  {error:+.3f}%'
              f'  vs paper Table 2 {delta:+.3f}%')
        if not abs(error) < 0.2:
            raise SystemExit("exceeds 0.2% independent section tolerance")
    with (args.run/"designs.csv").open() as f:
        result, = csv.DictReader(f)
    if not abs(total - float(result["leakage_uh"])) < 1e-8:
        raise SystemExit("section weighting mismatch")
    measured = paper["measured_uh"]
    print(f'{key}: {total:.5f} µH, published measurement {measured:.2f} µH, '
          f'difference {(total / measured - 1)*100:+.3f}% (external comparison only)')


if __name__ == "__main__":
    main()
