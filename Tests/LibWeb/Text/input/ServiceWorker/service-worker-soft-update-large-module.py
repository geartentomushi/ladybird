# Copyright (c) 2026-present, the Ladybird developers.
#
# SPDX-License-Identifier: BSD-2-Clause


def main(request, response):
    response.headers.set(b"Content-Type", b"text/javascript")
    response.headers.set(b"Service-Worker-Allowed", b"/")
    response.headers.set(b"Cache-Control", b"no-store")
    return b"export function work() { let value = 0;\n" + b"value += 1;\n" * 400000 + b"return value; }"
