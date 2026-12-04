# Copyright (c) 2026-present, the Ladybird developers.
#
# SPDX-License-Identifier: BSD-2-Clause

import base64


def main(request, response):
    response.headers.set(b"Cache-Control", b"no-store")
    if request.headers.get(b"Sec-Fetch-Dest") == b"image":
        response.status = 302
        response.headers.set(b"Location", request.GET.first(b"held"))
        return b""
    response.headers.set(b"Content-Type", b"image/png")
    return base64.b64decode(request.GET.first(b"png"))
