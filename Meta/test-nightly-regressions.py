# Copyright (c) 2026-present, the Ladybird developers.
#
# SPDX-License-Identifier: BSD-2-Clause

import json
import math
import os
import tempfile
import unittest

from pathlib import Path
from unittest.mock import patch

from nightly_regressions import classify_wpt_confirmation
from nightly_regressions import confirm_wpt_regressions
from nightly_regressions import summarize
from nightly_regressions import wpt_candidates


def repeat_wpt_regression(test_id, browser, timeout):
    return {json.dumps(["", test_id, "assertion"]): "FAIL" if browser == "candidate" else "PASS"}


class NightlyRegressionsTest(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)
        self.reports = self.root / "reports"
        self.results = {"wpt": "success", "test262": "success", "sites": "success"}
        self.revisions = {"browser": "browser-a", "wpt": "wpt-a", "test262": "test262-a"}

    def write_json(self, relative_path, data):
        path = self.reports / relative_path
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(json.dumps(data) + "\n", encoding="utf-8")

    def write_reports(self, wpt="PASS", test262="PASSED", sites="PASS"):
        self.write_json(
            "wpt-1.json",
            {
                "results": [
                    {
                        "test": "/example.html",
                        "subsuite": "",
                        "status": "OK",
                        "subtests": [{"name": "assertion", "status": wpt}],
                    }
                ]
            },
        )
        self.write_json("wpt-2.json", {"results": [{"test": "/ref.html", "status": "PASS", "subtests": []}]})
        self.write_json("test262.json", {"results": {"test.js": test262}})
        self.write_json("sites/sites.json", {"results": {"https://example.com/": sites}})

    def test_first_night_records_baseline_even_with_known_failures(self):
        self.write_reports(wpt="FAIL", test262="FAILED")
        output = self.root / "baseline"
        summary, hard, soft, errors = summarize(
            self.root / "none", self.reports, output, "", self.results, self.revisions
        )
        self.assertEqual((hard, soft, errors), (0, 0, 0))
        self.assertIn("Recorded first baseline", summary)
        self.assertIn("- wpt revision: <code>wpt-a</code>", summary)
        self.assertIn("- Baseline WPT revision: <code>unavailable</code>", summary)
        data = json.loads((output / "regressions.json").read_text(encoding="utf-8"))
        self.assertEqual(data["revisions"]["wpt"], "wpt-a")
        self.assertEqual(data["baseline_revisions"]["wpt"], "")

    def test_wpt_subtests_and_test262_regressions_are_hard_but_sites_are_soft(self):
        self.write_reports()
        baseline = self.root / "baseline"
        output = self.root / "output"
        summarize(self.root / "none", self.reports, baseline, "", self.results, self.revisions)
        self.write_reports(wpt="FAIL", test262="TIMEOUT_ERROR", sites="FAIL")
        summary, hard, soft, errors = summarize(
            baseline,
            self.reports,
            output,
            "12",
            self.results,
            self.revisions,
            wpt_rerun=repeat_wpt_regression,
            wpt_baseline_reruns=True,
        )
        self.assertEqual((hard, soft, errors), (2, 1, 0))
        self.assertIn("site regressions (advisory)", summary)
        data = json.loads((output / "regressions.json").read_text(encoding="utf-8"))
        self.assertEqual(data["baseline_run"], "12")
        [regression] = data["suites"]["wpt"]["regressions"]
        self.assertEqual(json.loads(regression["test"]), ["", "/example.html", "assertion"])
        self.assertEqual(regression["after"], "FAIL")

    def test_only_reproduced_wpt_changes_are_counted(self):
        statuses = {
            "/baseline-also-fails.html": ([["FAIL", "FAIL"]] * 3, [["FAIL", "FAIL"]] * 3),
            "/flaky.html?variant": ([["ERROR", "FAIL"], ["OK", "PASS"]], [["OK", "PASS"]]),
            "/missing.html": ([["SKIP", None]] * 3, [["OK", None]] * 3),
            "/seeded.html": ([["ERROR", "FAIL"]] * 3, [["OK", "PASS"]] * 3),
            "/unverified.html": ([], []),
        }

        def write_wpt(file_status, subtest_status):
            self.write_json(
                "wpt-1.json",
                {
                    "results": [
                        {
                            "test": test,
                            "status": file_status,
                            "subtests": [{"name": "assertion", "status": subtest_status}],
                        }
                        for test in statuses
                    ]
                },
            )

        calls = []
        attempts = {
            (test, browser): iter(rows)
            for test, pair in statuses.items()
            for browser, rows in zip(("candidate", "baseline"), pair)
        }

        def rerun(test, browser, timeout):
            calls.append((test, browser))
            file_status, subtest_status = next(attempts[test, browser])
            return {
                json.dumps(["", test]): file_status,
                json.dumps(["", test, "assertion"]): subtest_status,
            }

        results = {"wpt": "success"}
        baseline, output = self.root / "baseline", self.root / "output"
        write_wpt("OK", "PASS")
        summarize(self.root / "none", self.reports, baseline, "", results, self.revisions)
        write_wpt("ERROR", "FAIL")
        with patch("nightly_regressions.WPT_RERUN_LIMIT", 4):
            summary, hard, soft, errors = summarize(
                baseline,
                self.reports,
                output,
                "12",
                results,
                self.revisions,
                wpt_rerun=rerun,
                wpt_baseline_reruns=True,
            )
        self.assertEqual((hard, soft, errors), (2, 0, 0))
        self.assertIn("Excluded from regressions: 2 baseline-also-fails, 2 flaky, 4 inconclusive", summary)
        self.assertEqual(
            [browser for test, browser in calls if test == "/seeded.html"],
            ["candidate", "baseline"] * 3,
        )
        self.assertEqual(
            [browser for test, browser in calls if test == "/flaky.html?variant"],
            ["candidate", "baseline", "candidate"],
        )
        data = json.loads((output / "regressions.json").read_text(encoding="utf-8"))["suites"]["wpt"]
        self.assertEqual({json.loads(entry["test"])[1] for entry in data["regressions"]}, {"/seeded.html"})
        self.assertEqual(data["regressions"][0]["reruns"], {"candidate": ["FAIL"] * 3, "baseline": ["PASS"] * 3})
        self.assertIn("test limit reached", {entry.get("reason") for entry in data["unconfirmed_regressions"]})

    def test_wpt_confirmation_artifact_cannot_replace_other_suite_results(self):
        baseline, output = self.root / "baseline", self.root / "output"
        self.write_reports()
        summarize(self.root / "none", self.reports, baseline, "", self.results, self.revisions)
        self.write_reports(wpt="FAIL", test262="FAILED", sites="FAIL")
        test = json.dumps(["", "/example.html", "assertion"])
        confirmation = {
            "baseline": True,
            "results": {
                test: {"reruns": {"candidate": ["PASS"], "baseline": []}},
                "test.js": {"reruns": {"candidate": ["PASS"], "baseline": []}},
                "https://example.com/": {"reruns": {"candidate": ["PASS"], "baseline": []}},
            },
        }
        _, hard, soft, errors = summarize(
            baseline,
            self.reports,
            output,
            "12",
            self.results,
            self.revisions,
            wpt_confirmation=confirmation,
        )
        self.assertEqual((hard, soft, errors), (1, 1, 0))
        suites = json.loads((output / "regressions.json").read_text(encoding="utf-8"))["suites"]
        [flaky] = suites["wpt"]["unconfirmed_regressions"]
        self.assertEqual((flaky["test"], flaky["confirmation"]), (test, "flaky"))
        self.assertEqual(suites["test262"]["regressions"][0]["test"], "test.js")
        self.assertEqual(suites["sites"]["regressions"][0]["test"], "https://example.com/")

    def test_known_wpt_subtest_failure_only_excludes_that_failure(self):
        path = "/mediacapture-streams/MediaDevices-enumerateDevices.https.html"
        name = "mediaDevices.enumerateDevices() is working - after video capture"
        known = json.dumps(["", path, name])
        sibling = json.dumps(["", path, "another subtest"])
        other_subsuite = json.dumps(["other", path, name])
        file_result = json.dumps(["", path])
        previous = {known: "PASS", sibling: "PASS", other_subsuite: "PASS", file_result: "OK"}
        current = {known: "FAIL", sibling: "FAIL", other_subsuite: "FAIL", file_result: "CRASH"}
        for status in ("FAIL", "TIMEOUT"):
            with self.subTest(status=status):
                candidates, _ = wpt_candidates(previous, {**current, known: status}, "", {})
                expected = {sibling, other_subsuite, file_result}
                if status != "FAIL":
                    expected.add(known)
                self.assertEqual({entry["test"] for entry in candidates}, expected)

    def test_known_controlled_iframe_failure_excludes_only_vacuous_subtest(self):
        path = "/service-workers/service-worker/controlled-iframe-postMessage.https.html"
        known = json.dumps(["", path, "Verify frame does not get all messages if not setting event listener early"])
        sibling = json.dumps(["", path, "Register service worker"])
        previous = {known: "PASS", sibling: "PASS"}
        current = {known: "FAIL", sibling: "FAIL"}
        candidates, _ = wpt_candidates(previous, current, "", {})
        self.assertEqual({entry["test"] for entry in candidates}, {sibling})

    def test_known_eye_gaze_failure_excludes_only_apply_constraints(self):
        path = "/mediacapture-extensions/GUM-eyeGazeCorrection.https.html"
        known = json.dumps(["", path, "Test applyConstraints() with eyeGazeCorrection"])
        sibling = json.dumps(["", path, "Test getSettings().eyeGazeCorrection"])
        previous = {known: "PASS", sibling: "PASS"}
        current = {known: "FAIL", sibling: "FAIL"}
        candidates, _ = wpt_candidates(previous, current, "", {})
        self.assertEqual({entry["test"] for entry in candidates}, {sibling})

    def test_textarea_namespace_change_excludes_only_overflow_failure(self):
        path = "/html/rendering/non-replaced-elements/form-controls/resets.html"
        known = json.dumps(["", path, "<textarea> - overflow"])
        sibling = json.dumps(["", path, "<textarea> - display"])
        previous = {known: "PASS", sibling: "PASS"}
        current = {known: "FAIL", sibling: "FAIL"}
        candidates, _ = wpt_candidates(previous, current, "", {})
        self.assertEqual({entry["test"] for entry in candidates}, {sibling})

    def test_deliberate_upstream_changes_exclude_only_specific_subtests(self):
        path = "/domparsing/DOMParser-parseFromString-xml.html"
        known = {
            json.dumps(["", path, f"XMLDocument interface for {parsed} parsed document with type {mime_type}"])
            for parsed in ("correctly", "incorrectly")
            for mime_type in ("application/xhtml+xml", "application/xml", "image/svg+xml", "text/xml")
        }
        known.add(
            json.dumps(
                [
                    "",
                    "/third_party/test262/test/language/identifier-resolution/assign-to-global-undefined.test262.strict.html",
                    "Test",
                ]
            )
        )
        sibling = json.dumps(["", path, "DOMParser error document content"])
        previous = dict.fromkeys(known | {sibling}, "PASS")
        current = dict.fromkeys(previous, "FAIL")
        candidates, _ = wpt_candidates(previous, current, "", {})
        self.assertEqual({entry["test"] for entry in candidates}, {sibling})

    def test_missing_alt_change_excludes_only_known_image_role_subtests(self):
        path = "/html-aam/img-src-srcset-roles.tentative.html"
        known = {
            json.dumps(["", path, name])
            for name in (
                "el-img-empty-src-and-no-name",
                "el-img-empty-src-and-srcset-and-no-name",
                "el-img-empty-srcset-and-no-name",
                "el-img-empty-title-no-src-or-srcset",
                "el-img-no-src-srcset-and-no-name",
            )
        }
        sibling = json.dumps(["", path, "el-img-empty-alt-no-src-or-srcset"])
        previous = dict.fromkeys(known | {sibling}, "PASS")
        current = dict.fromkeys(previous, "FAIL")
        candidates, _ = wpt_candidates(previous, current, "", {})
        self.assertEqual({entry["test"] for entry in candidates}, {sibling})

    def test_html_namespace_change_excludes_only_known_listbox_subtests(self):
        path = "/html/rendering/widgets/the-select-element/select-as-listbox-default-styles.tentative.html"
        known = {
            json.dumps(["", path, '<select multiple=""><option>1 - border-bottom-color']),
            json.dumps(["", path, '<option>1 (in <select multiple="">) - padding-left']),
        }
        sibling = json.dumps(["", path, '<select multiple=""><option>1 - display'])
        previous = dict.fromkeys(known | {sibling}, "PASS")
        current = dict.fromkeys(previous, "FAIL")
        candidates, _ = wpt_candidates(previous, current, "", {})
        self.assertEqual({entry["test"] for entry in candidates}, {sibling})

    def test_boundary_reappend_excludes_only_the_known_subtest_failure(self):
        path = "/uievents/mouse/mouse_boundary_events_after_reappending_last_over_target.tentative.html"
        name = (
            "After re-appending the last over element to the deepest mouseenter target without the original parent "
            "after mouseover, mouse boundary events should not be fired"
        )
        known = json.dumps(["", path, name])
        sibling = json.dumps(["", path, name.replace("after mouseover", "at mouseover")])
        previous = {known: "PASS", sibling: "PASS"}
        for status, expected in (("PASS", {sibling}), ("FAIL", {sibling}), ("TIMEOUT", {known, sibling})):
            with self.subTest(status=status):
                candidates, _ = wpt_candidates(previous, {known: status, sibling: "FAIL"}, "", {})
                self.assertEqual({entry["test"] for entry in candidates}, expected)

    def test_inherited_legend_alignment_excludes_only_known_subtests(self):
        path = "/html/rendering/non-replaced-elements/the-fieldset-and-legend-elements/legend-align.html"
        known = {
            json.dumps(["", path, 'div[style="text-align: center"] legend']),
            json.dumps(["", path, 'div[style="text-align: center"][align=center] legend']),
        }
        sibling = json.dumps(["", path, "div[align=center] legend"])
        previous = dict.fromkeys(known | {sibling}, "PASS")
        current = dict.fromkeys(previous, "FAIL")
        candidates, _ = wpt_candidates(previous, current, "", {})
        self.assertEqual({entry["test"] for entry in candidates}, {sibling})

    def test_data_shared_worker_mixed_content_excludes_only_known_subtests(self):
        def subtest(path, scenario):
            return json.dumps(
                [
                    "",
                    f"/mixed-content/gen/sharedworker-{path}.https.html",
                    f"Mixed-Content: Expects blocked for {scenario} from https context.",
                ]
            )

        known = {
            subtest(path, scenario)
            for path, scenario in (
                ("classic-data.http-rp/opt-in/fetch", "fetch to cross-http origin and keep-scheme redirection"),
                ("module-data.meta/opt-in/websocket", "websocket to same-ws origin and no-redirect redirection"),
                ("classic-data.meta/unset/xhr", "xhr to same-http origin and no-redirect redirection"),
                ("module-data.meta/unset/fetch", "fetch to cross-http origin and no-redirect redirection"),
            )
        }
        siblings = {
            subtest(path, scenario)
            for path, scenario in (
                ("classic-data.http-rp/opt-in/fetch", "fetch to cross-http origin and swap-scheme redirection"),
                ("module-data.meta/unset/xhr", "xhr to same-http origin and no-redirect redirection"),
            )
        }
        previous = dict.fromkeys(known | siblings, "PASS")
        current = dict.fromkeys(previous, "FAIL")
        candidates, _ = wpt_candidates(previous, current, "", {})
        self.assertEqual({entry["test"] for entry in candidates}, siblings)

    def test_known_flaky_wpt_timeout_only_excludes_the_matching_file_result(self):
        for path in (
            "/navigation-timing/prefetch-transfer-size-executor.html",
            "/web-based-payment-handler/untrusted-event.https.html",
            "/webrtc/RTCPeerConnection-explicit-rollback-iceGatheringState.html",
        ):
            for key, status, expected in (
                (["", path], "TIMEOUT", "flaky"),
                (["", path], "CRASH", "confirmed"),
                (["", path], "FAIL", "confirmed"),
                (["", path, "subtest"], "TIMEOUT", "confirmed"),
                (["", "/webrtc/other.html"], "TIMEOUT", "confirmed"),
            ):
                with self.subTest(path=path, key=key, status=status):
                    test = json.dumps(key)
                    before = "PASS" if len(key) == 3 else "OK"
                    candidates = [{"test": test, "before": before, "after": status}]
                    reruns = {"candidate": [status] * 3, "baseline": [before] * 3}
                    evidence = {"baseline": True, "results": {test: {"reruns": reruns}}}
                    confirmed, unconfirmed = classify_wpt_confirmation(candidates, evidence)
                    [finding] = unconfirmed if expected == "flaky" else confirmed
                    self.assertEqual(finding["confirmation"], expected)
                    self.assertEqual(finding["reruns"], reruns)
                    if expected == "flaky":
                        self.assertFalse(confirmed)
                        self.assertEqual(finding["reason"], "known intermittent file timeout")
                    else:
                        self.assertFalse(unconfirmed)

    def test_known_flaky_wpt_timeout_can_confirm_a_crash_on_rerun(self):
        test = json.dumps(["", "/webrtc/RTCPeerConnection-explicit-rollback-iceGatheringState.html"])
        candidates = [{"test": test, "before": "OK", "after": "TIMEOUT"}]
        reruns = {"candidate": ["CRASH"] * 3, "baseline": ["OK"] * 3}
        evidence = {"baseline": True, "results": {test: {"reruns": reruns}}}
        confirmed, unconfirmed = classify_wpt_confirmation(candidates, evidence)
        self.assertEqual(confirmed, [{**candidates[0], "confirmation": "confirmed", "reruns": reruns}])
        self.assertFalse(unconfirmed)

    def test_capped_wpt_candidates_roll_forward_past_dismissed_failures(self):
        results = {"wpt": "success"}
        baseline, capped, next_night = (self.root / name for name in ("baseline", "capped", "next"))
        test_ids = [f"/{index:02d}.html" for index in range(52)]

        def write_wpt(status, recovered=()):
            self.write_json(
                "wpt-1.json",
                {
                    "results": [
                        {"test": test, "status": "OK" if test in recovered else status, "subtests": []}
                        for test in test_ids
                    ]
                },
            )

        calls = []

        def rerun(test, browser, timeout):
            calls.append((test, browser))
            return {json.dumps(["", test]): "OK" if browser == "12" else "FAIL"}

        write_wpt("OK")
        summarize(self.root / "none", self.reports, baseline, "", results, self.revisions)
        write_wpt("FAIL")
        summary, hard, soft, errors = summarize(
            baseline,
            self.reports,
            capped,
            "12",
            results,
            self.revisions,
            wpt_rerun=rerun,
            wpt_baseline_reruns=True,
        )
        first_calls = {test for test, _ in calls}
        # The workflow selects only a successful nightly as its comparison baseline.
        selected = baseline if hard or errors else capped
        write_wpt("FAIL", recovered=[test_ids[-1]])
        self.assertEqual((hard, soft, errors), (0, 0, 0))
        self.assertIn("Inconclusive WPT findings will be retried", summary)
        self.assertEqual(first_calls, set(test_ids[:50]))
        test = json.dumps(["", test_ids[50]])
        for historical, expected_calls, baseline_results in [
            ({"12": True}, ["candidate", "12"] * 3, ["OK"] * 3),
            ({"12": False}, ["candidate"] * 3, []),
            ({}, ["candidate"] * 3, []),
        ]:
            with self.subTest(historical=historical):
                calls.clear()
                _, next_hard, _, _ = summarize(
                    selected,
                    self.reports,
                    next_night,
                    "13",
                    results,
                    self.revisions,
                    wpt_rerun=rerun,
                    wpt_baseline_reruns=True,
                    wpt_historical_baselines=historical,
                )
                self.assertEqual(next_hard, int(bool(historical)))
                self.assertEqual(calls, [(test_ids[50], browser) for browser in expected_calls])
                suites = json.loads((next_night / "regressions.json").read_text(encoding="utf-8"))["suites"]
                [finding] = suites["wpt"]["regressions" if historical else "unconfirmed_regressions"]
                self.assertEqual(finding["test"], test)
                self.assertTrue(finding["carried"])
                self.assertEqual(finding["before"], "OK")
                self.assertEqual(finding["baseline_run"], "12")
                self.assertEqual(finding["reruns"], {"baseline": baseline_results, "candidate": ["FAIL"] * 3})
                self.assertEqual(finding.get("baseline_unavailable", False), historical == {"12": False})
                confirmation = {
                    "baseline": True,
                    "historical_baselines": historical,
                    "results": {test: {"reruns": finding["reruns"]}},
                }
                _, hosted_hard, _, _ = summarize(
                    selected,
                    self.reports,
                    next_night,
                    "13",
                    results,
                    self.revisions,
                    wpt_confirmation=confirmation,
                )
                self.assertEqual(hosted_hard, next_hard)
                replay = json.loads((next_night / "regressions.json").read_text(encoding="utf-8"))["suites"]
                self.assertEqual(replay["wpt"], suites["wpt"])

    def test_unsafe_wpt_ids_stay_inconclusive_without_using_rerun_slots(self):
        unsafe = [
            "relative.html",
            "/tab\t.html",
            "/control\x00.html",
            "/control\x9f.html",
            "/Tests/LibWeb/WPT/wpt/-placeholder.html",
            "/case.html?name=Tests/LibWeb/WPT/wpt/https://wpt.live/-placeholder.html",
            "/case.html?name=Tests/LibWeb/WPT/wpt/-placeholder/Tests/LibWeb/WPT/wpt/case.html",
            "/nightly-checkout/-placeholder.html",
        ]
        safe = [
            "/xhr/xmlhttprequest-timeout-overrides.html?timeout disabled after initially set",
            "/variant.html?name=wpt/-placeholder.html",
        ]
        keys = {test: json.dumps(["", test]) for test in [*unsafe, *safe]}
        candidates = [{"test": key, "before": "OK", "after": "FAIL"} for key in keys.values()]
        calls = []

        def rerun(test, browser, timeout):
            calls.append(test)
            return {keys[test]: "FAIL"}

        with (
            patch.dict(os.environ, WPT_SOURCE_DIR="/nightly-checkout"),
            patch("nightly_regressions.WPT_RERUN_LIMIT", len(safe)),
        ):
            confirmed, unconfirmed = confirm_wpt_regressions(candidates, rerun, False)
            self.assertEqual(calls, [test for test in safe for _ in range(3)])
            self.assertEqual([entry["test"] for entry in confirmed], [keys[test] for test in safe])
            self.assertEqual([entry["test"] for entry in unconfirmed], [keys[test] for test in unsafe])
            for finding in unconfirmed:
                self.assertEqual(finding["confirmation"], "inconclusive")
                self.assertEqual(finding["reason"], "unsafe WPT test ID")
                self.assertEqual(finding["reruns"], {"candidate": [], "baseline": []})

            evidence = {
                "baseline": False,
                "results": {key: {"reruns": {"candidate": ["FAIL"] * 3, "baseline": []}} for key in keys.values()},
            }
            self.assertEqual(classify_wpt_confirmation(candidates, evidence), (confirmed, unconfirmed))

        statuses = dict.fromkeys(keys.values(), "FAIL")
        previous_report = {"baseline_run": "12", "suites": {"wpt": {"unconfirmed_regressions": unconfirmed}}}
        carried, _ = wpt_candidates(statuses, statuses, "", previous_report)
        self.assertEqual([entry["test"] for entry in carried], [keys[test] for test in unsafe])
        self.assertTrue(all(entry["carried"] for entry in carried))

    def test_fresh_then_unchecked_carried_findings_get_the_rerun_slots(self):
        retried, unchecked, fresh = (json.dumps(["", f"/{name}.html"]) for name in ("a", "b", "z"))
        previous = {retried: "FAIL", unchecked: "FAIL", fresh: "OK"}
        current = dict.fromkeys(previous, "FAIL")
        previous_report = {
            "baseline_run": "12",
            "suites": {
                "wpt": {
                    "unconfirmed_regressions": [
                        {"test": test, "before": "OK", "confirmation": "inconclusive", "reruns": {"candidate": reruns}}
                        for test, reruns in [(retried, [None]), (unchecked, [])]
                    ]
                }
            },
        }
        calls = []

        def rerun(test, browser, timeout):
            calls.append(test)
            return {json.dumps(["", test]): "OK"}

        candidates, _ = wpt_candidates(previous, current, "", previous_report)
        with patch("nightly_regressions.WPT_RERUN_LIMIT", 2):
            _, unconfirmed = confirm_wpt_regressions(candidates, rerun, False)
        self.assertEqual(calls, ["/z.html", "/b.html"])
        self.assertEqual([finding["test"] for finding in unconfirmed], [fresh, unchecked, retried])
        self.assertEqual(unconfirmed[-1]["reason"], "test limit reached")
        self.assertEqual(unconfirmed[-1]["reruns"]["candidate"], [])
        next_report = {"baseline_run": "13", "suites": {"wpt": {"unconfirmed_regressions": unconfirmed}}}
        next_candidates, _ = wpt_candidates(current, current, "", next_report)
        self.assertEqual([entry["test"] for entry in next_candidates], [retried])
        self.assertTrue(next_candidates[0]["rerun_attempted"])
        self.assertEqual(next_candidates[0]["baseline_run"], "12")

    def test_persistent_inconclusives_rotate_through_the_rerun_cap(self):
        test_ids = [f"/{index}.html" for index in range(7)]
        cap = 3
        results = {"wpt": "success"}
        calls = set()

        def write_wpt(status):
            self.write_json(
                "wpt-1.json", {"results": [{"test": test, "status": status, "subtests": []} for test in test_ids]}
            )

        def rerun(test, browser, timeout):
            calls.add(test)
            return {}

        baseline, previous = self.root / "baseline", self.root / "initial"
        write_wpt("OK")
        summarize(self.root / "none", self.reports, baseline, "", results, self.revisions)
        write_wpt("FAIL")
        summarize(baseline, self.reports, previous, "100", results, self.revisions, wpt_rerun=rerun, run_number=1)
        self.assertEqual(calls, set(test_ids))

        nights_per_rotation = math.ceil(len(test_ids) / cap)
        attempts_per_night = []
        last_attempt = dict.fromkeys(test_ids, 1)
        with patch("nightly_regressions.WPT_RERUN_LIMIT", cap):
            for run_number in range(2, 2 + 2 * nights_per_rotation):
                calls.clear()
                output = self.root / f"night-{run_number}"
                _, hard, _, errors = summarize(
                    previous,
                    self.reports,
                    output,
                    str(99 + run_number),
                    results,
                    self.revisions,
                    wpt_rerun=rerun,
                    run_number=run_number,
                )
                self.assertEqual((hard, errors), (0, 0))
                self.assertEqual(len(calls), cap)
                attempts_per_night.append(calls.copy())
                last_attempt.update(dict.fromkeys(calls, run_number))
                suites = json.loads((output / "regressions.json").read_text(encoding="utf-8"))["suites"]
                self.assertEqual(
                    {
                        json.loads(entry["test"])[1]: entry["last_attempted_run_number"]
                        for entry in suites["wpt"]["unconfirmed_regressions"]
                    },
                    last_attempt,
                )
                previous = output

        for start in range(len(attempts_per_night) - nights_per_rotation + 1):
            with self.subTest(start=start):
                self.assertEqual(set.union(*attempts_per_night[start : start + nights_per_rotation]), set(test_ids))

    def test_candidate_runtime_required_but_baseline_runtime_optional(self):
        results = {"wpt": "success"}
        baseline, output = self.root / "baseline", self.root / "output"
        self.write_reports()
        summarize(self.root / "none", self.reports, baseline, "", results, self.revisions)
        self.write_reports(wpt="FAIL")
        summary, hard, soft, errors = summarize(baseline, self.reports, output, "12", results, self.revisions)
        self.assertEqual((hard, soft, errors), (0, 0, 0))
        self.assertIn("1 inconclusive", summary)
        summary, hard, soft, errors = summarize(
            baseline,
            self.reports,
            output,
            "12",
            results,
            self.revisions,
            wpt_rerun=repeat_wpt_regression,
        )
        self.assertEqual((hard, soft, errors), (1, 0, 0))
        self.assertIn("Baseline runtime unavailable", summary)

    def test_manual_seed_forces_only_candidate_file_results_and_preserves_baseline_data(self):
        results = {"wpt": "success"}
        baseline, output = self.root / "baseline", self.root / "output"
        self.write_reports()
        summarize(self.root / "none", self.reports, baseline, "", results, self.revisions)
        self.write_reports(wpt="FAIL")
        seed_id = "/ref.html"
        seed_key = json.dumps(["", seed_id])
        flaky_key = json.dumps(["", "/example.html", "assertion"])
        raw_reruns = {seed_key: "PASS", flaky_key: "PASS"}
        calls = []

        def rerun(test_id, browser, timeout):
            calls.append((test_id, browser))
            return raw_reruns

        summary, hard, soft, errors = summarize(
            baseline,
            self.reports,
            output,
            "12",
            results,
            self.revisions,
            wpt_rerun=rerun,
            wpt_baseline_reruns=True,
            seed_wpt_regression=seed_id,
        )
        self.assertEqual((hard, soft, errors), (1, 0, 0))
        self.assertIn("seeded (synthetic)", summary)
        data = json.loads((output / "regressions.json").read_text(encoding="utf-8"))["suites"]["wpt"]
        self.assertEqual(
            data["regressions"],
            [
                {
                    "test": seed_key,
                    "before": "PASS",
                    "after": "FAIL",
                    "seeded": True,
                    "confirmation": "confirmed",
                    "reruns": {"candidate": ["FAIL"] * 3, "baseline": ["PASS"] * 3},
                }
            ],
        )
        [flaky] = data["unconfirmed_regressions"]
        self.assertEqual((flaky["test"], flaky["confirmation"]), (flaky_key, "flaky"))
        self.assertNotIn("seeded", flaky)
        self.assertEqual(
            calls,
            [(seed_id, browser) for browser in ["candidate", "baseline"] * 3]
            + [
                ("/example.html", "candidate"),
            ],
        )
        for directory in (baseline, output):
            raw_statuses = json.loads((directory / "wpt-statuses.json").read_text(encoding="utf-8"))
            self.assertEqual(raw_statuses[seed_key], "PASS")
        self.assertEqual(raw_reruns[seed_key], "PASS")

    def test_seed_requires_a_reported_test_and_does_not_invent_reruns(self):
        results = {"wpt": "success"}
        baseline, output = self.root / "baseline", self.root / "output"
        self.write_reports()
        summarize(self.root / "none", self.reports, baseline, "", results, self.revisions)
        summary, hard, soft, errors = summarize(
            baseline,
            self.reports,
            output,
            "12",
            results,
            self.revisions,
            seed_wpt_regression="/missing.html",
        )
        self.assertEqual((hard, soft, errors), (0, 0, 1))
        self.assertIn("Cannot seed", summary)

        key = json.dumps(["", "/ref.html"])
        for baseline_status, expected in (("FAIL", "baseline-also-fails"), ("PASS", "inconclusive")):
            with self.subTest(baseline_status=baseline_status):
                summary, hard, soft, errors = summarize(
                    baseline,
                    self.reports,
                    output,
                    "12",
                    results,
                    self.revisions,
                    wpt_rerun=lambda test, browser, timeout, status=baseline_status: (
                        {key: status} if browser == "baseline" else {}
                    ),
                    wpt_baseline_reruns=True,
                    seed_wpt_regression="/ref.html",
                )
                self.assertEqual((hard, soft, errors), (0, 0, 1))
                self.assertIn("synthetic WPT regression could not be confirmed", summary)
                data = json.loads((output / "regressions.json").read_text(encoding="utf-8"))["suites"]["wpt"]
                [entry] = data["unconfirmed_regressions"]
                self.assertTrue(entry["seeded"])
                self.assertEqual(entry["confirmation"], expected)
                self.assertEqual(entry["reruns"]["candidate"], [None] * 3)

    def test_report_names_are_literal_markdown_code(self):
        name = "``[link](https://example.com) <b>bold</b>\n\n# Heading`"
        self.write_reports()
        self.write_json("test262.json", {"results": {name: "PASSED"}})
        baseline = self.root / "baseline"
        summarize(self.root / "none", self.reports, baseline, "", self.results, self.revisions)
        self.write_json("test262.json", {"results": {name: "FAILED"}})
        output = self.root / "output"
        summary, hard, soft, errors = summarize(baseline, self.reports, output, "12", self.results, self.revisions)
        self.assertEqual((hard, soft, errors), (1, 0, 0))
        self.assertIn(
            "- ``` ``[link](https://example.com) <b>bold</b>  # Heading` ```: PASSED → FAILED", summary.splitlines()
        )
        data = json.loads((output / "regressions.json").read_text(encoding="utf-8"))
        self.assertEqual(data["suites"]["test262"]["regressions"][0]["test"], name)

    def test_sites_use_committed_baseline_only_when_previous_statuses_are_missing(self):
        self.write_reports(sites="FAIL")
        site_baseline = self.root / "site-baseline.json"
        site_baseline.write_text(
            json.dumps({"sites": [{"url": "https://example.com/", "status": "success"}]}), encoding="utf-8"
        )
        baseline = self.root / "baseline"
        summary, hard, soft, errors = summarize(
            self.root / "none", self.reports, baseline, "", self.results, self.revisions, site_baseline
        )
        self.assertEqual((hard, soft, errors), (0, 1, 0))
        self.assertIn("committed top-sites baseline", summary)
        summary, hard, soft, errors = summarize(
            baseline, self.reports, self.root / "output", "12", self.results, self.revisions, site_baseline
        )
        self.assertEqual((hard, soft, errors), (0, 0, 0))
        self.assertNotIn("committed top-sites baseline", summary)

    def test_suite_revision_change_labels_only_that_suites_regressions(self):
        self.write_reports()
        baseline = self.root / "baseline"
        output = self.root / "output"
        summarize(self.root / "none", self.reports, baseline, "", self.results, self.revisions)
        self.write_reports(wpt="FAIL", test262="FAILED")
        revisions = {**self.revisions, "browser": "browser-b", "wpt": "wpt-b"}
        summary, hard, soft, errors = summarize(
            baseline,
            self.reports,
            output,
            "12",
            self.results,
            revisions,
            wpt_rerun=repeat_wpt_regression,
        )
        self.assertEqual((hard, soft, errors), (2, 0, 0))
        self.assertIn("test suite changed (rev wpt-a→wpt-b)", summary)
        self.assertIn("browser revision: <code>browser-b</code>", summary)
        self.assertIn("- wpt revision: <code>wpt-b</code>", summary)
        self.assertIn("- Baseline WPT revision: <code>wpt-a</code>", summary)
        data = json.loads((output / "regressions.json").read_text(encoding="utf-8"))
        self.assertEqual(data["revisions"], revisions)
        self.assertEqual(data["baseline_revisions"], self.revisions)
        self.assertEqual(data["suites"]["wpt"]["suite_revision_change"], {"before": "wpt-a", "after": "wpt-b"})
        self.assertNotIn("suite_revision_change", data["suites"]["test262"])

    def test_only_wpt_regressions_from_changed_test_files_are_labeled(self):
        self.write_reports()
        changed_tests = [
            "/test/direct%20file.html?mode=1#section",
            "/test/global.any.html",
            "/test/global.any.sharedworker-module.html",
            "/test/forced.https.any.serviceworker.html",
            "/test/window.window.html",
            "/test/worker.worker.html",
            "/test/visual.xhtml",
            "/test/zz-last.html",
        ]
        unchanged_tests = [f"/test/unchanged-{index:02d}.html" for index in range(26)]
        changed_files = {
            "test/direct file.html",
            "test/global.any.js",
            "test/forced.any.js",
            "test/window.window.js",
            "test/worker.worker.js",
            "test/visual-ref.xhtml",
            "test/zz-last.html",
            "elsewhere/unchanged-00.html",
            "test/unchanged-01-other.html",
        }

        def write_wpt(status):
            self.write_json(
                "wpt-1.json",
                {
                    "results": [
                        {"test": test, "status": "OK", "subtests": [{"name": "assertion", "status": status}]}
                        for test in changed_tests + unchanged_tests
                    ]
                },
            )

        baseline = self.root / "baseline"
        output = self.root / "output"
        write_wpt("PASS")
        summarize(self.root / "none", self.reports, baseline, "", self.results, self.revisions)
        write_wpt("FAIL")
        summary, hard, soft, errors = summarize(
            baseline,
            self.reports,
            output,
            "12",
            self.results,
            {**self.revisions, "wpt": "wpt-b"},
            wpt_changed_files=changed_files,
            wpt_rerun=repeat_wpt_regression,
        )
        self.assertEqual((hard, soft, errors), (len(changed_tests + unchanged_tests), 0, 0))
        data = json.loads((output / "regressions.json").read_text(encoding="utf-8"))
        labeled = {
            json.loads(entry["test"])[1]
            for entry in data["suites"]["wpt"]["regressions"]
            if entry.get("label") == "upstream test changed"
        }
        self.assertEqual(labeled, set(changed_tests))
        for test in changed_tests:
            self.assertIn(f"{json.dumps(['', test, 'assertion'])} `: PASS → FAIL — upstream test changed", summary)
        self.assertEqual(summary.count("upstream test changed"), len(changed_tests))

    def test_wpt_file_labels_require_a_baseline_revision(self):
        self.write_reports()
        baseline = self.root / "baseline"
        output = self.root / "output"
        summarize(self.root / "none", self.reports, baseline, "", self.results, self.revisions)
        (baseline / "regressions.json").unlink()
        self.write_reports(wpt="FAIL")
        summary, hard, soft, errors = summarize(
            baseline,
            self.reports,
            output,
            "12",
            self.results,
            self.revisions,
            wpt_changed_files={"example.html"},
            wpt_rerun=repeat_wpt_regression,
        )
        self.assertEqual((hard, soft, errors), (1, 0, 0))
        self.assertNotIn("upstream test changed", summary)
        data = json.loads((output / "regressions.json").read_text(encoding="utf-8"))
        self.assertNotIn("label", data["suites"]["wpt"]["regressions"][0])

    def test_skipped_site_job_and_malformed_report_are_distinct(self):
        self.write_reports()
        self.write_json("wpt-2.json", {"results": []})
        self.results["sites"] = "skipped"
        summary, hard, soft, errors = summarize(
            self.root / "none", self.reports, self.root / "baseline", "", self.results, self.revisions
        )
        self.assertEqual((hard, soft, errors), (0, 0, 1))
        self.assertIn("harness not available", summary)
        self.assertIn("No completed WPT tests in wpt-2.json", summary)


if __name__ == "__main__":
    unittest.main()
