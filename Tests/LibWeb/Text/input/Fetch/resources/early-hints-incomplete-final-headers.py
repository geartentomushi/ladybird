# Copyright (c) 2026-present, the Ladybird developers.
#
# SPDX-License-Identifier: BSD-2-Clause

import os
import socket
import struct


def main(request, response):
    response.writer.write_raw_content(
        b"HTTP/1.1 103 Early Hints\r\n"
        b"Link: </hint>; rel=preload; as=style\r\n\r\n"
        b"HTTP/1.1 200 OK\r\n"
        b"Access-Control-Allow-Origin: *\r\n"
    )
    # Reset the connection before the final blank line so libcurl reports a receive error, not EOF.
    connection = response.writer._handler.connection
    linger_format = "HH" if os.name == "nt" else "ii"
    connection.setsockopt(socket.SOL_SOCKET, socket.SO_LINGER, struct.pack(linger_format, 1, 0))
    socket.close(connection.detach())
