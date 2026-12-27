"""Compare an existing 324-case DAB baseline with the WattLattice sweep, by physical coordinates."""
import csv
import sys
from decimal import Decimal

KEYS = ("Lnom_uH", "L_scale", "Rseries_mOhm", "vout_V", "target_kW")
LIMITS = {"phase_deg": 1e-6, "Ipk_A": 1e-4, "Irms_A": 1e-4, "Pin_W": 1e-5,
          "Pout_W": 1e-5, "Rloss_W": 1e-5, "Iclosure_A": 1e-5, "balance_W": 1e-5}


def read(path):
    result = {}
    with open(path, newline="", encoding="utf-8-sig") as f:
        for row in csv.DictReader(f):
            key = tuple(Decimal(row[k]) for k in KEYS)
            if key in result or None in row or None in row.values():
                raise ValueError(f"duplicate or malformed row at {key}")
            if not abs(float(row["Lactual_uH"]) - float(key[0]*key[1])) < 1e-10:
                raise ValueError(f"inconsistent inductance at {key}")
            result[key] = row
    return result


def compare(reference, actual):
    ref, got = read(reference), read(actual)
    if len(ref) != 324 or ref.keys() != got.keys():
        raise SystemExit("expected 324 matching coordinates")
    maxima = dict.fromkeys(LIMITS, 0.0)
    solved = 0
    for key, r in ref.items():
        g = got[key]
        if r["status"] != g["status"]:
            raise SystemExit(f'{key} expected {r["status"]}, got {g["status"]}')
        if r["status"] == "NO_PHASE_BRACKET":
            if any(g[k] or r[k] for k in LIMITS):
                raise SystemExit(f"{key} unexpected values for unsolved point")
            continue
        solved += 1
        for name, tol in LIMITS.items():
            error = abs(float(g[name])-float(r[name]))
            if not error <= tol:
                raise SystemExit(f"{key} {name}: {error} exceeds {tol}")
            maxima[name] = max(maxima[name], error)
    print(f"Matched all {len(ref)} verdicts, {solved} solved points")
    print("Maximum absolute differences:", maxima)


if __name__ == "__main__":
    if len(sys.argv) != 3:
        raise SystemExit("usage: python3 tools/compare_dab.py REFERENCE.csv RUN/sweep.csv")
    compare(*sys.argv[1:])
