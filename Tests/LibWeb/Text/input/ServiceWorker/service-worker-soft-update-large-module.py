# Copyright (c) 2026-present, the Ladybird developers.
#
# SPDX-License-Identifier: BSD-2-Clause


def main(request, response):
    stash = request.server.stash
    token = request.GET.first(b"token")
    response.headers.set(b"Content-Type", b"text/javascript")
    response.headers.set(b"Service-Worker-Allowed", b"/")
    response.headers.set(b"Cache-Control", b"no-store")
    response.headers.set(b"Access-Control-Allow-Origin", b"*")

    if b"held" in request.GET:
        with stash.lock:
            state = stash.take(token)
            if state is None or state[0] < 2:
                response.status = 404
            if state is not None:
                stash.put(token, state)
        return b""

    if b"release" in request.GET:
        _, release = stash.take(token)
        release.put(True)
        return b""

    if b"dependency" in request.GET:
        with stash.lock:
            count, release = stash.take(token) or (0, stash.get_queue())
            stash.put(token, (count + 1, release))
        if count == 1:
            release.get(timeout=30)
        return b""

    return (
        b'import "./service-worker-soft-update-large-module.py?token='
        + token
        + b'&dependency";\n'
        + b"export function work() { let value = 0;\n"
        + b"value += 1;\n" * 400000
        + b"return value; }"
    )
