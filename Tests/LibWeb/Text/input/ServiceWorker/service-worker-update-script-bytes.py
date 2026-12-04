# Copyright (c) 2026-present, the Ladybird developers.
#
# SPDX-License-Identifier: BSD-2-Clause


def main(request, response):
    stash = request.server.stash
    token = request.GET.first(b"token")
    response.headers.set(b"Cache-Control", b"no-store")
    response.headers.set(b"Content-Type", b"text/javascript")
    response.headers.set(b"Service-Worker-Allowed", b"/")
    with stash.lock:
        version = stash.take(token) or 1
        if b"change" in request.GET:
            version = 2
        stash.put(token, version)
    if request.GET.first(b"type") == b"module" and b"dependency" not in request.GET:
        return b'import "./service-worker-update-script-bytes.py?token=' + token + b'&type=module&dependency";'
    if request.GET.first(b"type") in (b"classic import", b"classic import CSP") and b"dependency" not in request.GET:
        if request.GET.first(b"type") == b"classic import CSP":
            if version == 2:
                response.headers.set(b"Content-Security-Policy", b"script-src 'none'")
            return (
                b'try { importScripts("./service-worker-update-script-bytes.py?token='
                + token
                + b'&type=classic%20import%20CSP&dependency"); }'
                b"catch (error) { self.oninstall = event => event.waitUntil(self.skipWaiting());"
                b"self.onmessage = event => event.ports[0].postMessage(error.name); }"
            )
        return (
            b'importScripts("./service-worker-update-script-bytes.py?token='
            + token
            + b'&type=classic%20import&dependency");'
        )
    return (
        b"self.oninstall = event => event.waitUntil(self.skipWaiting());"
        b"self.onmessage = event => event.ports[0].postMessage(%d);" % version
    )
