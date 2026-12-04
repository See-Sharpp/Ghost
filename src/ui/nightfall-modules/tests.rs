use super::*;
use ratatui::{backend::TestBackend, Terminal};
use std::time::Duration;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
};

#[test]
fn input_editing_preserves_character_and_length_limits() {
    let mut input = "ab".to_string();
    assert!(edit_input(&mut input, KeyCode::Char('c'), 3));
    assert!(!edit_input(&mut input, KeyCode::Char('d'), 3));
    assert!(!edit_input(&mut input, KeyCode::Char('\n'), 3));
    assert!(!edit_input(&mut input, KeyCode::Char('\u{e9}'), 3));
    assert_eq!(input, "abc");
    assert!(edit_input(&mut input, KeyCode::Backspace, 3));
    assert_eq!(input, "ab");
    assert!(!edit_input(&mut input, KeyCode::Enter, 3));
}

#[test]
fn chat_message_cursor_moves_and_edits_in_place() {
    let mut screen = NightfallScreen::new();
    screen
        .events_tx
        .send(ChatEvent::Connected("[::1]:62600".into()))
        .unwrap();
    screen.poll();
    assert!(screen.phase == Phase::Chat);
    screen.input = "helo".into();
    screen.input_cursor = 3;

    screen.handle_key(KeyCode::Left);
    screen.handle_key(KeyCode::Char('l'));
    assert_eq!(screen.input, "hello");
    assert_eq!(screen.input_cursor, 3);

    screen.handle_key(KeyCode::Home);
    screen.handle_key(KeyCode::Delete);
    assert_eq!(screen.input, "ello");
    assert_eq!(screen.input_cursor, 0);

    screen.handle_key(KeyCode::End);
    screen.handle_key(KeyCode::Backspace);
    assert_eq!(screen.input, "ell");
    assert_eq!(screen.input_cursor, 3);
}

#[test]
fn waiting_requests_full_redraw_only_once() {
    let mut screen = NightfallScreen::new();
    screen.phase = Phase::Waiting;
    screen.redraw = true;
    assert!(screen.take_redraw());
    for _ in 0..100 {
        screen.poll();
        assert!(!screen.take_redraw());
    }
    screen
        .events_tx
        .send(ChatEvent::Connected("[::1]:62600".into()))
        .unwrap();
    screen.poll();
    assert!(screen.take_redraw());
    assert!(!screen.take_redraw());
    screen.events_tx.send(ChatEvent::Closed(Ok(()))).unwrap();
    screen.poll();
    assert!(screen.take_redraw());
    assert!(!screen.take_redraw());
}

#[test]
fn confirms_ipv6_without_connecting() {
    let mut screen = NightfallScreen::new();
    screen.handle_key(KeyCode::Tab);
    for character in "  ::1  ".chars() {
        screen.handle_key(KeyCode::Char(character));
    }
    assert_eq!(
        screen.handle_key(KeyCode::Enter),
        Some(ConnectionRequest::Connect("::1".into()))
    );
    assert_eq!(screen.status, "Peer selected: [::1]:62600");
    assert!(!screen.invalid);
}

#[test]
fn rejects_empty_ipv4_and_invalid_addresses() {
    for input in ["", "   ", "127.0.0.1", "not-an-ip", "[::1]:62600"] {
        let mut screen = NightfallScreen::new();
        screen.handle_key(KeyCode::Tab);
        for character in input.chars() {
            screen.handle_key(KeyCode::Char(character));
        }
        assert_eq!(screen.handle_key(KeyCode::Enter), None);
        assert!(screen.invalid, "accepted {input:?}");
    }
}

#[test]
fn typing_and_backspace_reset_validation() {
    let mut screen = NightfallScreen::new();
    screen.handle_key(KeyCode::Tab);
    screen.handle_key(KeyCode::Enter);
    screen.handle_key(KeyCode::Char('q'));
    assert_eq!(screen.ipv6, "q");
    assert!(!screen.invalid);
    screen.handle_key(KeyCode::Backspace);
    assert!(screen.ipv6.is_empty());
}

#[test]
fn renders_prompt_and_survives_small_terminals() {
    let mut screen = NightfallScreen::new();
    screen.handle_key(KeyCode::Tab);
    for (width, height) in [(120, 36), (80, 24), (30, 8), (5, 3), (1, 1)] {
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        terminal.draw(|frame| render(frame, &screen)).unwrap();
        if width == 120 {
            let lines: Vec<String> = terminal
                .backend()
                .buffer()
                .content
                .chunks(width as usize)
                .map(|row| row.iter().map(|cell| cell.symbol()).collect())
                .collect();
            let column = |text: &str| {
                lines
                    .iter()
                    .find_map(|line| line.find(text))
                    .expect("expected text in Nightfall setup")
            };
            let title_row = lines
                .iter()
                .position(|line| line.contains("Nightfall"))
                .expect("expected title in Nightfall setup");
            assert_eq!(title_row, 2);
            assert_eq!(column("Listen"), column("Local IPv6"));
            let text = lines.concat();
            assert!(text.contains("Nightfall"));
            assert!(text.contains("Peer code or IPv6"));
        }
        for character in "200:1234:5678:9abc:def0:1234:5678:9abc".chars() {
            screen.handle_key(KeyCode::Char(character));
        }
        terminal.draw(|frame| render(frame, &screen)).unwrap();
    }
}

#[test]
fn listen_does_not_require_or_validate_a_peer_ip() {
    let mut screen = NightfallScreen::new();
    assert_eq!(
        screen.handle_key(KeyCode::Enter),
        Some(ConnectionRequest::Listen)
    );
    screen.ipv6 = "not-an-ip".into();
    assert_eq!(
        screen.handle_key(KeyCode::Enter),
        Some(ConnectionRequest::Listen)
    );
    assert!(!screen.invalid);
    let mut terminal = Terminal::new(TestBackend::new(120, 36)).unwrap();
    terminal.draw(|frame| render(frame, &screen)).unwrap();
    let text: String = terminal
        .backend()
        .buffer()
        .content
        .iter()
        .map(|cell| cell.symbol())
        .collect();
    assert!(!text.contains("Peer code or IPv6"));
    assert!(text.contains("62600"));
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

async fn ipv6_pair() -> (TcpStream, TcpStream, [u8; 32]) {
    let reserved = std::net::TcpListener::bind("[::1]:0").unwrap();
    let port = reserved.local_addr().unwrap().port();
    drop(reserved);
    let (inbound, outbound) = tokio::join!(
        connect_peer(ConnectionRequest::Listen, port),
        connect_peer(ConnectionRequest::Connect("::1".into()), port),
    );
    let (inbound, inbound_key) = inbound.unwrap();
    let (outbound, outbound_key) = outbound.unwrap();
    assert_eq!(inbound_key, outbound_key);
    (inbound, outbound, inbound_key)
}

fn encrypted_frame(key: &[u8; 32], message: &[u8]) -> Vec<u8> {
    let mut encoded = vec![1, 1];
    encoded.extend_from_slice(message);
    let (ciphertext, nonce) = crate::encryption::crypto::encrypt_message(key, &encoded).unwrap();
    let mut frame = Vec::new();
    frame.extend_from_slice(&(ciphertext.len() as u32).to_be_bytes());
    frame.extend_from_slice(&nonce);
    frame.extend_from_slice(&ciphertext);
    frame
}

#[tokio::test]
async fn helpers_support_bidirectional_chat_and_fragmented_messages() {
    tokio::time::timeout(Duration::from_secs(5), async {
        let (inbound, outbound, key) = ipv6_pair().await;
        let (outgoing, messages) = tokio::sync::mpsc::channel(8);
        let (events_tx, events_rx) = mpsc::channel();
        let session = tokio::spawn(async move {
            exchange_messages(inbound, key, messages, &events_tx).await.unwrap();
        });
        assert!(matches!(next_event(&events_rx).await, ChatEvent::Connected(_)));
        let (mut reader, mut writer) = outbound.into_split();
        let mut frames = encrypted_frame(&key, b"first");
        frames.extend_from_slice(&encrypted_frame(&key, b"second"));
        let third_message = format!("part{}", "x".repeat(MAX_MESSAGE_BYTES - 5));
        let third_frame = encrypted_frame(&key, third_message.as_bytes());
        frames.extend_from_slice(&third_frame[..5]);
        writer.write_all(&frames).await.unwrap();
        assert!(matches!(next_event(&events_rx).await, ChatEvent::Received(message) if message == "first"));
        assert!(matches!(next_event(&events_rx).await, ChatEvent::Received(message) if message == "second"));
        outgoing.send("reply".into()).await.unwrap();
        let reply = loop {
            let length = reader.read_u32().await.unwrap() as usize;
            let mut nonce = [0u8; 12];
            let mut ciphertext = vec![0u8; length];
            reader.read_exact(&mut nonce).await.unwrap();
            reader.read_exact(&mut ciphertext).await.unwrap();
            let plaintext = crate::encryption::crypto::decrypt_message(&key, &ciphertext, nonce).unwrap();
            let message = crate::connectivity::hybrid_connection::protocol::Message::decode(&plaintext).unwrap();
            if let crate::connectivity::hybrid_connection::protocol::Message::Chat(_) = message {
                break message;
            }
        };
        assert_eq!(
            reply,
            crate::connectivity::hybrid_connection::protocol::Message::Chat("reply".into())
        );
        assert!(matches!(next_event(&events_rx).await, ChatEvent::Sent(message) if message == "reply"));
        writer.write_all(&third_frame[5..]).await.unwrap();
        assert!(matches!(next_event(&events_rx).await, ChatEvent::Received(message) if message == third_message));
        writer.shutdown().await.unwrap();
        session.await.unwrap();
    }).await.unwrap();
}

#[tokio::test]
async fn rejects_oversized_peer_messages() {
    tokio::time::timeout(Duration::from_secs(5), async {
        let (inbound, mut outbound, key) = ipv6_pair().await;
        let (outgoing, messages) = tokio::sync::mpsc::channel(8);
        let (events_tx, events_rx) = mpsc::channel();
        let session =
            tokio::spawn(
                async move { exchange_messages(inbound, key, messages, &events_tx).await },
            );
        assert!(matches!(
            next_event(&events_rx).await,
            ChatEvent::Connected(_)
        ));
        outbound
            .write_u32(
                (crate::connectivity::hybrid_connection::protocol::MAX_ENCODED_MESSAGE + 17) as u32,
            )
            .await
            .unwrap();
        assert_eq!(
            session.await.unwrap().unwrap_err().kind(),
            std::io::ErrorKind::InvalidData
        );
        drop(outgoing);
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn rejects_corrupted_and_truncated_encrypted_frames() {
    use std::io::ErrorKind;

    tokio::time::timeout(Duration::from_secs(5), async {
        for (frame_kind, expected) in [
            ("ciphertext", ErrorKind::InvalidData),
            ("nonce", ErrorKind::InvalidData),
            ("wrong-key", ErrorKind::InvalidData),
            ("short-length", ErrorKind::InvalidData),
            ("truncated", ErrorKind::UnexpectedEof),
            ("control", ErrorKind::InvalidData),
        ] {
            let (inbound, mut outbound, key) = ipv6_pair().await;
            let (_outgoing, messages) = tokio::sync::mpsc::channel(8);
            let (events_tx, events_rx) = mpsc::channel();
            let session =
                tokio::spawn(
                    async move { exchange_messages(inbound, key, messages, &events_tx).await },
                );
            assert!(matches!(
                next_event(&events_rx).await,
                ChatEvent::Connected(_)
            ));
            let mut frame = encrypted_frame(&key, b"hello");
            match frame_kind {
                "ciphertext" => *frame.last_mut().unwrap() ^= 1,
                "nonce" => frame[4] ^= 1,
                "wrong-key" => frame = encrypted_frame(&[0u8; 32], b"hello"),
                "short-length" => frame = 15u32.to_be_bytes().to_vec(),
                "truncated" => frame.truncate(frame.len() - 1),
                "control" => frame = encrypted_frame(&key, b"hello\n"),
                _ => unreachable!(),
            }
            outbound.write_all(&frame).await.unwrap();
            outbound.shutdown().await.unwrap();
            assert_eq!(session.await.unwrap().unwrap_err().kind(), expected);
            assert!(!events_rx
                .try_iter()
                .any(|event| matches!(event, ChatEvent::Received(_))));
        }
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn handshake_rejects_invalid_peer_public_key() {
    tokio::time::timeout(Duration::from_secs(5), async {
        let listener = tokio::net::TcpListener::bind("[::1]:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let (inbound, outbound) = tokio::join!(listener.accept(), TcpStream::connect(address));
        let (mut inbound, _) = inbound.unwrap();
        let mut outbound = outbound.unwrap();
        let (result, ()) = tokio::join!(
            init_connection::perform_handshake(&mut inbound, false),
            async {
                outbound.write_all(&[0u8; 32]).await.unwrap();
                let mut public_key = [0u8; 32];
                outbound.read_exact(&mut public_key).await.unwrap();
            }
        );
        assert_eq!(result.unwrap_err().kind(), std::io::ErrorKind::InvalidData);
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn reports_listener_bind_errors() {
    let occupied = tokio::net::TcpListener::bind("[::]:0").await.unwrap();
    let result = connect_peer(
        ConnectionRequest::Listen,
        occupied.local_addr().unwrap().port(),
    )
    .await;
    assert!(result.is_err());
}

#[tokio::test]
async fn cancelling_listen_releases_the_port() {
    let reserved = std::net::TcpListener::bind("[::1]:0").unwrap();
    let port = reserved.local_addr().unwrap().port();
    drop(reserved);
    let session = tokio::spawn(connect_peer(ConnectionRequest::Listen, port));
    tokio::task::yield_now().await;
    session.abort();
    assert!(session.await.unwrap_err().is_cancelled());
    let listener = tokio::net::TcpListener::bind(format!("[::]:{port}"))
        .await
        .unwrap();
    drop(listener);
}

#[test]
fn chat_queues_input_and_displays_received_messages() {
    let mut screen = NightfallScreen::new();
    let (outgoing, mut messages) = tokio::sync::mpsc::channel(8);
    screen.outgoing = Some(outgoing);
    screen
        .events_tx
        .send(ChatEvent::Connected("[::1]:62600".into()))
        .unwrap();
    screen
        .events_tx
        .send(ChatEvent::Received("hello from peer".into()))
        .unwrap();
    screen.poll();
    for character in "hello back".chars() {
        screen.handle_key(KeyCode::Char(character));
    }
    assert_eq!(screen.handle_key(KeyCode::Enter), None);
    assert_eq!(messages.try_recv().unwrap(), "hello back");
    assert!(screen.input.is_empty());
    screen
        .events_tx
        .send(ChatEvent::Sent("hello back".into()))
        .unwrap();
    screen.poll();
    screen.push_message(false, "wrapword ".repeat(20));
    assert_eq!(screen.history.len(), 3);
    for (width, height) in [(120, 36), (30, 8), (5, 3), (1, 1)] {
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        terminal.draw(|frame| render(frame, &screen)).unwrap();
        if width == 120 {
            let rows: Vec<String> = terminal
                .backend()
                .buffer()
                .content
                .chunks(width as usize)
                .map(|row| row.iter().map(|cell| cell.symbol()).collect())
                .collect();
            let text = rows.concat();
            assert!(text.contains("NIGHTFALL"));
            assert!(text.contains("SESSION: ACTIVE"));
            assert!(text.contains("PEER: CONNECTED"));
            assert!(text.contains("◀ REMOTE"));
            assert!(text.contains("LOCAL ▶"));
            assert!(text.contains("└─ hello from peer"));
            assert!(text.contains("└─ hello back"));
            assert!(text.contains("Message"));
            assert!(rows.iter().filter(|row| row.contains("wrapword")).count() > 1);
            let remote_column = rows.iter().find_map(|row| row.find("◀ REMOTE")).unwrap();
            let local_column = rows.iter().find_map(|row| row.find("LOCAL ▶")).unwrap();
            assert!(local_column > remote_column);
        }
    }
    screen.events_tx.send(ChatEvent::Closed(Ok(()))).unwrap();
    screen.poll();
    assert!(screen.phase == Phase::Closed);
    assert_eq!(screen.status, "Peer disconnected");
    assert!(screen.outgoing.is_none());
    let mut terminal = Terminal::new(TestBackend::new(80, 24)).unwrap();
    terminal.draw(|frame| render(frame, &screen)).unwrap();
    let text: String = terminal
        .backend()
        .buffer()
        .content
        .iter()
        .map(|cell| cell.symbol())
        .collect();
    assert!(text.contains("SESSION: CLOSED"));
    assert!(text.contains("PEER: DISCONNECTED"));
}

#[test]
fn close_discards_stale_events_and_bounds_history() {
    let mut screen = NightfallScreen::new();
    for index in 0..MAX_HISTORY + 5 {
        screen.push_message(false, format!("message {index}"));
    }
    assert_eq!(screen.history.len(), MAX_HISTORY);
    assert_eq!(screen.history.front().unwrap().1, "message 5");
    let old_events = screen.events_tx.clone();
    screen.close();
    assert!(old_events
        .send(ChatEvent::Connected("stale peer".into()))
        .is_err());
    screen.poll();
    assert!(screen.phase == Phase::Setup);
    assert!(screen.history.is_empty());
}

#[test]
fn chat_footer_tracks_active_connection_and_hides_it_when_closed() {
    let mut screen = NightfallScreen::new();
    screen
        .events_tx
        .send(ChatEvent::Connected("[::1]:62600".into()))
        .unwrap();
    for (transport, expected) in [
        ("Yggdrasil", "[IPv6]"),
        ("Direct IPv4", "[IPv4]"),
        ("Direct IPv4 (fallback unavailable)", "[IPv4]"),
        ("Yggdrasil; retrying IPv4 1/3", "[IPv6]"),
    ] {
        screen
            .events_tx
            .send(ChatEvent::TransportChanged(transport.into()))
            .unwrap();
        screen.poll();
        let mut terminal = Terminal::new(TestBackend::new(120, 36)).unwrap();
        terminal.draw(|frame| render(frame, &screen)).unwrap();
        let rows: Vec<String> = terminal
            .backend()
            .buffer()
            .content
            .chunks(120)
            .map(|row| row.iter().map(|cell| cell.symbol()).collect())
            .collect();
        let footer = rows
            .iter()
            .find(|row| row.contains("[ Enter ] Send"))
            .unwrap();
        assert!(footer.contains(expected), "{transport}");
    }
    screen.events_tx.send(ChatEvent::Closed(Ok(()))).unwrap();
    screen.poll();
    let mut terminal = Terminal::new(TestBackend::new(120, 36)).unwrap();
    terminal.draw(|frame| render(frame, &screen)).unwrap();
    let text: String = terminal
        .backend()
        .buffer()
        .content
        .iter()
        .map(|cell| cell.symbol())
        .collect();
    assert!(!text.contains("[IPv4]") && !text.contains("[IPv6]"));
}
