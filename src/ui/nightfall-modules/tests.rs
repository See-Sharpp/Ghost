use super::*;
use ratatui::{backend::TestBackend, Terminal};
use std::time::Duration;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
};

#[test]
fn peer_input_accepts_alias_characters_and_keeps_capital_display() {
    let mut input = String::new();
    for character in "ab c1-é".chars() {
        edit_code_input(&mut input, KeyCode::Char(character));
    }
    assert_eq!(input, "AB C1-");
    assert!(edit_code_input(&mut input, KeyCode::Backspace));
    assert_eq!(input, "AB C1");
    assert!(!edit_code_input(&mut input, KeyCode::Enter));
}

#[test]
fn alias_resolves_case_insensitively_to_the_saved_five_word_code() {
    let fixture = crate::peers::store_peers::tests::Fixture::new();
    let words = code::parse_code("abacus abdomen abdominal abide abiding").unwrap();
    fixture.add(words.clone(), Some("Alice-1".into())).unwrap();
    let mut screen = NightfallScreen::new();
    for character in "aLiCe-1".chars() {
        screen.handle_key(KeyCode::Char(character));
    }
    let request = screen.handle_key_with_lookup(KeyCode::Enter, |alias| fixture.load(alias));
    assert_eq!(request, Some(ConnectionRequest::ConnectCode(words)));
    assert!(!screen.invalid);

    let alias = "ABIDING ABIDE ABDOMINAL ABDOMEN ABACUS";
    let words = code::parse_code("abacus abdomen abdominal abide abiding").unwrap();
    fixture.modify(words.clone(), alias.into()).unwrap();
    screen.peer_input = alias.into();
    assert_eq!(
        screen.handle_key_with_lookup(KeyCode::Enter, |alias| fixture.load(alias)),
        Some(ConnectionRequest::ConnectCode(words))
    );
}

#[test]
fn saved_aliases_codes_and_recent_selections_connect_using_the_saved_ipv6() {
    let fixture = crate::peers::store_peers::tests::Fixture::new();
    let words = code::parse_code("abacus abdomen abdominal abide abiding").unwrap();
    let ipv6 = "200:abcd::1".parse().unwrap();
    fixture
        .add_with_ipv6(words.clone(), Some("Alice-1".into()), ipv6)
        .unwrap();
    for input in ["ALICE-1", "ABACUS, ABDOMEN ABDOMINAL ABIDE ABIDING"] {
        let mut screen = NightfallScreen::new();
        screen.peer_input = input.into();
        let request = screen.handle_key_with_lookup(KeyCode::Enter, |input| {
            Ok(fixture.load(input.clone())?.or_else(|| {
                let words = code::parse_code(&input)?;
                fixture
                    .list()
                    .unwrap()
                    .into_iter()
                    .find(|peer| peer.words == words)
            }))
        });
        assert_eq!(
            request,
            Some(ConnectionRequest::ConnectSaved {
                ipv6,
                words: words.clone(),
            })
        );
        assert!(!screen.invalid);
    }

    let mut screen = NightfallScreen::new();
    screen.recent = vec![words.join(" ")];
    screen.handle_key(KeyCode::Down);
    assert_eq!(
        screen.handle_key_with_lookup(KeyCode::Enter, |_| {
            Ok(fixture.list()?.into_iter().next())
        }),
        Some(ConnectionRequest::ConnectSaved { ipv6, words })
    );
}

#[test]
fn unknown_alias_and_lookup_failures_do_not_start_a_connection() {
    let mut screen = NightfallScreen::new();
    screen.peer_input = "MISSING".into();
    assert_eq!(
        screen.handle_key_with_lookup(KeyCode::Enter, |_| Ok(None)),
        None
    );
    assert!(screen.invalid);
    screen.handle_key_with_lookup(KeyCode::Enter, |_| Err(anyhow::anyhow!("bad JSON")));
    assert!(screen.status.contains("bad JSON"));

    screen.peer_input = "ABACUS ABDOMEN ABDOMINAL ABIDE ABIDING".into();
    assert!(matches!(
        screen.handle_key_with_lookup(KeyCode::Enter, |_| Err(anyhow::anyhow!("bad JSON"))),
        Some(ConnectionRequest::ConnectCode(_))
    ));
}

#[test]
fn only_successful_identified_connections_are_saved_and_existing_aliases_survive() {
    let fixture = crate::peers::store_peers::tests::Fixture::new();
    let words = code::parse_code("abacus abdomen abdominal abide abiding").unwrap();
    let mut screen = NightfallScreen::new();
    screen
        .events_tx
        .send(ChatEvent::PeerIdentified(words.join(" ")))
        .unwrap();
    assert!(
        !screen.poll_with_store(|words, alias, ipv6| { fixture.add_with_ipv6(words, alias, ipv6) })
    );
    assert!(fixture.list().unwrap().is_empty());
    screen
        .events_tx
        .send(ChatEvent::Closed(Err("failed".into())))
        .unwrap();
    screen.poll_with_store(|words, alias, ipv6| fixture.add_with_ipv6(words, alias, ipv6));
    assert!(fixture.list().unwrap().is_empty());

    screen
        .events_tx
        .send(ChatEvent::Connected("[200:abcd::1]:62600".into()))
        .unwrap();
    assert!(screen.poll_with_store(|words, alias, ipv6| {
        assert!(alias.is_none());
        assert_eq!(ipv6, "200:abcd::1".parse::<Ipv6Addr>().unwrap());
        fixture.add_with_ipv6(words, alias, ipv6)
    }));
    assert_eq!(fixture.list().unwrap()[0].words, words);
    assert!(fixture.list().unwrap()[0].alias.is_none());
    assert_eq!(
        fixture.list().unwrap()[0].ipv6,
        Some("200:abcd::1".parse().unwrap())
    );
    fixture.modify(words.clone(), "Friend".into()).unwrap();
    screen
        .events_tx
        .send(ChatEvent::Connected("[200:abcd::2]:51847".into()))
        .unwrap();
    screen.poll_with_store(|words, alias, ipv6| fixture.add_with_ipv6(words, alias, ipv6));
    let saved = fixture.list().unwrap();
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0].alias.as_deref(), Some("friend"));
    assert_eq!(saved[0].ipv6, Some("200:abcd::2".parse().unwrap()));
}

#[test]
fn storage_failure_is_visible_without_closing_the_chat() {
    let mut screen = NightfallScreen::new();
    screen
        .events_tx
        .send(ChatEvent::PeerIdentified(
            "abacus abdomen abdominal abide abiding".into(),
        ))
        .unwrap();
    screen
        .events_tx
        .send(ChatEvent::Connected("[::1]:62600".into()))
        .unwrap();
    screen.poll_with_store(|_, _, _| Err(anyhow::anyhow!("disk full")));
    assert!(screen.phase == Phase::Chat);
    assert!(render_setup_text(&screen).contains("Peer not saved: disk full"));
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
fn connects_with_a_typed_five_word_code() {
    let mut screen = NightfallScreen::new();
    for character in "  abacus abdomen abdominal abide abiding".chars() {
        screen.handle_key(KeyCode::Char(character));
    }
    assert_eq!(
        screen.peer_input,
        "  ABACUS ABDOMEN ABDOMINAL ABIDE ABIDING"
    );
    let request = screen.handle_key_with_lookup(KeyCode::Enter, |_| Ok(None));
    assert!(matches!(request, Some(ConnectionRequest::ConnectCode(words)) if words.len() == 5));
    assert!(!screen.invalid);
}

#[test]
fn rejects_anything_but_five_listed_words() {
    for input in ["", "   ", "abacus", "abacus abdomen abdominal abide zzzzz"] {
        let mut screen = NightfallScreen::new();
        for character in input.chars() {
            screen.handle_key(KeyCode::Char(character));
        }
        assert_eq!(
            screen.handle_key_with_lookup(KeyCode::Enter, |_| Ok(None)),
            None
        );
        assert!(screen.invalid, "accepted {input:?}");
    }
}

#[test]
fn typing_and_backspace_reset_validation() {
    let mut screen = NightfallScreen::new();
    screen.handle_key(KeyCode::Enter);
    assert!(screen.invalid);
    screen.handle_key(KeyCode::Char('q'));
    assert_eq!(screen.peer_input, "Q");
    assert!(!screen.invalid);
    screen.handle_key(KeyCode::Backspace);
    assert!(screen.peer_input.is_empty());
}

#[test]
fn starts_in_connect_mode_and_tab_switches_to_listen() {
    let mut screen = NightfallScreen::new();
    assert!(screen.mode == Mode::Connect);
    screen.handle_key(KeyCode::Tab);
    assert!(screen.mode == Mode::Listen);
    assert_eq!(
        screen.handle_key(KeyCode::Enter),
        Some(ConnectionRequest::Listen)
    );
}

#[test]
fn arrows_pick_recent_peers_and_fill_the_input() {
    let mut screen = NightfallScreen::new();
    screen.handle_key(KeyCode::Down);
    assert!(screen.peer_input.is_empty());
    screen.recent = vec!["one two three four five".into(), "a b c d e".into()];
    screen.handle_key(KeyCode::Down);
    assert_eq!(screen.peer_input, "ONE TWO THREE FOUR FIVE");
    screen.handle_key(KeyCode::Down);
    assert_eq!(screen.peer_input, "A B C D E");
    screen.handle_key(KeyCode::Up);
    assert_eq!(screen.recent_selected, Some(0));
}

#[test]
fn recent_peers_are_deduplicated_newest_first_and_capped() {
    let mut list = Vec::new();
    for index in 0..15 {
        recent::push_front(&mut list, &format!("peer {index}"));
    }
    recent::push_front(&mut list, "peer 12");
    assert_eq!(list.len(), recent::MAX_RECENT);
    assert_eq!(list[0], "peer 12");
    assert_eq!(list.iter().filter(|code| *code == "peer 12").count(), 1);
}

fn render_setup_text(screen: &NightfallScreen) -> String {
    let mut terminal = Terminal::new(TestBackend::new(120, 36)).unwrap();
    terminal.draw(|frame| render(frame, screen)).unwrap();
    terminal
        .backend()
        .buffer()
        .content
        .iter()
        .map(|cell| cell.symbol())
        .collect()
}

#[test]
fn setup_shows_recent_peers_tip_and_own_code() {
    let mut screen = NightfallScreen::new();
    let text = render_setup_text(&screen);
    assert!(text.contains("No past connections"));
    assert!(text.contains(" TIP "));
    assert!(!text.contains("62600"));
    assert!(!text.contains("IPv6"));
    assert!(!text.contains("One code. One private connection."));
    assert!(!text.contains("MAKE A CONNECTION"));
    assert!(!text.contains(CONNECT_HINT));
    screen.handle_key(KeyCode::Enter);
    assert!(render_setup_text(&screen).contains(CONNECT_HINT));
    screen.recent = vec!["one two three four five".into()];
    assert!(render_setup_text(&screen).contains("ONE TWO THREE FOUR FIVE"));

    screen.my_code = "ALPHA BRAVO CHARLIE DELTA ECHO".into();
    screen.handle_key(KeyCode::Tab);
    let text = render_setup_text(&screen);
    assert!(text.contains("ALPHA BRAVO CHARLIE DELTA ECHO"));
    assert!(text.contains("RECENT PEERS"));
}

#[test]
fn renders_prompt_and_survives_small_terminals() {
    let mut screen = NightfallScreen::new();
    for (width, height) in [
        (160, 48),
        (120, 36),
        (80, 24),
        (78, 22),
        (30, 8),
        (5, 3),
        (1, 1),
    ] {
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        terminal.draw(|frame| render(frame, &screen)).unwrap();
        if width >= 78 {
            let lines: Vec<String> = terminal
                .backend()
                .buffer()
                .content
                .chunks(width as usize)
                .map(|row| row.iter().map(|cell| cell.symbol()).collect())
                .collect();
            let position = |text: &str| {
                lines
                    .iter()
                    .enumerate()
                    .find_map(|(row, line)| line.find(text).map(|column| (column, row)))
                    .expect("expected text in Nightfall setup")
            };
            let connection = position(" CONNECTION ");
            let recent = position(" RECENT PEERS ");
            let field = position("ALIAS OR 5 WORDS");
            assert_eq!(connection.1, recent.1, "panels must share a top edge");
            assert!(field.0 < recent.0, "peer list belongs beside the input");
            assert!(position(" TIP ").1 > field.1);
            assert!(position("ENTER  /  CONNECT").1 > field.1);
            let text = lines.concat();
            assert!(text.contains("N I G H T F A L L"));
            assert!(text.contains("No past connections"));
            assert!(!text.contains("IPv6"));
        }
        for character in "alpha bravo charlie".chars() {
            screen.handle_key(KeyCode::Char(character));
        }
        terminal.draw(|frame| render(frame, &screen)).unwrap();
    }
}

#[test]
fn listen_does_not_require_a_peer_code() {
    let mut screen = NightfallScreen::new();
    screen.handle_key(KeyCode::Tab);
    assert_eq!(
        screen.handle_key(KeyCode::Enter),
        Some(ConnectionRequest::Listen)
    );
    screen.peer_input = "not a code".into();
    assert_eq!(
        screen.handle_key(KeyCode::Enter),
        Some(ConnectionRequest::Listen)
    );
    assert!(!screen.invalid);
    let text = render_setup_text(&screen);
    assert!(!text.contains("ALIAS OR 5 WORDS"));
    assert!(text.contains("YOUR CODE"));
}

#[test]
fn setup_highlights_mode_selection_and_reconnect_target() {
    use crate::ui::home::{CP_BLACK, CP_CYAN, CP_YELLOW};

    let mut screen = NightfallScreen::new();
    screen.recent = vec!["abacus abdomen abdominal abide abiding".into()];
    screen.handle_key(KeyCode::Down);
    for listen in [false, true] {
        if listen {
            screen.handle_key(KeyCode::Tab);
        }
        let mut terminal = Terminal::new(TestBackend::new(120, 36)).unwrap();
        terminal.draw(|frame| render(frame, &screen)).unwrap();
        let buffer = terminal.backend().buffer();
        let find = |text: &str| {
            (0..buffer.area.height)
                .find_map(|y| {
                    let row: String = (0..buffer.area.width)
                        .map(|x| buffer[(x, y)].symbol())
                        .collect();
                    row.find(text)
                        .map(|byte| (row[..byte].chars().count() as u16, y))
                })
                .unwrap()
        };
        let mode = find(if listen { " LISTEN " } else { " CONNECT " });
        assert_eq!(buffer[mode].bg, CP_YELLOW);
        assert_eq!(buffer[mode].fg, CP_BLACK);
        let peer = find("ABACUS ABDOMEN");
        assert_eq!(buffer[peer].fg == CP_CYAN, !listen);
    }
}

#[test]
fn compact_setup_keeps_codes_and_actions_visible_in_both_modes() {
    let mut screen = NightfallScreen::new();
    screen.my_code = "ABDOMINAL ABDOMINAL ABDOMINAL ABDOMINAL ABDOMINAL".into();
    screen.recent = vec![
        "abdomen abdominal abide abiding ability".into(),
        "abacus abdomen abdominal abide abiding".into(),
        "abacus abdomen abdominal abide ability".into(),
    ];
    for (width, height) in [(78, 22), (80, 24), (120, 36)] {
        for listen in [false, true] {
            screen.mode = if listen { Mode::Listen } else { Mode::Connect };
            screen.reset_status();
            let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
            terminal.draw(|frame| render(frame, &screen)).unwrap();
            let rows = terminal
                .backend()
                .buffer()
                .content
                .chunks(width as usize)
                .map(|row| row.iter().map(|cell| cell.symbol()).collect::<String>())
                .collect::<Vec<_>>();
            let text = rows.join("\n");
            assert!(text.contains(if listen {
                "ENTER  /  LISTEN"
            } else {
                "ENTER  /  CONNECT"
            }));
            assert!(text.contains(" TIP "));
            assert!(text.contains(TIPS[screen.tip]), "{text}");
            let main: String = rows
                .iter()
                .map(|row| row.chars().take(width as usize * 3 / 5).collect::<String>())
                .collect();
            if listen {
                assert_eq!(main.matches("ABDOMINAL").count(), 5, "{width} x {height}");
            }
            assert!(
                text.contains("ABIDING"),
                "second peer clipped at {width} x {height}\n{text}"
            );
            assert_eq!(text.matches("ABILITY").count(), 2, "{text}");
        }
    }
    screen.phase = Phase::Waiting;
    screen.status = "Listening for a peer...".into();
    let text = render_setup_text(&screen);
    assert!(text.contains("Listening for a peer..."));
    assert!(text.contains("Cancel"));
    assert!(!text.contains("ENTER  /"));
    assert!(!text.contains(" Mode "));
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

#[tokio::test]
async fn cached_ipv6_connects_directly_and_rejects_a_different_peer_code() {
    use crate::identity::{handshake, keys::Identity};
    use ed25519_dalek::SigningKey;

    let alice = Identity {
        identity: SigningKey::from_bytes(&[1; 32]),
        code: SigningKey::from_bytes(&[101; 32]),
    };
    let bob = Identity {
        identity: SigningKey::from_bytes(&[2; 32]),
        code: SigningKey::from_bytes(&[102; 32]),
    };
    let code_public = bob.code_public();
    let words = tokio::task::spawn_blocking(move || code::code_words(&code_public))
        .await
        .unwrap()
        .unwrap();

    tokio::time::timeout(Duration::from_secs(10), async {
        for matches in [true, false] {
            let mut expected = words.clone();
            if !matches {
                expected[0] = if expected[0] == "abacus" {
                    "zoom"
                } else {
                    "abacus"
                }
                .into();
            }
            let listener = tokio::net::TcpListener::bind("[::1]:0").await.unwrap();
            let port = listener.local_addr().unwrap().port();
            let (inbound, outbound) = tokio::join!(
                async {
                    let (mut stream, _) = listener.accept().await.unwrap();
                    let key = init_connection::perform_handshake(&mut stream, false)
                        .await
                        .unwrap();
                    (stream, key)
                },
                connect_peer(
                    ConnectionRequest::ConnectSaved {
                        ipv6: Ipv6Addr::LOCALHOST,
                        words: expected.clone(),
                    },
                    port,
                )
            );
            let (mut inbound, inbound_key) = inbound;
            let (mut outbound, outbound_key) = outbound.unwrap();
            assert_eq!(inbound_key, outbound_key);
            let (result, remote) = tokio::join!(
                connection::identify_peer(&mut outbound, &alice, None, Some(&expected)),
                handshake::exchange(&mut inbound, &bob)
            );
            assert!(remote.is_ok());
            if matches {
                let (peer, actual) = result.unwrap();
                assert_eq!(peer.identity_public, bob.identity_public());
                assert_eq!(actual, words);
            } else {
                assert_eq!(
                    result.err().unwrap(),
                    "Saved address belongs to a different peer"
                );
            }
        }
    })
    .await
    .unwrap();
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
