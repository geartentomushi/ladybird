#!/usr/bin/env python3
#
# Copyright (c) 2026-present, the Ladybird developers.
#
# SPDX-License-Identifier: BSD-2-Clause

import base64
import runpy
import struct
import subprocess
import sys
import tempfile

from pathlib import Path
from urllib.parse import quote

helpers = runpy.run_path(str(Path(__file__).parent.parent / "LibWebView" / "test-webdriver-delete-session.py"))

PAGE = """<!doctype html>
<style>
html { writing-mode: vertical-rl; }
body { margin: 0; }
main { width: 200px; height: 100px; background: green; }
</style>
<main></main>
"""


def main():
    with tempfile.TemporaryDirectory() as profile:
        process, port = helpers["launch_webdriver"](sys.argv[1], "--headless", "--profile-path", profile)
        session = None
        try:
            session = helpers["create_session"](port)

            def command(method, path, body=None):
                status, payload, raw = helpers["request"](port, method, f"/session/{session}/{path}", body)
                assert status == 200, raw
                return payload["value"]

            command("POST", "window/rect", {"width": 800, "height": 600})
            command("POST", "url", {"url": "data:text/html," + quote(PAGE)})
            script = """
return [document.documentElement.getBoundingClientRect().x, innerWidth, innerHeight, devicePixelRatio];
"""
            root_x, width, height, dpr = command("POST", "execute/sync", {"script": script, "args": []})
            assert root_x > 0, f"Expected a right-aligned root, got x={root_x}"
            png = base64.b64decode(command("GET", "screenshot"))
            assert png[:8] == b"\x89PNG\r\n\x1a\n", "Expected a PNG screenshot"
            actual = struct.unpack_from(">II", png, 16)
            expected = (round(width * dpr), round(height * dpr))
            assert actual == expected, f"Expected viewport screenshot {expected}, got {actual} (root x={root_x})"
            print(f"PASS: screenshot covers the {actual[0]}x{actual[1]} viewport with root x={root_x}")
        finally:
            try:
                if session is not None:
                    helpers["request"](port, "DELETE", f"/session/{session}")
            finally:
                process.terminate()
                try:
                    process.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    process.kill()
                    process.wait()


if __name__ == "__main__":
    main()
