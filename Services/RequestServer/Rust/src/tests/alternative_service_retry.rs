/*
 * Copyright (c) 2026-present, the Ladybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

use std::io::ErrorKind;
use std::net::{Ipv4Addr, UdpSocket};

use libhttp_rust::cache::CacheMode;
use libipc_rust::wire::ByteString;

use super::certificate_exceptions::{CA_CERTIFICATE, DEVICE_NAME_CERTIFICATE, DEVICE_NAME_KEY, run_test_trusting};
use super::harness::start_request;
use super::tls_server::{ApplicationProtocol, TlsServer};
use crate::ipc_types::{HTTP_CacheMode, HTTP_Cookie_IncludeCredentials, RequestServer_SiteBinding, request_server};

#[test]
fn unreachable_alternative_service_falls_back_for_post_and_stays_broken() {
    run_test_trusting(CA_CERTIFICATE, async |mut service| {
        let unresponsive_alternative = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).expect("bind the alternative");
        unresponsive_alternative.set_nonblocking(true).unwrap();
        let alternative_port = unresponsive_alternative.local_addr().unwrap().port();
        let server = TlsServer::start(
            DEVICE_NAME_CERTIFICATE,
            DEVICE_NAME_KEY,
            ApplicationProtocol::Unnegotiated,
            move |stream| {
                let Some(head) = stream.read_request_head() else {
                    return;
                };
                if head.starts_with("GET /advertise ") {
                    let response = format!(
                        "HTTP/1.1 200 OK\r\nAlt-Svc: h3=\":{alternative_port}\"\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                    );
                    assert!(stream.write_all(response.as_bytes()));
                } else {
                    assert!(stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"));
                }
            },
        );
        let mut client = service.connect_client(RequestServer_SiteBinding::Unrestricted).await;
        for (id, method, path) in [
            (1, "GET", "advertise"),
            (2, "POST", "resource"),
            (3, "POST", "resource"),
        ] {
            let url = format!("https://device.test:{}/{path}", server.port());
            client.post(request_server::messages::StartRequest {
                method: ByteString(method.as_bytes().to_vec()),
                cache_mode: HTTP_CacheMode(CacheMode::NoStore),
                include_credentials: HTTP_Cookie_IncludeCredentials::No,
                ..start_request(id, &url)
            });
            let finished = client.wait_for_request_finished(id).await;
            assert_eq!(finished.network_error, None);

            let mut packets = 0;
            let mut packet = [0; 2048];
            loop {
                match unresponsive_alternative.recv(&mut packet) {
                    Ok(_) => packets += 1,
                    Err(error) if error.kind() == ErrorKind::WouldBlock => break,
                    Err(error) => panic!("receiving a QUIC packet: {error}"),
                }
            }
            assert_eq!(packets > 0, id == 2);
        }
    });
}
