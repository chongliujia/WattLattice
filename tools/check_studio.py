"""Optional offline Studio regression. Requires Playwright and local Google Chrome."""
import argparse
import csv
import math
from pathlib import Path

from playwright.sync_api import sync_playwright


def check_pairs(page, designs):
    """Cross-check displayed values against the solver CSV, including missing metrics."""
    for a, ref in enumerate(designs):
        page.select_option("[data-base]", str(a))
        for b, sample in enumerate(designs):
            page.select_option(".liveCase select", str(b))
            values = page.locator(".compare tbody").evaluate(
                "(table) => [...table.rows].map(r => [...r.cells].slice(1).map(c => c.innerText))"
            )
            for i, key in enumerate(["leakage_uh", "phase_deg", "peak_a", "rms_a", "margin_a"]):
                def metric(row):
                    if key == "margin_a":
                        return 260 - float(row["peak_a"]) if row["peak_a"] else None
                    return float(row[key]) if row[key] else None

                x, y = metric(ref), metric(sample)
                diff = None if x is None or y is None else y - x
                for shown, expected in zip(values[i], [x, y, diff]):
                    if expected is None:
                        assert shown == "—", (a, b, key, shown)
                    else:
                        tolerance = 0.000501 if i == 0 else 0.005001
                        assert math.isclose(float(shown), expected, abs_tol=tolerance), (a, b, key, shown)
            expected_traces = sum(bool(row["peak_a"]) for row in [ref, sample])
            assert page.locator(".graph polyline").count() == expected_traces
            if expected_traces:
                page.hover(".graph")
                assert "µs" in page.inner_text("#readout")
            else:
                assert "92.56" in page.inner_text("#plot")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path, help="directory containing studio.html and design/")
    root = parser.parse_args().root
    with (root / "design" / "designs.csv").open(encoding="utf-8") as f:
        designs = list(csv.DictReader(f))
    url = (root / "studio.html").resolve().as_uri()
    with sync_playwright() as pw:
        browser = pw.chromium.launch(headless=True, channel="chrome")
        page = browser.new_page(viewport={"width": 1440, "height": 940}, offline=True)
        errors = []
        page.on("pageerror", lambda error: errors.append(str(error)))
        page.set_default_timeout(3500)
        page.goto(url + "#section")
        assert page.locator(".draft").is_visible(), errors
        box = page.locator("[data-coil=secondary]").bounding_box()
        x, y = box["x"] + 20, box["y"] + 14
        page.mouse.move(x, y)
        page.mouse.down()
        page.mouse.move(x, y + 10, steps=4)
        page.mouse.up()
        assert page.input_value("#inspector select") == "4"
        page.click("#quick [data-act=undo]")
        assert page.input_value("#inspector select") == "2"
        with page.expect_download() as output:
            page.click("#view [data-act=svg]")
        assert "1.5 mm" in output.value.path().read_text(encoding="utf-8")

        page.goto(url)
        page.goto(url + "#compare")
        page.reload()
        assert page.input_value("[data-base]") == "2"
        assert page.input_value(".liveCase select") == "3"
        check_pairs(page, designs)
        page.select_option("[data-base]", "0")
        with page.expect_download() as output:
            page.click("#view [data-act=pairCsv]")
        with output.value.path().open(encoding="utf-8") as f:
            data = {row[0]: row[1:] for row in csv.reader(f)}
        assert data["status"][:2] == ["PEAK_LIMIT", "NO_PHASE_BRACKET"]
        assert data["peak_a"][1:] == ["", ""]

        with page.expect_download() as project:
            page.click("#quick [data-act=save]")
        page.reload()
        page.set_input_files("#file", project.value.path())
        page.wait_for_selector("#toast")
        assert page.input_value("[data-base]") == "0"
        assert page.input_value(".liveCase select") == "6"
        assert not errors, errors
        browser.close()
        print(f"PASS · {len(designs) ** 2} pairs, drag, undo, SVG, CSV and project round-trip")


if __name__ == "__main__":
    main()
