"""Check the archived evidence or a new run; do not require an exact sample count per curve."""

import json
from pathlib import Path
import sys

base = Path(__file__).resolve().parents[1] / "results"
folder = Path(sys.argv[1]) if len(sys.argv) > 1 else base / "after"
curves, tangent, disjoint = [], [], []
for name in ("fallback", "giac", "default-fallback", "default-giac"):
    rows = list(map(json.loads, (folder / f"ssi-{name}.jsonl").read_text().splitlines()))
    assert len(rows) == (8 if name.startswith("default-") else 16)
    for row in rows:
        assert row["status"] == "CurveBranches"
        assert bool(row["backend"]) == name.endswith("giac")
        if row["d"] < 2:
            curves.append(row)
            assert row["branches"] == 1 and row["endpoint_gaps"] == [0.]
            assert abs(abs(row["winding"][0])-1.) < 1e-9 and abs(row["absolute_turns"][0]-1.) < 1e-9
            assert abs(row["length_ratio"]-1.) < .005
            assert row["max_residual"] < (2.1e-10 if name.startswith("default-") else 2.1e-8)
        elif row["d"] == 2:
            tangent.append(row)
            assert not row["branches"]
            assert row["singularities"] == ([[0., 0., 0.]] if name.endswith("giac") else [])
        else:
            disjoint.append(row)
            assert not row["branches"] and not row["singularities"]
print("Regular, tangent, disjoint:", len(curves), len(tangent), len(disjoint))
for key in ("length_ratio", "max_gap_deg", "max_radius_error", "max_residual"):
    vals = [r[key] for r in curves]
    print(key, min(vals), max(vals))
for name in ("core-status", "uv-metrics", "transparency-metrics"):
    baseline = json.loads((base / "before" / (name+".json")).read_text())
    current = json.loads((folder / (name+".json")).read_text())
    assert current == baseline, name
    print(name, len(current), "unchanged")
coverage = json.loads((folder/"facet-coverage.json").read_text())
assert len(coverage) == 8
for case, row in coverage.items():
    assert row["raw_diff_pixels"] == 0, case
    assert len(row["channel_ranges"]) == 2 and max(row["channel_ranges"]) <= 1, case
print("Transparent facets: 8 direct/raw comparisons and 16 uniform regions passed")
