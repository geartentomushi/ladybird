# Copyright (c) 2026-present, the Ladybird developers.
#
# SPDX-License-Identifier: BSD-2-Clause

import argparse
import html
import json
import os
import re
import subprocess
import time

from collections import Counter
from collections.abc import Callable
from pathlib import Path
from typing import Optional
from unicodedata import category
from urllib.parse import unquote

PASS_STATUSES = {"wpt": {"OK", "PASS"}, "test262": {"PASSED"}, "sites": {"PASS"}}
SKIP_STATUSES = {"NOTRUN", "SKIP", "SKIPPED"}
WPT_TEST_CHANGE_LABEL = "upstream test changed"
WPT_CHECKOUT_PATH = "Tests/LibWeb/WPT/wpt"
WPT_RERUN_ATTEMPTS = 3
WPT_RERUN_LIMIT = 50
WPT_RERUN_TIMEOUT = 120
WPT_RERUN_BUDGET = 25 * 60
WPT_KNOWN_FLAKY_FILE_TIMEOUTS = {
    "/navigation-timing/prefetch-transfer-size-executor.html",
    "/web-based-payment-handler/untrusted-event.https.html",
    "/webrtc/RTCPeerConnection-explicit-rollback-iceGatheringState.html",
}
WPT_KNOWN_FILE_TIMEOUTS = {
    # Upstream ff166bbf05 skips the load event when window.stop() runs after parsing, as Chrome does (Firefox still
    # fires it). The page then navigates to about:blank, so the harness never sees the crash test's own load.
    json.dumps(["", "/html/semantics/document-metadata/the-link-element/link-error-handler-triggers-abort-crash.html"]),
}
WPT_KNOWN_SUBTEST_FAILURES = {
    # Upstream e212002ffb lays out a legend outside a fieldset according to its own display, as the HTML rendering rules
    # expect, so a standalone legend's @starting-style display: inline now starts a display transition. Chrome blockifies
    # every legend; Firefox keeps standalone legends inline but passes only because it does not transition display.
    json.dumps(
        [
            "",
            "/css/css-transitions/starting-style-adjustment.html",
            "The display property in <legend> @starting-style should be blockified so no transition should start",
        ]
    ),
    # Upstream now supports ident() and random-item(), which exposes a fork master bug: animation-tainted custom
    # properties are not ignored by animation properties (animation-name: var(--animated) also uses the value, unlike
    # Chrome). Master's old pass was vacuous: it parsed neither function, so animation-name fell back to none.
    json.dumps(
        [
            "",
            "/css/css-values/ident-function-taint-animation.html",
            "ident() preserves animation taint so animation-name uses its fallback",
        ]
    ),
    json.dumps(
        [
            "",
            "/css/css-values/random-item-taint-animation.html",
            "animation taint from the selected item makes animation-name use its fallback",
        ]
    ),
    json.dumps(
        [
            "",
            "/css/css-values/random-item-taint-animation.html",
            "animation taint from the <random-key> makes animation-name use its fallback",
        ]
    ),
    # Upstream 1b1e4481f90 makes clients.get() wait for the client to be execution ready, as the spec says.
    # The test's worker awaits get() before it answers the navigation, so the frame never loads; Chrome fails too.
    # The old pass was vacuous: no message ever arrived, so messageData stayed undefined.
    json.dumps(
        [
            "",
            "/service-workers/service-worker/controlled-iframe-postMessage.https.html",
            "Verify frame does not get all messages if not setting event listener early",
        ]
    ),
    # Nightly camera permission is "prompt", so getUserMedia is denied.
    # The test happened to pass in 50023844450 but failed on the same commit in 49971178898.
    json.dumps(
        [
            "",
            "/mediacapture-extensions/GUM-eyeGazeCorrection.https.html",
            "Test applyConstraints() with eyeGazeCorrection",
        ]
    ),
    # Upstream 9676217c76 deliberately gives images without alt the image role.
    # Chrome and Firefox fail the same five cases; w3c/aria#2221 is still open.
    *(
        json.dumps(["", "/html-aam/img-src-srcset-roles.tentative.html", name])
        for name in (
            "el-img-empty-src-and-no-name",
            "el-img-empty-src-and-srcset-and-no-name",
            "el-img-empty-srcset-and-no-name",
            "el-img-empty-title-no-src-or-srcset",
            "el-img-no-src-srcset-and-no-name",
        )
    ),
    # Upstream ddcb97cdb2 deliberately serializes CSS numbers with six significant digits, as Chrome does.
    json.dumps(
        [
            "",
            "/css/css-easing/linear-timing-functions-syntax.html",
            "Property animation-timing-function value 'linear(0, 1.3, 1, 0.92, 1, 0.99, 1, 1.004, 0.998, 1 100% 100%)'",
        ]
    ),
    # The spec exposes microphone info after video capture if microphone permission is granted: https://w3c.github.io/mediacapture-main/#set-device-information-exposure
    json.dumps(
        [
            "",
            "/mediacapture-streams/MediaDevices-enumerateDevices.https.html",
            "mediaDevices.enumerateDevices() is working - after video capture",
        ]
    ),
    # Upstream a2d112bc2f1 deliberately returns XMLDocument for XML MIME types.
    # https://github.com/whatwg/html/issues/11372
    *(
        json.dumps(
            [
                "",
                "/domparsing/DOMParser-parseFromString-xml.html",
                f"XMLDocument interface for {parsed} parsed document with type {mime_type}",
            ]
        )
        for parsed in ("correctly", "incorrectly")
        for mime_type in ("application/xhtml+xml", "application/xml", "image/svg+xml", "text/xml")
    ),
    # Upstream 218813a29d6 restricts HTML form rules to HTML elements.
    # This test compares the real select and its descendants with non-HTML clones.
    *(
        json.dumps(
            [
                "",
                "/html/rendering/widgets/the-select-element/select-as-listbox-default-styles.tentative.html",
                f"{element} - {property_name}",
            ]
        )
        for element, properties in (
            (
                '<select multiple=""><option>1',
                (
                    "background-color",
                    *(
                        f"border-{side}-{part}"
                        for side in ("top", "right", "bottom", "left")
                        for part in ("color", "style", "width")
                    ),
                    "cursor",
                    "font-size",
                    "padding-bottom",
                    "padding-top",
                    "user-select",
                    "vertical-align",
                    "white-space",
                ),
            ),
            ('<optgroup label="2"><option>3 (in <select multiple="">)', ("cursor", "font-size", "white-space")),
            *(
                (option, ("cursor", "font-size", "padding-left", "padding-right", "user-select", "white-space"))
                for option in (
                    '<option>1 (in <select multiple="">)',
                    '<option>3 (in <select multiple=""><optgroup label="2">)',
                )
            ),
        )
        for property_name in properties
    ),
    # Upstream 218813a29d6 scopes html|textarea to HTML; Chrome fails the same way.
    json.dumps(["", "/html/rendering/non-replaced-elements/form-controls/resets.html", "<textarea> - overflow"]),
    # Upstream 0695f04ddde uses inherited text-align to position legends, matching Chrome.
    # https://github.com/LadybirdBrowser/ladybird/issues/17287
    *(
        json.dumps(
            [
                "",
                "/html/rendering/non-replaced-elements/the-fieldset-and-legend-elements/legend-align.html",
                name,
            ]
        )
        for name in ('div[style="text-align: center"] legend', 'div[style="text-align: center"][align=center] legend')
    ),
    # Upstream b04cc3b238e deliberately allows this assignment for web compatibility.
    json.dumps(
        [
            "",
            "/third_party/test262/test/language/identifier-resolution/assign-to-global-undefined.test262.strict.html",
            "Test",
        ]
    ),
    # WPT 378208ebc4 fixed false passes in subresource.py and stash_responder_wsh.py.
    # The 14 meta/unset cases use opaque-origin data: SharedWorkers, which do not
    # restrict mixed content per https://w3c.github.io/webappsec-mixed-content/#categorize-settings-object.
    # Chrome fails all 14. The 32 opt-in cases expose the unimplemented, obsolete
    # block-all-mixed-content CSP directive.
    *(
        json.dumps(
            [
                "",
                f"/mixed-content/gen/sharedworker-{worker_type}-data.{variant}/{api}.https.html",
                f"Mixed-Content: Expects blocked for {api} to {origin} origin and "
                f"{redirect} redirection from https context.",
            ]
        )
        for worker_types, variant, apis, http_redirects in (
            (("classic", "module"), "http-rp/opt-in", ("fetch", "websocket", "xhr"), ("keep-scheme", "no-redirect")),
            (("classic", "module"), "meta/opt-in", ("fetch", "websocket", "xhr"), ("no-redirect",)),
            (("classic",), "meta/unset", ("fetch", "websocket", "xhr"), ("keep-scheme", "no-redirect")),
            (("module",), "meta/unset", ("fetch",), ("keep-scheme", "no-redirect")),
        )
        for worker_type in worker_types
        for api in apis
        for origin in (("same-ws", "cross-ws") if api == "websocket" else ("same-http", "cross-http"))
        for redirect in (("no-redirect",) if api == "websocket" else http_redirects)
    ),
    # Upstream 8d2009fdd3a0 retargets removed hover targets. Firefox fires the
    # same events and Chrome also fails. Ladybird flips between PASS and FAIL.
    json.dumps(
        [
            "",
            "/uievents/mouse/mouse_boundary_events_after_reappending_last_over_target.tentative.html",
            "After re-appending the last over element to the deepest mouseenter target without the original parent "
            "after mouseover, mouse boundary events should not be fired",
        ]
    ),
    # Upstream 64abc20e98 extends a selection left or right in the paragraph's direction, not the text run's.
    # Chrome gives the same offsets and also extends a selection outside the focused editing host.
    *(
        json.dumps(["", "/selection/bidi/modify-extend-by-character.html", f"{text}: extend {side} 2 chars"])
        for text in ("RTL text in LTR paragraph", "LTR text in RTL paragraph")
        for side in ("left", "right")
    ),
    json.dumps(
        [
            "",
            "/selection/contenteditable/selection-outside-focused-editing-host.tentative.html",
            "Modifying selection should do nothing",
        ]
    ),
    # Upstream c8d21c4c95 drops the native select padding once author styles devolve the widget; Chrome has no
    # padding there either. The ref's inline select then sits 1px lower in its line than the flex item.
    json.dumps(["", "/css/css-flexbox/select-element-zero-height-002.html"]),
    # Upstream 1ccd70f810 gives emoji their emoji presentation by default. Outside forced colors the test's
    # emoji no longer match the ref's text-style ones; Chrome with an emoji font fails the same way.
    json.dumps(["", "/forced-colors-mode/forced-colors-mode-57.html"]),
}
WptRerun = Callable[[str, str, float], dict[str, str]]
SITE_BASELINE_STATUSES = {
    "success": "PASS",
    "timeout": "FAIL",
    "crash": "FAIL",
    "load-error": "FAIL",
    "harness-error": "SKIP",
}


def wpt_statuses(reports: Path) -> dict[str, str]:
    statuses: dict[str, str] = {}
    shards = sorted(reports.glob("wpt-*.json"))
    if not shards:
        raise ValueError("No WPT shard reports")
    for shard in shards:
        statuses.update(read_wpt_report(shard))
    return statuses


def read_wpt_report(path: Path) -> dict[str, str]:
    statuses = {}
    completed = False
    with path.open(encoding="utf-8") as stream:
        for line in stream:
            for test in json.loads(line)["results"]:
                key = [test.get("subsuite", ""), test["test"]]
                if test["status"]:
                    statuses[json.dumps(key)] = test["status"]
                    completed = True
                for subtest in test["subtests"]:
                    statuses[json.dumps([*key, subtest["name"]])] = subtest["status"]
    if not completed:
        raise ValueError(f"No completed WPT tests in {path.name}")
    return statuses


def wpt_rerunner(
    output: Path,
    candidate: Path,
    baseline: Optional[Path],
    historical_runtimes: dict[str, Path],
) -> WptRerun:
    directory = output.resolve() / "wpt-reruns"
    runtimes = {"candidate": candidate, "baseline": baseline, **historical_runtimes}
    sequence = 0

    def run(test_id: str, browser: str, timeout: float) -> dict[str, str]:
        nonlocal sequence
        sequence += 1
        directory.mkdir(parents=True, exist_ok=True)
        report = directory / f"{sequence:03d}-{browser}.json"
        log = report.with_suffix(".log")
        binaries = runtimes[browser].resolve() / "bin"
        env = {
            **os.environ,
            "BUILD_LADYBIRD": "false",
            "PARALLEL_INSTANCES": "1",
            "WPT_PROCESSES": "1",
            "LADYBIRD_BINARY": str(binaries / "ladybird"),
            "WEBDRIVER_BINARY": str(binaries / "ladybird-driver"),
        }
        try:
            with log.open("w", encoding="utf-8") as stream:
                stream.write(f"{browser}: {test_id}\n")
                stream.flush()
                subprocess.run(
                    [
                        "timeout",
                        "--kill-after=5s",
                        str(timeout),
                        str(Path(__file__).resolve().with_name("WPT.sh")),
                        "run",
                        "--no-fail-on-unexpected",
                        "--log-wptreport",
                        str(report),
                        test_id,
                    ],
                    env=env,
                    stdout=stream,
                    stderr=subprocess.STDOUT,
                    check=True,
                )
            return read_wpt_report(report)
        except (OSError, subprocess.CalledProcessError, ValueError, TypeError, KeyError) as error:
            print(f"WPT rerun unavailable; see {log.name}: {error}")
            return {}

    return run


def wpt_completed(status: Optional[str]) -> bool:
    return bool(status and status not in SKIP_STATUSES)


def wpt_failed(status: Optional[str]) -> bool:
    return wpt_completed(status) and status not in PASS_STATUSES["wpt"]


def safe_wpt_test_id(test_id: object) -> bool:
    if not isinstance(test_id, str) or not test_id.startswith("/") or any(category(char) == "Cc" for char in test_id):
        return False

    checkout = os.environ.get("WPT_SOURCE_DIR")
    if not checkout:
        source = os.environ.get("LADYBIRD_SOURCE_DIR", "")
        if not os.path.isdir(source):
            source = str(Path(__file__).resolve().parents[1])
        checkout = f"{source}/{WPT_CHECKOUT_PATH}"

    # Match WPT.sh's construct_test_list, including the first checkout marker in a query.
    selection = test_id.removeprefix(f"{checkout}/")
    _, marker, suffix = selection.partition(f"{WPT_CHECKOUT_PATH}/")
    if marker:
        selection = suffix
    selection = selection.removeprefix("http://wpt.live/").removeprefix("https://wpt.live/")
    return bool(selection) and not selection.startswith("-")


def wpt_files(candidates: list[dict]) -> dict[str, list[dict]]:
    pending = {}
    for entry in candidates:
        test_id = json.loads(entry["test"])[1]
        if safe_wpt_test_id(test_id):
            pending.setdefault(test_id, []).append(entry)
    return pending


def unsafe_wpt_finding(entry: dict) -> dict:
    return {
        **entry,
        "reruns": {"candidate": [], "baseline": []},
        "confirmation": "inconclusive",
        "reason": "unsafe WPT test ID",
    }


def wpt_baseline_browser(entry: dict) -> str:
    return (entry.get("baseline_run") or "") if entry.get("carried") else "baseline"


def confirm_wpt_regressions(
    candidates: list[dict],
    rerun: Optional[WptRerun],
    baseline: bool,
    historical_baselines: Optional[dict[str, bool]] = None,
) -> tuple[list[dict], list[dict]]:
    baseline_states = {"baseline": baseline, **(historical_baselines or {})}
    passing = PASS_STATUSES["wpt"]
    deadline = time.monotonic() + WPT_RERUN_BUDGET
    confirmed = []
    unconfirmed = [
        unsafe_wpt_finding(entry) for entry in candidates if not safe_wpt_test_id(json.loads(entry["test"])[1])
    ]
    for index, (test_id, entries) in enumerate(wpt_files(candidates).items()):
        baselines = dict.fromkeys(wpt_baseline_browser(entry) for entry in entries)
        browsers = ["candidate", *(browser for browser in baselines if baseline_states.get(browser))]
        evidence: dict[str, list[dict[str, str]]] = {browser: [] for browser in browsers}
        reason = None
        if rerun is None:
            reason = "candidate runtime unavailable"
        elif index >= WPT_RERUN_LIMIT:
            reason = "test limit reached"
        else:
            for _ in range(WPT_RERUN_ATTEMPTS):
                for browser in browsers:
                    remaining = deadline - time.monotonic()
                    if remaining <= 0:
                        reason = "time budget exhausted"
                        break
                    report = rerun(test_id, browser, min(remaining, WPT_RERUN_TIMEOUT))
                    if browser == "candidate":
                        for entry in entries:
                            key = entry["test"]
                            if entry.get("seeded") and wpt_completed(report.get(key)):
                                report = {**report, key: "FAIL"}
                    evidence[browser].append(report)
                    if browser == "candidate" and all(
                        any(report.get(entry["test"]) in passing for report in evidence["candidate"])
                        for entry in entries
                    ):
                        break
                else:
                    continue
                break

        for entry in entries:
            browser = wpt_baseline_browser(entry)
            attempts = {
                "candidate": [report.get(entry["test"]) for report in evidence["candidate"]],
                "baseline": [report.get(entry["test"]) for report in evidence.get(browser, [])],
            }
            finding = classify_wpt_reruns(entry, attempts, baseline_states.get(browser), reason)
            (confirmed if finding["confirmation"] == "confirmed" else unconfirmed).append(finding)
    return confirmed, unconfirmed


def classify_wpt_reruns(entry: dict, attempts: dict, baseline: Optional[bool], reason: Optional[str]) -> dict:
    subsuite, test_id, *subtests = json.loads(entry["test"])
    if not safe_wpt_test_id(test_id):
        return unsafe_wpt_finding(entry)
    passing = PASS_STATUSES["wpt"]
    after, before = attempts["candidate"], attempts["baseline"]
    finding = {**entry, "reruns": attempts}
    if entry.get("carried") and baseline is False:
        finding["baseline_unavailable"] = True
    if (
        not subsuite
        and not subtests
        and entry["after"] == "TIMEOUT"
        and test_id in WPT_KNOWN_FLAKY_FILE_TIMEOUTS
        and all(status in ("OK", "TIMEOUT") for status in after)
    ):
        finding.update(confirmation="flaky", reason="known intermittent file timeout")
    elif any(status in passing for status in after):
        finding["confirmation"] = "flaky"
    elif any(wpt_failed(status) for status in before):
        finding["confirmation"] = "baseline-also-fails"
    elif (
        len(after) == WPT_RERUN_ATTEMPTS
        and all(wpt_failed(status) for status in after)
        and (
            baseline is False
            or (baseline is True and len(before) == WPT_RERUN_ATTEMPTS and all(status in passing for status in before))
        )
    ):
        finding["confirmation"] = "confirmed"
    else:
        finding.update(
            confirmation="inconclusive",
            reason=reason
            or ("original baseline not verified" if baseline is None else "missing or skipped rerun result"),
        )
    return finding


def classify_wpt_confirmation(candidates: list[dict], evidence: dict) -> tuple[list[dict], list[dict]]:
    confirmed, unconfirmed = [], []
    historical_baselines = evidence.get("historical_baselines", {})
    for entry in candidates:
        row = evidence["results"].get(entry["test"], {})
        attempts = row.get("reruns", {}) if isinstance(row, dict) else {}
        if not isinstance(attempts, dict) or not all(
            isinstance(items := attempts.get(browser), list)
            and len(items) <= WPT_RERUN_ATTEMPTS
            and all(status is None or isinstance(status, str) for status in items)
            for browser in ("candidate", "baseline")
        ):
            attempts = {"candidate": [], "baseline": []}
        reason = row.get("reason") if isinstance(row, dict) else None
        if not row:
            reason = "missing confirmation evidence"
        baseline = (
            historical_baselines.get(wpt_baseline_browser(entry)) if entry.get("carried") else evidence["baseline"]
        )
        finding = classify_wpt_reruns(
            entry,
            attempts,
            baseline,
            reason if isinstance(reason, str) else None,
        )
        (confirmed if finding["confirmation"] == "confirmed" else unconfirmed).append(finding)
    return confirmed, unconfirmed


def read_statuses(path: Path, key: str = "results") -> dict[str, str]:
    data = json.loads(path.read_text(encoding="utf-8"))
    statuses = data[key] if key else data
    if not isinstance(statuses, dict) or not statuses:
        raise ValueError(f"No per-test statuses in {path}")
    if not all(isinstance(status, str) and status for status in statuses.values()):
        raise ValueError(f"Invalid per-test status in {path}")
    return statuses


def regressions(suite: str, previous: dict[str, str], current: dict[str, str]) -> list[dict[str, str]]:
    passing = PASS_STATUSES[suite]
    return [
        {"test": test, "before": previous[test], "after": status}
        for test, status in sorted(current.items())
        if previous.get(test) in passing and status not in passing and status not in SKIP_STATUSES
    ]


def read_nightly_report(directory: Path) -> dict:
    path = directory / "regressions.json"
    return json.loads(path.read_text(encoding="utf-8")) if path.is_file() else {}


def wpt_candidates(
    previous: dict[str, str],
    current: dict[str, str],
    seed: str,
    previous_report: dict,
) -> tuple[list[dict], bool]:
    unchecked, attempted = [], []
    for finding in previous_report.get("suites", {}).get("wpt", {}).get("unconfirmed_regressions", []):
        if finding["confirmation"] != "inconclusive" or finding.get("seeded"):
            continue
        test = finding["test"]
        if wpt_failed(previous.get(test)) and wpt_failed(current.get(test)):
            baseline_run = (
                finding.get("baseline_run") if finding.get("carried") else previous_report.get("baseline_run")
            )
            entry = {
                "test": test,
                "before": finding["before"],
                "after": current[test],
                "carried": True,
                "baseline_run": baseline_run,
            }
            if finding.get("rerun_attempted") or finding["reruns"]["candidate"]:
                entry["rerun_attempted"] = True
                if "last_attempted_run_number" in finding:
                    entry["last_attempted_run_number"] = finding["last_attempted_run_number"]
                attempted.append(entry)
            else:
                unchecked.append(entry)
    attempted.sort(key=lambda entry: entry.get("last_attempted_run_number", 0))
    candidates = [
        entry
        for entry in [*regressions("wpt", previous, current), *unchecked, *attempted]
        if not (entry["test"] in WPT_KNOWN_SUBTEST_FAILURES and entry["after"] == "FAIL")
        and not (entry["test"] in WPT_KNOWN_FILE_TIMEOUTS and entry["after"] == "TIMEOUT")
    ]
    if not seed:
        return candidates, True
    key = json.dumps(["", seed])
    if not wpt_completed(current.get(key)) or previous.get(key) not in PASS_STATUSES["wpt"]:
        return candidates, False
    return [
        {"test": key, "before": previous[key], "after": "FAIL", "seeded": True},
        *(entry for entry in candidates if entry["test"] != key),
    ], True


def markdown_code_span(text: str) -> str:
    text = " ".join(text.splitlines())
    fence = "`" * (max(map(len, re.findall(r"`+", text)), default=0) + 1)
    return f"{fence} {text} {fence}"


def wpt_test_changed(test: str, changed_files: set[str]) -> bool:
    test_id = json.loads(test)[1]
    if not isinstance(test_id, str):
        return False
    path = unquote(re.split(r"[?#]", test_id, maxsplit=1)[0]).lstrip("/")
    if path in changed_files:
        return True

    if any_variant := re.fullmatch(r"(.+)\.any(?:\.[^/]+)?\.html", path):
        stem = any_variant[1]
        if f"{stem}.any.js" in changed_files:
            return True
        if stem.endswith(".https") and f"{stem[:-6]}.any.js" in changed_files:
            return True
    elif path.endswith((".window.html", ".worker.html")) and f"{path[:-5]}.js" in changed_files:
        return True

    stem, _, extension = path.rpartition(".")
    return extension in {"html", "htm", "xhtml", "svg"} and any(
        f"{stem}{suffix}.{extension}" in changed_files for suffix in ("-ref", "-notref")
    )


def summarize(
    baseline: Path,
    reports: Path,
    output: Path,
    run_id: str,
    results: dict[str, str],
    revisions: dict[str, str],
    site_baseline: Optional[Path] = None,
    wpt_changed_files: Optional[set[str]] = None,
    wpt_rerun: Optional[WptRerun] = None,
    wpt_baseline_reruns: bool = False,
    seed_wpt_regression: str = "",
    wpt_confirmation: Optional[dict] = None,
    wpt_historical_baselines: Optional[dict[str, bool]] = None,
    run_number: int = 0,
) -> tuple[str, int, int, int]:
    output.mkdir(parents=True, exist_ok=True)
    previous_label = f"nightly run {run_id}" if run_id else "none (first retained run)"
    lines = ["# Nightly compatibility", "", f"Comparison baseline: {previous_label}", ""]
    previous_report = read_nightly_report(baseline)
    previous_revisions = previous_report.get("revisions", {})
    previous_revisions.setdefault("wpt", "")
    for name, revision in revisions.items():
        lines.append(f"- {name} revision: <code>{html.escape(revision or 'unavailable')}</code>")
    baseline_wpt_revision = previous_revisions["wpt"] or "unavailable"
    lines.append(f"- Baseline WPT revision: <code>{html.escape(baseline_wpt_revision)}</code>")
    lines.append("")
    suites = {}
    hard_count = soft_count = errors = 0
    for suite, result in results.items():
        detail: dict = {"result": result, "regressions": []}
        suites[suite] = detail
        lines.append(f"## {suite}")
        if suite == "sites" and result == "skipped":
            lines.extend(["Top-100 sites harness not available or build did not finish; no site comparison.", ""])
            continue
        if result != "success":
            errors += 1
            lines.extend([f"Suite did not complete ({result}). See the job logs.", ""])
            continue

        try:
            if suite == "wpt":
                current = wpt_statuses(reports)
            else:
                path = reports / ("sites/sites.json" if suite == "sites" else "test262.json")
                current = read_statuses(path)
            previous_path = baseline / f"{suite}-statuses.json"
            found_baseline = previous_path.is_file()
            previous = read_statuses(previous_path, key="") if found_baseline else {}
            if suite == "sites" and not found_baseline and site_baseline and site_baseline.is_file():
                rows = json.loads(site_baseline.read_text(encoding="utf-8"))["sites"]
                previous = {row["url"]: SITE_BASELINE_STATUSES[row["status"]] for row in rows}
                found_baseline = True
                detail["baseline_source"] = "committed"
                lines.extend(["Comparison baseline: committed top-sites baseline.", ""])
        except (OSError, ValueError, TypeError, KeyError) as error:
            errors += 1
            detail["result"] = "invalid-report"
            detail["error"] = str(error)
            lines.extend([f"Could not read report: <code>{html.escape(str(error))}</code>", ""])
            continue

        (output / f"{suite}-statuses.json").write_text(json.dumps(current), encoding="utf-8")
        if suite == "wpt":
            new, seed_valid = wpt_candidates(previous, current, seed_wpt_regression, previous_report)
            if seed_wpt_regression:
                lines.append(f"Requested synthetic WPT regression: {markdown_code_span(seed_wpt_regression)}.")
                if not seed_valid:
                    errors += 1
                    lines.append(
                        "Cannot seed: the test needs a completed candidate result and a passing baseline result."
                    )
        else:
            new = regressions(suite, previous, current)
        detail.update(compared=found_baseline, tests=len(current))
        if not found_baseline:
            lines.extend([f"Recorded first baseline ({len(current):,} results); no comparison yet.", ""])
            continue

        soft = suite == "sites"
        label = "site regressions (advisory)" if soft else "new regressions"
        previous_revision = previous_revisions.get(suite)
        current_revision = revisions.get(suite)
        if new and previous_revision and current_revision and previous_revision != current_revision:
            detail["suite_revision_change"] = {"before": previous_revision, "after": current_revision}
            label += f" — test suite changed (rev {html.escape(previous_revision)}→{html.escape(current_revision)})"
            if suite == "wpt" and wpt_changed_files:
                for entry in new:
                    if wpt_test_changed(entry["test"], wpt_changed_files):
                        entry["label"] = WPT_TEST_CHANGE_LABEL
        if suite == "wpt" and new:
            if wpt_confirmation is not None:
                new, unconfirmed = classify_wpt_confirmation(new, wpt_confirmation)
                candidate_only = not wpt_confirmation["baseline"]
            else:
                new, unconfirmed = confirm_wpt_regressions(
                    new,
                    wpt_rerun,
                    wpt_baseline_reruns,
                    wpt_historical_baselines,
                )
                candidate_only = wpt_rerun and not wpt_baseline_reruns
            if run_number:
                for entry in unconfirmed:
                    if entry["confirmation"] == "inconclusive" and entry["reruns"]["candidate"]:
                        entry["last_attempted_run_number"] = run_number
            detail["unconfirmed_regressions"] = unconfirmed
            if candidate_only:
                lines.append("Baseline runtime unavailable; confirmation uses candidate reruns only.")
            if unconfirmed:
                counts = Counter(entry["confirmation"] for entry in unconfirmed)
                counts_text = ", ".join(f"{count:,} {kind}" for kind, count in sorted(counts.items()))
                lines.append(f"Excluded from regressions: {counts_text}. See regressions.json for details.")
                if counts["inconclusive"]:
                    lines.append(
                        "Inconclusive WPT findings will be retried against future candidates if they still fail."
                    )
                if any(entry.get("seeded") for entry in unconfirmed):
                    errors += 1
                    lines.append("The synthetic WPT regression could not be confirmed.")

        detail["regressions"] = new
        if soft:
            soft_count += len(new)
        else:
            hard_count += len(new)
        lines.extend([f"{len(current):,} results; **{len(new):,} {label}**.", ""])
        displayed = new[:25] + [entry for entry in new[25:] if "label" in entry]
        for entry in displayed:
            annotation = f" — {entry['label']}" if "label" in entry else ""
            if entry.get("seeded"):
                annotation += " — seeded (synthetic)"
            if entry.get("baseline_unavailable"):
                annotation += " — original baseline runtime expired; candidate-only confirmation"
            lines.append(
                f"- {markdown_code_span(entry['test'])}: "
                f"{html.escape(entry['before'])} → {html.escape(entry['after'])}{annotation}"
            )
        if len(new) > len(displayed):
            lines.append("- See regressions.json for the complete list.")
        lines.append("")

    summary = "\n".join(lines)
    (output / "nightly-summary.md").write_text(summary, encoding="utf-8")
    (output / "regressions.json").write_text(
        json.dumps(
            {
                "baseline_run": run_id or None,
                "revisions": revisions,
                "baseline_revisions": previous_revisions,
                "suites": suites,
            },
            indent=2,
        )
        + "\n",
        encoding="utf-8",
    )
    return summary, hard_count, soft_count, errors


def main() -> int:
    parser = argparse.ArgumentParser(description="Summarize nightly compatibility regressions.")
    parser.add_argument("--baseline", type=Path, required=True)
    parser.add_argument("--reports", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--baseline-run", default="")
    parser.add_argument("--site-baseline", type=Path)
    parser.add_argument("--wpt-changed-files", type=Path)
    parser.add_argument("--seed-wpt-regression", default="")
    parser.add_argument("--wpt-confirmation", type=Path)
    for suite in PASS_STATUSES:
        parser.add_argument(f"--{suite}", required=True)
    for name in ("browser", "wpt", "test262"):
        parser.add_argument(f"--{name}-revision", required=True)
    args = parser.parse_args()
    confirmation = None
    if args.wpt_confirmation and args.wpt_confirmation.is_file():
        try:
            confirmation = json.loads(args.wpt_confirmation.read_text(encoding="utf-8"))
            if type(confirmation["baseline"]) is not bool or not isinstance(confirmation["results"], dict):
                raise ValueError("Invalid WPT confirmation")
            historical_baselines = confirmation.get("historical_baselines", {})
            if not isinstance(historical_baselines, dict) or any(
                type(state) is not bool for state in historical_baselines.values()
            ):
                raise ValueError("Invalid historical baseline availability")
        except (OSError, ValueError, TypeError, KeyError):
            print("::warning::Invalid WPT confirmation artifact; WPT candidates remain inconclusive.")
            confirmation = None

    summary, hard, soft, errors = summarize(
        args.baseline,
        args.reports,
        args.output,
        args.baseline_run,
        {suite: getattr(args, suite) for suite in PASS_STATUSES},
        {name: getattr(args, f"{name}_revision") for name in ("browser", "wpt", "test262")},
        args.site_baseline,
        (
            set(os.fsdecode(args.wpt_changed_files.read_bytes()).split("\0")) - {""}
            if args.wpt_changed_files and args.wpt_changed_files.is_file()
            else None
        ),
        seed_wpt_regression=args.seed_wpt_regression,
        wpt_confirmation=confirmation,
        run_number=int(os.environ.get("GITHUB_RUN_NUMBER", "0")),
    )
    if summary_path := os.environ.get("GITHUB_STEP_SUMMARY"):
        with open(summary_path, "a", encoding="utf-8") as stream:
            stream.write(summary)
    else:
        print(summary)
    if hard:
        print(f"::error::{hard} compatibility regressions; see the nightly summary and regressions.json.")
    if errors:
        print(f"::error::{errors} suites did not yield valid results; see the nightly summary.")
    if soft:
        print(f"::warning::{soft} top-site regressions; live-site flips are advisory.")
    return int(bool(hard or errors))


if __name__ == "__main__":
    raise SystemExit(main())
