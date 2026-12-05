# Copyright (c) 2026-present, the Ladybird developers.
#
# SPDX-License-Identifier: BSD-2-Clause


def main(request, response):
    stash = request.server.stash
    token = request.GET.first(b"token")
    response.headers.set(b"Cache-Control", b"no-store")
    response.headers.set(b"Content-Type", b"text/javascript")
    response.headers.set(b"Service-Worker-Allowed", b"/")
    script_type = request.GET.first(b"type")
    if script_type == b"module soft update CSP":
        with stash.lock:
            entry_path = b"/service-worker-update-script-bytes-entry"
            entry_referrer = stash.take(token, path=entry_path)
            if b"entry" in request.GET:
                return b"no request" if entry_referrer is None else entry_referrer
            if b"dependency" not in request.GET and request.headers.get(b"Service-Worker") == b"script":
                entry_referrer = request.headers.get(b"Referer", b"no referrer")
            if entry_referrer is not None:
                stash.put(token, entry_referrer, path=entry_path)
    with stash.lock:
        version, referrer = stash.take(token) or (1, b"no request")
        if b"referrer" in request.GET:
            stash.put(token, (version, b"no request" if request.GET.first(b"referrer") == b"reset" else referrer))
            return referrer
        if b"change" in request.GET:
            version = 2
        if script_type == b"classic soft update redirect CSP" and b"dependency" in request.GET and version == 2:
            stash.put(token, (version, b"redirected"))
            response.status = 302
            response.headers.set(b"Location", request.GET.first(b"target"))
            return b""
        if b"dependency" in request.GET and (
            script_type == b"classic import CSP" or (script_type == b"module soft update CSP" and version == 2)
        ):
            referrer = request.headers.get(b"Referer", b"no referrer")
        stash.put(token, (version, referrer))
    if script_type == b"module soft update CSP":
        if b"dependency" not in request.GET:
            response.headers.set(b"Referrer-Policy", b"unsafe-url")
            return (
                b'import "'
                + request.GET.first(b"dependencyURL")
                + b"?token="
                + token
                + b'&type=module%20soft%20update%20CSP&dependency";'
            )
        response.headers.set(b"Access-Control-Allow-Origin", b"*")
    if script_type == b"module" and b"dependency" not in request.GET:
        return b'import "./service-worker-update-script-bytes.py?token=' + token + b'&type=module&dependency";'
    if script_type == b"module" and b"dependency" in request.GET:
        response.headers.set(b"Cache-Control", b"max-age=3600")
    if script_type == b"classic soft update redirect CSP" and b"dependency" not in request.GET:
        response.headers.set(b"Content-Security-Policy", b"script-src 'self'")
        response.headers.set(
            b"Content-Security-Policy-Report-Only", b"script-src 'self'; report-uri " + request.GET.first(b"report")
        )
        return (
            b'importScripts("./service-worker-update-script-bytes.py?token='
            + token
            + b"&type=classic%20soft%20update%20redirect%20CSP&dependency&target="
            + request.GET.first(b"target")
            + b'");'
        )
    if script_type in (b"classic import CSP", b"classic import COEP"):
        if b"dependency" not in request.GET:
            dependency_url = b"./service-worker-update-script-bytes.py"
            if script_type == b"classic import COEP":
                response.headers.set(b"Cross-Origin-Embedder-Policy", b"require-corp")
                dependency_url = request.GET.first(b"dependencyURL")
            elif version == 2:
                response.headers.set(b"Content-Security-Policy", b"script-src 'none'")
            if script_type == b"classic import CSP":
                response.headers.set(b"Referrer-Policy", b"no-referrer")
            return (
                b'try { importScripts("'
                + dependency_url
                + b"?token="
                + token
                + b"&type="
                + script_type.replace(b" ", b"%20")
                + b'&dependency"); }'
                b"catch (error) { self.oninstall = event => event.waitUntil(self.skipWaiting());"
                b"self.onmessage = event => event.ports[0].postMessage(error.name); }"
            )
        if script_type == b"classic import COEP" and version == 1:
            response.headers.set(b"Cross-Origin-Resource-Policy", b"cross-origin")
        version = 1
    if script_type == b"classic import" and b"dependency" not in request.GET:
        return (
            b'importScripts("./service-worker-update-script-bytes.py?token='
            + token
            + b'&type=classic%20import&dependency");'
        )
    return (
        b"self.oninstall = event => event.waitUntil(self.skipWaiting());"
        b"self.onmessage = event => event.ports[0].postMessage(%d);" % version
    )
