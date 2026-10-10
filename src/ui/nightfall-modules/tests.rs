use super::*;
use ratatui::{backend::TestBackend, Terminal};
use std::time::Duration;
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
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
            let text: String = terminal
                .backend()
                .buffer()
                .content
                .iter()
                .map(|cell| cell.symbol())
                .collect();
            assert!(text.contains("NIGHTFALL"));
            assert!(text.contains("Peer IPv6"));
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
    assert!(!text.contains("Peer IPv6"));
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

async fn ipv6_pair() -> (TcpStream, TcpStream) {
    let reserved = std::net::TcpListener::bind("[::1]:0").unwrap();
    let port = reserved.local_addr().unwrap().port();
    drop(reserved);
    let (inbound, outbound) = tokio::join!(
        connect_peer(ConnectionRequest::Listen, port),
        connect_peer(ConnectionRequest::Connect("::1".into()), port),
    );
    (inbound.unwrap(), outbound.unwrap())
}

#[tokio::test]
async fn helpers_support_bidirectional_chat_and_fragmented_messages() {
    tokio::time::timeout(Duration::from_secs(5), async {
        let (inbound, outbound) = ipv6_pair().await;
        let (outgoing, messages) = tokio::sync::mpsc::channel(8);
        let (events_tx, events_rx) = mpsc::channel();
        let session = tokio::spawn(async move {
            exchange_messages(inbound, messages, &events_tx).await.unwrap();
        });
        assert!(matches!(next_event(&events_rx).await, ChatEvent::Connected(_)));
        let (reader, mut writer) = outbound.into_split();
        let mut lines = BufReader::new(reader).lines();
        writer.write_all(b"first\nsecond\npart").await.unwrap();
        assert!(matches!(next_event(&events_rx).await, ChatEvent::Received(message) if message == "first"));
        assert!(matches!(next_event(&events_rx).await, ChatEvent::Received(message) if message == "second"));
        outgoing.send("reply".into()).await.unwrap();
        assert_eq!(lines.next_line().await.unwrap().unwrap(), "reply");
        assert!(matches!(next_event(&events_rx).await, ChatEvent::Sent(message) if message == "reply"));
        let tail = "x".repeat(2000);
        writer.write_all(format!("{tail}\n").as_bytes()).await.unwrap();
        assert!(matches!(next_event(&events_rx).await, ChatEvent::Received(message) if message == format!("part{tail}")));
        writer.shutdown().await.unwrap();
        session.await.unwrap();
    }).await.unwrap();
}

#[tokio::test]
async fn rejects_oversized_peer_messages() {
    tokio::time::timeout(Duration::from_secs(5), async {
        let (inbound, mut outbound) = ipv6_pair().await;
        let (outgoing, messages) = tokio::sync::mpsc::channel(8);
        let (events_tx, events_rx) = mpsc::channel();
        let session =
            tokio::spawn(async move { exchange_messages(inbound, messages, &events_tx).await });
        assert!(matches!(
            next_event(&events_rx).await,
            ChatEvent::Connected(_)
        ));
        outbound
            .write_all(&vec![b'x'; MAX_MESSAGE_BYTES + 1])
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
    assert_eq!(screen.history.len(), 2);
    for (width, height) in [(120, 36), (30, 8), (5, 3), (1, 1)] {
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        terminal.draw(|frame| render(frame, &screen)).unwrap();
        if width == 120 {
            let text: String = terminal
                .backend()
                .buffer()
                .content
                .iter()
                .map(|cell| cell.symbol())
                .collect();
            assert!(text.contains("Peer: hello from peer"));
            assert!(text.contains("You: hello back"));
            assert!(text.contains("Message"));
        }
    }
    screen.events_tx.send(ChatEvent::Closed(Ok(()))).unwrap();
    screen.poll();
    assert!(screen.phase == Phase::Closed);
    assert_eq!(screen.status, "Peer disconnected");
    assert!(screen.outgoing.is_none());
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
