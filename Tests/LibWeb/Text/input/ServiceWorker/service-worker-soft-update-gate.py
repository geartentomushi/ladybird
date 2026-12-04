# Copyright (c) 2026-present, the Ladybird developers.
#
# SPDX-License-Identifier: BSD-2-Clause


def main(request, response):
    stash = request.server.stash
    token = request.GET.first(b"token")
    response.headers.set(b"Cache-Control", b"no-store")
    response.headers.set(b"Access-Control-Allow-Origin", b"*")

    if b"held" in request.GET:
        with stash.lock:
            state = stash.take(token)
            if state is None:
                response.status = 404
                return b""
            stash.put(token, state)
        response.status = 200 if state[0] >= 2 else 404
        return b""

    if b"release" in request.GET:
        count, release = stash.take(token)
        release.put(True)
        return b""

    response.headers.set(b"Content-Type", b"text/javascript")
    response.headers.set(b"Service-Worker-Allowed", b"/")
    with stash.lock:
        count, release = stash.take(token) or (0, stash.get_queue())
        stash.put(token, (count + 1, release))
    if count == 1:
        release.get(timeout=30)
    if b"changed-update" in request.GET and count == 1:
        return b"const version = 2;"
    return b""
