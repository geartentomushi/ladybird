#!/usr/bin/env python3
#
# Copyright (c) 2026-present, the Ladybird developers.
#
# SPDX-License-Identifier: BSD-2-Clause

import argparse
import importlib
import subprocess
import urllib.parse

webdriver = importlib.import_module("test-webdriver-delete-session")

PAGE = """<!doctype html>
<style>html, body { margin: 0; } div { width: 200px; height: 100px; }</style>
<div></div>
<script>
window.log = [];
for (const type of ["mousedown", "mouseup", "dblclick"])
    document.querySelector("div").addEventListener(type, e => log.push({ type, detail: e.detail }));
</script>
"""


def perform(port, session_id, actions):
    status, _payload, response = webdriver.request(
        port,
        "POST",
        f"/session/{session_id}/actions",
        {"actions": [{"type": "pointer", "id": "mouse", "parameters": {"pointerType": "mouse"}, "actions": actions}]},
    )
    assert status == 200, response


def run_test(webdriver_binary):
    process, port = webdriver.launch_webdriver(webdriver_binary, "--headless")
    try:
        session_id = webdriver.create_session(port)
        url = "data:text/html," + urllib.parse.quote(PAGE)
        status, _payload, response = webdriver.request(port, "POST", f"/session/{session_id}/url", {"url": url})
        assert status == 200, response

        # The press carries over to its release, but the next command starts a fresh click sequence.
        perform(
            port,
            session_id,
            [
                {"type": "pointerMove", "origin": "viewport", "x": 100, "y": 50},
                {"type": "pointerDown", "button": 0},
            ],
        )
        perform(port, session_id, [{"type": "pointerUp", "button": 0}])
        perform(port, session_id, [{"type": "pointerDown", "button": 0}])
        perform(port, session_id, [{"type": "pointerUp", "button": 0}])

        status, payload, response = webdriver.request(
            port, "POST", f"/session/{session_id}/execute/sync", {"script": "return log;", "args": []}
        )
        assert status == 200, response
        events = [(entry["type"], entry["detail"]) for entry in payload["value"]]
        restarted = [("mousedown", 1), ("mouseup", 1), ("mousedown", 1), ("mouseup", 1)]
        assert events == restarted, events

        perform(
            port,
            session_id,
            [
                {"type": "pointerDown", "button": 0},
                {"type": "pointerUp", "button": 0},
                {"type": "pointerDown", "button": 0},
            ],
        )
        perform(port, session_id, [{"type": "pointerUp", "button": 0}])
        status, payload, response = webdriver.request(
            port, "POST", f"/session/{session_id}/execute/sync", {"script": "return log;", "args": []}
        )
        assert status == 200, response
        events = [(entry["type"], entry["detail"]) for entry in payload["value"]]
        held_press = [("mousedown", 1), ("mouseup", 1), ("mousedown", 2), ("mouseup", 2), ("dblclick", 2)]
        assert events == restarted + held_press, events

        status, _payload, response = webdriver.request(port, "DELETE", f"/session/{session_id}")
        assert status == 200, response
        print("PASS: Separate WebDriver commands start fresh click sequences")
        print("PASS: Releasing a held second press preserves its click detail")
    finally:
        process.terminate()
        try:
            process.wait(timeout=5)
        except subprocess.TimeoutExpired:
            process.kill()
            process.wait()


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("webdriver_binary")
    run_test(parser.parse_args().webdriver_binary)


if __name__ == "__main__":
    main()
