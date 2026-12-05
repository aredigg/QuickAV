//! The responder over a real UDP socket on the loopback interface (legacy unicast).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "a panic is the test failure"
)]

use std::net::Ipv4Addr;
use std::time::Duration;

use quickshow_mdns::message::{Name, TYPE_PTR, build_query};
use quickshow_mdns::{Responder, ResponderOptions, ServiceInfo};
use tokio::net::UdpSocket;

/// A browse query gets a reply carrying the instance name, port and address.
#[tokio::test]
async fn answers_browse_queries() {
    let service = ServiceInfo {
        instance: "Test Server".into(),
        host: "quickshow-test".into(),
        port: 9393,
        address: Ipv4Addr::new(10, 1, 2, 3),
        txt: vec!["api=1".into(), "id=abc".into()],
    };
    let responder = Responder::start(
        &service,
        ResponderOptions {
            port: 0,
            multicast: false,
        },
    )
    .unwrap();
    let client = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    client
        .send_to(
            &build_query(42, &Name::parse("_quickshow._tcp.local"), TYPE_PTR),
            responder.local_addr(),
        )
        .await
        .unwrap();

    let mut buffer = [0_u8; 1500];
    let (length, _) = tokio::time::timeout(Duration::from_secs(2), client.recv_from(&mut buffer))
        .await
        .expect("reply")
        .unwrap();
    let reply = &buffer[..length];
    assert_eq!(&reply[..2], &[0, 42], "legacy replies echo the ID");
    let contains = |needle: &[u8]| reply.windows(needle.len()).any(|window| window == needle);
    assert!(contains(b"Test Server"));
    assert!(contains(&9393_u16.to_be_bytes()));
    assert!(contains(&[10, 1, 2, 3]));
    assert!(contains(b"id=abc"));

    // Queries for other services get no reply.
    client
        .send_to(
            &build_query(1, &Name::parse("_http._tcp.local"), TYPE_PTR),
            responder.local_addr(),
        )
        .await
        .unwrap();
    assert!(
        tokio::time::timeout(Duration::from_millis(300), client.recv_from(&mut buffer))
            .await
            .is_err()
    );
    responder.stop().await;
}
