# Copyright (c) 2026-present, the Ladybird developers.
#
# SPDX-License-Identifier: BSD-2-Clause


def main(request, response):
    stash = request.server.stash
    token = request.GET.first(b"token")
    with stash.lock:
        version = stash.take(token) or 1
        if b"change" in request.GET:
            version = 2
        stash.put(token, version)
    response.headers.set(b"Content-Type", b"text/javascript")
    response.headers.set(b"Cache-Control", b"max-age=3600")
    return b"const version = %d;" % version
