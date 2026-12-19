# Copyright (c) 2026-present, the Ladybird developers.
#
# SPDX-License-Identifier: BSD-2-Clause

from pathlib import Path


def main(request, response):
    resource = (Path(request.doc_root) / "Assets" / "tone.mp3").read_bytes()
    requested_start = int(request.headers.get(b"Range", b"bytes=0-")[len(b"bytes=") :].split(b"-")[0])
    if requested_start == 0:
        start, end = 0, 100
    else:
        start, end = max(0, requested_start - 50), len(resource)

    headers = [
        (b"Content-Type", b"audio/mpeg"),
        (b"Content-Range", f"bytes {start}-{end - 1}/{len(resource)}".encode("ascii")),
        (b"Accept-Ranges", b"bytes"),
        (b"Cache-Control", b"no-store"),
    ]
    return 206, headers, resource[start:end]
