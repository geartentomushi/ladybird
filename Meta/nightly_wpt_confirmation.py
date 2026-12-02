# Copyright (c) 2026-present, the Ladybird developers.
#
# SPDX-License-Identifier: BSD-2-Clause

import argparse
import json

from pathlib import Path

from nightly_regressions import confirm_wpt_regressions, read_statuses, wpt_candidates, wpt_rerunner, wpt_statuses


def main() -> int:
    parser = argparse.ArgumentParser(description="Run isolated WPT regression confirmation.")
    parser.add_argument("--baseline", type=Path, required=True)
    parser.add_argument("--reports", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--candidate-runtime", type=Path, required=True)
    parser.add_argument("--baseline-runtime", type=Path)
    parser.add_argument("--seed-wpt-regression", default="")
    args = parser.parse_args()

    previous = read_statuses(args.baseline / "wpt-statuses.json", key="")
    candidates, _ = wpt_candidates(previous, wpt_statuses(args.reports), args.seed_wpt_regression)
    confirmed, unconfirmed = confirm_wpt_regressions(
        candidates, wpt_rerunner(args.output, args.candidate_runtime, args.baseline_runtime), bool(args.baseline_runtime),
    )
    results = {
        entry["test"]: {key: entry[key] for key in ("reruns", "reason") if key in entry}
        for entry in [*confirmed, *unconfirmed]
    }
    args.output.mkdir(parents=True, exist_ok=True)
    (args.output / "wpt-reruns.json").write_text(json.dumps({
        "baseline": bool(args.baseline_runtime),
        "results": results,
    }), encoding="utf-8")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
