use super::*;
use ed25519_dalek::SigningKey;
use std::{
    net::SocketAddr,
    sync::atomic::{AtomicBool, Ordering},
};
use stun::{
    message::{is_message, Message as StunMessage, Setter, BINDING_SUCCESS},
    xoraddr::XorMappedAddress,
};
use tokio::{
    net::{TcpListener, UdpSocket},
    time::timeout,
};

fn identity(seed: u8) -> Arc<Identity> {
    Arc::new(Identity {
        identity: SigningKey::from_bytes(&[seed; 32]),
        code: SigningKey::from_bytes(&[seed + 1; 32]),
    })
}

async fn next_event(events: &mpsc::Receiver<ChatEvent>) -> ChatEvent {
    loop {
        match events.try_recv() {
            Ok(event) => return event,
            Err(mpsc::TryRecvError::Empty) => tokio::task::yield_now().await,
            Err(error) => panic!("event channel closed: {error}"),
        }
    }
}
async fn wait_transport(events: &mpsc::Receiver<ChatEvent>, expected: &str) {
    loop {
        if let ChatEvent::TransportChanged(path) = next_event(events).await {
            if path == expected {
                return;
            }
        }
    }
}
async fn wait_message(events: &mpsc::Receiver<ChatEvent>, expected: &str) {
    loop {
        if let ChatEvent::Received(text) = next_event(events).await {
            assert_eq!(text, expected);
            return;
        }
    }
}
async fn tcp_pair() -> (TcpStream, TcpStream) {
    let listener = TcpListener::bind("[::1]:0").await.unwrap();
    let (a, b) = tokio::join!(
        listener.accept(),
        TcpStream::connect(listener.local_addr().unwrap())
    );
    (a.unwrap().0, b.unwrap())
}

// A local packet switch makes UDP path failure deterministic, without Internet access.
async fn packet_switch(socket: UdpSocket, blocked: Arc<AtomicBool>) {
    let mut clients: Vec<SocketAddr> = Vec::new();
    let mut buffer = [0; 65536];
    loop {
        let (length, source) = socket.recv_from(&mut buffer).await.unwrap();
        if is_message(&buffer[..length]) {
            let mut request = StunMessage::new();
            request.unmarshal_binary(&buffer[..length]).unwrap();
            if !clients.contains(&source) {
                clients.push(source);
                if clients.len() > 2 {
                    clients.remove(0);
                }
            }
            let mut response = StunMessage::new();
            response.set_type(BINDING_SUCCESS);
            response.transaction_id = request.transaction_id;
            response.write_header();
            let address = socket.local_addr().unwrap();
            XorMappedAddress {
                ip: address.ip(),
                port: address.port(),
            }
            .add_to(&mut response)
            .unwrap();
            socket.send_to(&response.raw, source).await.unwrap();
        } else if !blocked.load(Ordering::SeqCst) {
            if let Some(destination) = clients.iter().find(|&&address| address != source) {
                socket
                    .send_to(&buffer[..length], destination)
                    .await
                    .unwrap();
            }
        }
    }
}

#[tokio::test]
async fn switches_to_pinned_quic_and_recovers_pending_chat_over_ipv6() {
    timeout(Duration::from_secs(30), async {
        let stun = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let server = stun.local_addr().unwrap().to_string();
        let blocked = Arc::new(AtomicBool::new(false));
        let mut tasks = JoinSet::new();
        tasks.spawn(packet_switch(stun, blocked.clone()));
        let (a, b) = tcp_pair().await;
        let (alice, bob) = (identity(1), identity(3));
        let (alice_public, bob_public) = (alice.identity_public(), bob.identity_public());
        let (a_tx, a_rx) = channel::channel(16);
        let (b_tx, b_rx) = channel::channel(16);
        let (a_ui, a_events) = mpsc::channel();
        let (b_ui, b_events) = mpsc::channel();
        let server_b = server.clone();
        tasks.spawn(async move {
            run_with_stun(a, [7; 32], alice, bob_public, true, a_rx, &a_ui, &server)
                .await
                .unwrap();
        });
        tasks.spawn(async move {
            run_with_stun(b, [7; 32], bob, alice_public, false, b_rx, &b_ui, &server_b)
                .await
                .unwrap();
        });
        a_tx.send("before direct".into()).await.unwrap();
        wait_message(&b_events, "before direct").await;
        tokio::join!(
            wait_transport(&a_events, "Direct IPv4"),
            wait_transport(&b_events, "Direct IPv4")
        );
        a_tx.send("direct from alice".into()).await.unwrap();
        b_tx.send("direct from bob".into()).await.unwrap();
        tokio::join!(
            wait_message(&a_events, "direct from bob"),
            wait_message(&b_events, "direct from alice")
        );
        blocked.store(true, Ordering::SeqCst);
        a_tx.send("recover this message".into()).await.unwrap();
        wait_message(&b_events, "recover this message").await;
        wait_transport(&a_events, "Yggdrasil").await;
        b_tx.send("fallback reply".into()).await.unwrap();
        wait_message(&a_events, "fallback reply").await;
        // The same session upgrades again after a fresh coordinated attempt.
        blocked.store(false, Ordering::SeqCst);
        tokio::join!(
            wait_transport(&a_events, "Direct IPv4"),
            wait_transport(&b_events, "Direct IPv4")
        );
        a_tx.send("direct restored".into()).await.unwrap();
        wait_message(&b_events, "direct restored").await;
        drop(a_tx);
        drop(b_tx);
        tasks.abort_all();
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn baseline_orders_and_deduplicates_messages_even_without_stun() {
    timeout(Duration::from_secs(5), async {
        let (a, mut b) = tcp_pair().await;
        let (alice, bob) = (identity(1), identity(3));
        let (tx, rx) = channel::channel(16);
        let (ui, events) = mpsc::channel();
        let mut tasks = JoinSet::new();
        tasks.spawn(async move {
            run_with_stun(
                a,
                [7; 32],
                alice,
                bob.identity_public(),
                true,
                rx,
                &ui,
                "missing-port",
            )
            .await
            .unwrap();
        });
        for (id, text) in [(2, "second"), (1, "first"), (1, "first"), (2, "second")] {
            wire::write(
                &mut b,
                &[7; 32],
                &Message::Data {
                    id,
                    text: text.into(),
                },
            )
            .await
            .unwrap();
        }
        wait_message(&events, "first").await;
        wait_message(&events, "second").await;
        // Ping is ordered after all duplicate messages on the same TCP stream.
        wire::write(&mut b, &[7; 32], &Message::Ping).await.unwrap();
        loop {
            if matches!(
                wire::read(&mut b, &[7; 32]).await.unwrap(),
                Some(Message::Pong)
            ) {
                break;
            }
        }
        assert!(!events
            .try_iter()
            .any(|event| matches!(event, ChatEvent::Received(_))));
        drop(tx);
        tasks.join_next().await.unwrap().unwrap();
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn stops_after_three_coordinated_retries_and_keeps_chat_alive() {
    timeout(Duration::from_secs(15), async {
        let (a, b) = tcp_pair().await;
        let (alice, bob) = (identity(1), identity(3));
        let (alice_public, bob_public) = (alice.identity_public(), bob.identity_public());
        let (a_tx, a_rx) = channel::channel(16);
        let (b_tx, b_rx) = channel::channel(16);
        let (a_ui, a_events) = mpsc::channel();
        let (b_ui, b_events) = mpsc::channel();
        let mut tasks = JoinSet::new();
        tasks.spawn(async move {
            run_with_stun(
                a,
                [7; 32],
                alice,
                bob_public,
                true,
                a_rx,
                &a_ui,
                "missing-port",
            )
            .await
            .unwrap();
        });
        tasks.spawn(async move {
            run_with_stun(
                b,
                [7; 32],
                bob,
                alice_public,
                false,
                b_rx,
                &b_ui,
                "missing-port",
            )
            .await
            .unwrap();
        });
        let mut retries = Vec::new();
        loop {
            if let ChatEvent::TransportChanged(status) = next_event(&a_events).await {
                if status.contains("retrying") {
                    retries.push(status);
                } else if status == "Yggdrasil" && retries.len() == 3 {
                    break;
                }
            }
        }
        assert_eq!(
            retries,
            [
                "Yggdrasil; retrying IPv4 1/3",
                "Yggdrasil; retrying IPv4 2/3",
                "Yggdrasil; retrying IPv4 3/3",
            ]
        );
        tokio::time::sleep(Duration::from_secs(2)).await;
        assert!(!a_events.try_iter().any(
            |event| matches!(event,ChatEvent::TransportChanged(path) if path.contains("retrying"))
        ));
        a_tx.send("still on IPv6".into()).await.unwrap();
        wait_message(&b_events, "still on IPv6").await;
        drop(a_tx);
        drop(b_tx);
        tasks.abort_all();
    })
    .await
    .unwrap();
}
