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

webdriver_tests = Path(__file__).parent.parent / "LibWebView"
helpers = runpy.run_path(str(webdriver_tests / "test-webdriver-delete-session.py"))
png_pixel = runpy.run_path(str(webdriver_tests / "test-webdriver-force-dark.py"))["png_pixel"]

PAGE = """<!doctype html>
<style>
html { writing-mode: vertical-rl; background: white; }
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
            block_left = round((width - 200) * dpr)
            block_bottom = round(100 * dpr)
            right = actual[0] - 1
            bottom = actual[1] - 1
            green = (0, 128, 0)
            white = (255, 255, 255)
            for x, y, color in (
                (block_left, 0, green),
                (right, 0, green),
                (block_left, block_bottom - 1, green),
                (right, block_bottom - 1, green),
                (block_left - 1, 0, white),
                (block_left - 1, block_bottom - 1, white),
                (block_left, block_bottom, white),
                (right, block_bottom, white),
                (0, 0, white),
                (0, bottom, white),
                (right, bottom, white),
            ):
                pixel = png_pixel(png, x, y)
                assert pixel == color, f"Expected pixel ({x}, {y}) to be {color}, got {pixel}"
            print(f"PASS: {actual[0]}x{actual[1]} screenshot shows the green block at the upper right on white")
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
