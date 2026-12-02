# Copyright (c) 2026-present, the Ladybird developers.
#
# SPDX-License-Identifier: BSD-2-Clause

import argparse
import json
import re

from pathlib import Path

from nightly_regressions import WPT_RERUN_LIMIT
from nightly_regressions import confirm_wpt_regressions
from nightly_regressions import read_nightly_report
from nightly_regressions import read_statuses
from nightly_regressions import wpt_candidates
from nightly_regressions import wpt_files
from nightly_regressions import wpt_rerunner
from nightly_regressions import wpt_statuses


def write_confirmation(output: Path, baseline: bool, results: dict, historical_baselines: dict):
    output.mkdir(parents=True, exist_ok=True)
    (output / "wpt-reruns.json").write_text(
        json.dumps(
            {
                "baseline": baseline,
                "historical_baselines": historical_baselines,
                "results": results,
            }
        ),
        encoding="utf-8",
    )


def main() -> int:
    parser = argparse.ArgumentParser(description="Run isolated WPT regression confirmation.")
    parser.add_argument("--baseline", type=Path, required=True)
    parser.add_argument("--reports", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--check-only", action="store_true")
    mode.add_argument("--candidate-runtime", type=Path)
    parser.add_argument("--baseline-runtime", type=Path)
    parser.add_argument("--historical-runtimes", type=Path)
    parser.add_argument("--seed-wpt-regression", default="")
    args = parser.parse_args()

    previous = read_statuses(args.baseline / "wpt-statuses.json", key="")
    candidates, _ = wpt_candidates(
        previous,
        wpt_statuses(args.reports),
        args.seed_wpt_regression,
        read_nightly_report(args.baseline),
    )
    historical_runs = sorted(
        {
            run_id
            for entries in list(wpt_files(candidates).values())[:WPT_RERUN_LIMIT]
            for entry in entries
            if (run_id := entry.get("baseline_run")) and re.fullmatch(r"[0-9]+", run_id)
        }
    )
    if args.check_only:
        if not candidates:
            write_confirmation(args.output, False, {}, {})
        print(f"has-candidates={'true' if candidates else 'false'}")
        print(f"historical-runs={' '.join(historical_runs)}")
        return 0

    historical_baselines, runtimes = {}, {}
    if args.historical_runtimes:
        for run_id in historical_runs:
            directory = args.historical_runtimes / run_id
            if (directory / "expired").is_file():
                historical_baselines[run_id] = False
            elif (directory / "Install/bin/ladybird").is_file() and (
                directory / "Install/bin/ladybird-driver"
            ).is_file():
                historical_baselines[run_id] = True
                runtimes[run_id] = directory / "Install"

    confirmed, unconfirmed = confirm_wpt_regressions(
        candidates,
        wpt_rerunner(args.output, args.candidate_runtime, args.baseline_runtime, runtimes),
        bool(args.baseline_runtime),
        historical_baselines,
    )
    results = {
        entry["test"]: {key: entry[key] for key in ("reruns", "reason") if key in entry}
        for entry in [*confirmed, *unconfirmed]
    }
    write_confirmation(args.output, bool(args.baseline_runtime), results, historical_baselines)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
