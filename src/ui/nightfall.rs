use std::{collections::VecDeque, net::Ipv6Addr, sync::mpsc, time::Duration};

use crossterm::event::KeyCode;
use ratatui::{
    layout::{Alignment, Constraint, Direction, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Paragraph, Tabs, Wrap},
    Frame,
};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::TcpStream,
    runtime::Runtime,
    task::JoinHandle,
};

use crate::connectivity::hybrid_connection::init_connection;

use super::home::{app_frame, CP_CYAN, CP_RED, CP_RED_DIM, CP_WHITE, CP_YELLOW};

pub const CHAT_PORT: u16 = 62600;
const MAX_MESSAGE_BYTES: usize = 4096;
const MAX_HISTORY: usize = 100;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Listen,
    Connect,
}

#[derive(Debug, PartialEq, Eq)]
pub enum ConnectionRequest {
    Listen,
    Connect(String),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    Setup,
    Waiting,
    Chat,
    Closed,
}

enum ChatEvent {
    LocalAddress(Result<String, String>),
    Connected(String),
    Received(String),
    Sent(String),
    Closed(Result<(), String>),
}

pub struct NightfallScreen {
    mode: Mode,
    phase: Phase,
    ipv6: String,
    status: String,
    invalid: bool,
    local_address: String,
    input: String,
    history: VecDeque<(bool, String)>,
    scroll_back: u16,
    events_tx: mpsc::Sender<ChatEvent>,
    events_rx: mpsc::Receiver<ChatEvent>,
    outgoing: Option<tokio::sync::mpsc::Sender<String>>,
    session: Option<JoinHandle<()>>,
    address_lookup: Option<JoinHandle<()>>,
    redraw: bool,
}

impl NightfallScreen {
    pub fn new() -> Self {
        let (events_tx, events_rx) = mpsc::channel();
        Self {
            mode: Mode::Listen,
            phase: Phase::Setup,
            ipv6: String::new(),
            status: format!("Ready to listen on port {CHAT_PORT}"),
            invalid: false,
            local_address: "Local IPv6 unavailable".into(),
            input: String::new(),
            history: VecDeque::new(),
            scroll_back: 0,
            events_tx,
            events_rx,
            outgoing: None,
            session: None,
            address_lookup: None,
            redraw: false,
        }
    }

    pub fn open(&mut self, runtime: &Runtime) {
        let events = self.events_tx.clone();
        self.local_address = "Retrieving local IPv6...".into();
        self.address_lookup = Some(runtime.spawn_blocking(move || {
            let result = init_connection::get_ipv6().map_err(|error| error.to_string());
            let _ = events.send(ChatEvent::LocalAddress(result));
        }));
    }

    pub fn start(&mut self, request: ConnectionRequest, runtime: &Runtime) {
        if !matches!(self.phase, Phase::Setup | Phase::Closed) {
            return;
        }
        self.status = match &request {
            ConnectionRequest::Listen => format!("Listening on [::]:{CHAT_PORT}"),
            ConnectionRequest::Connect(ipv6) => format!("Connecting to [{ipv6}]:{CHAT_PORT}..."),
        };
        self.phase = Phase::Waiting;
        self.invalid = false;
        self.history.clear();
        self.input.clear();
        self.scroll_back = 0;
        self.redraw = true;
        let (outgoing, messages) = tokio::sync::mpsc::channel(32);
        self.outgoing = Some(outgoing);
        let events = self.events_tx.clone();
        self.session = Some(runtime.spawn(async move {
            let result = match connect_peer(request, CHAT_PORT).await {
                Ok(stream) => exchange_messages(stream, messages, &events)
                    .await
                    .map_err(|error| error.to_string()),
                Err(error) => Err(error),
            };
            let _ = events.send(ChatEvent::Closed(result));
        }));
    }

    pub fn poll(&mut self) {
        while let Ok(event) = self.events_rx.try_recv() {
            match event {
                ChatEvent::LocalAddress(result) => {
                    self.local_address = match result {
                        Ok(address) => format!("Local IPv6: {address}"),
                        Err(error) => format!("Local IPv6 unavailable: {error}"),
                    };
                }
                ChatEvent::Connected(peer) => {
                    self.phase = Phase::Chat;
                    self.status = format!("Connected to {peer}");
                    self.redraw = true;
                }
                ChatEvent::Received(message) => self.push_message(false, message),
                ChatEvent::Sent(message) => self.push_message(true, message),
                ChatEvent::Closed(result) => {
                    self.phase = Phase::Closed;
                    self.invalid = result.is_err();
                    self.status = match result {
                        Ok(()) => "Peer disconnected".into(),
                        Err(error) => format!("Connection failed: {error}"),
                    };
                    self.outgoing = None;
                    self.redraw = true;
                }
            }
        }
    }

    pub fn take_redraw(&mut self) -> bool {
        std::mem::take(&mut self.redraw)
    }

    pub fn close(&mut self) {
        if let Some(session) = self.session.take() {
            session.abort();
        }
        if let Some(lookup) = self.address_lookup.take() {
            lookup.abort();
        }
        self.outgoing = None;
        let (events_tx, events_rx) = mpsc::channel();
        self.events_tx = events_tx;
        self.events_rx = events_rx;
        self.phase = Phase::Setup;
        self.input.clear();
        self.history.clear();
        self.reset_status();
    }

    fn push_message(&mut self, sent: bool, message: String) {
        if self.history.len() == MAX_HISTORY {
            self.history.pop_front();
        }
        self.history.push_back((sent, message));
    }

    pub fn handle_key(&mut self, key: KeyCode) -> Option<ConnectionRequest> {
        if matches!(self.phase, Phase::Chat | Phase::Closed) {
            match key {
                KeyCode::PageUp => {
                    self.scroll_back = self.scroll_back.saturating_add(5);
                    return None;
                }
                KeyCode::PageDown => {
                    self.scroll_back = self.scroll_back.saturating_sub(5);
                    return None;
                }
                _ => {}
            }
        }
        if self.phase == Phase::Waiting {
            return None;
        }
        if self.phase == Phase::Chat {
            match key {
                KeyCode::Char(character)
                    if character.is_ascii()
                        && !character.is_ascii_control()
                        && self.input.len() < MAX_MESSAGE_BYTES - 1 =>
                {
                    self.input.push(character);
                }
                KeyCode::Backspace => {
                    self.input.pop();
                }
                KeyCode::Enter if !self.input.trim().is_empty() => {
                    if let Some(outgoing) = &self.outgoing {
                        match outgoing.try_send(self.input.clone()) {
                            Ok(()) => {
                                self.input.clear();
                                self.scroll_back = 0;
                            }
                            Err(error) => {
                                self.status = format!("Message not sent: {error}");
                            }
                        }
                    }
                }
                _ => {}
            }
            return None;
        }
        if self.phase == Phase::Closed
            && matches!(key, KeyCode::Tab | KeyCode::Left | KeyCode::Right)
        {
            self.phase = Phase::Setup;
        }
        match key {
            KeyCode::Tab | KeyCode::Left | KeyCode::Right => {
                self.mode = if self.mode == Mode::Listen {
                    Mode::Connect
                } else {
                    Mode::Listen
                };
                self.reset_status();
            }
            KeyCode::Enter if self.mode == Mode::Listen => {
                return Some(ConnectionRequest::Listen);
            }
            KeyCode::Char(character)
                if self.mode == Mode::Connect
                    && character.is_ascii()
                    && !character.is_ascii_control()
                    && self.ipv6.len() < 128 =>
            {
                self.ipv6.push(character);
                self.reset_status();
            }
            KeyCode::Backspace if self.mode == Mode::Connect => {
                self.ipv6.pop();
                self.reset_status();
            }
            KeyCode::Enter => match self.ipv6.trim().parse::<Ipv6Addr>() {
                Ok(address) => {
                    match init_connection::build_yggdrasil_address(&address.to_string(), CHAT_PORT)
                    {
                        Ok(target) => {
                            self.status = format!("Peer selected: {target}");
                            self.invalid = false;
                            return Some(ConnectionRequest::Connect(address.to_string()));
                        }
                        Err(error) => {
                            self.status = error.to_string();
                            self.invalid = true;
                        }
                    }
                }
                Err(_) => {
                    self.status = "Invalid IPv6 address".to_string();
                    self.invalid = true;
                }
            },
            _ => {}
        }
        None
    }

    fn reset_status(&mut self) {
        self.status = match self.mode {
            Mode::Listen => format!("Ready to listen on port {CHAT_PORT}"),
            Mode::Connect => "Awaiting peer IPv6".to_string(),
        };
        self.invalid = false;
    }
}

impl Drop for NightfallScreen {
    fn drop(&mut self) {
        if let Some(session) = &self.session {
            session.abort();
        }
        if let Some(lookup) = &self.address_lookup {
            lookup.abort();
        }
    }
}

async fn connect_peer(request: ConnectionRequest, port: u16) -> Result<TcpStream, String> {
    match request {
        ConnectionRequest::Listen => init_connection::handle_inbound_connection(port)
            .await
            .map_err(|error| error.to_string()),
        ConnectionRequest::Connect(ipv6) => {
            let target = init_connection::build_yggdrasil_address(&ipv6, port)
                .map_err(|error| error.to_string())?;
            match tokio::time::timeout(
                Duration::from_secs(10),
                init_connection::handle_outbound_connection(&target),
            )
            .await
            {
                Ok(result) => result.map_err(|error| error.to_string()),
                Err(_) => Err("Connection timed out".into()),
            }
        }
    }
}

async fn exchange_messages(
    stream: TcpStream,
    mut messages: tokio::sync::mpsc::Receiver<String>,
    events: &mpsc::Sender<ChatEvent>,
) -> std::io::Result<()> {
    use std::io::{Error, ErrorKind};

    if events
        .send(ChatEvent::Connected(stream.peer_addr()?.to_string()))
        .is_err()
    {
        return Ok(());
    }
    let (reader, mut writer) = stream.into_split();
    let mut reader = BufReader::new(reader).take((MAX_MESSAGE_BYTES + 1) as u64);
    let mut buffer = Vec::new();
    loop {
        tokio::select! {
            result = reader.read_until(b'\n', &mut buffer) => {
                if result? == 0 && buffer.is_empty() { return Ok(()); }
                if buffer.len() > MAX_MESSAGE_BYTES {
                    return Err(Error::new(ErrorKind::InvalidData, "Peer message exceeds 4096 bytes"));
                }
                if buffer.pop() != Some(b'\n') {
                    return Err(Error::new(ErrorKind::UnexpectedEof, "Incomplete peer message"));
                }
                let message = String::from_utf8(std::mem::take(&mut buffer))
                    .map_err(|error| Error::new(ErrorKind::InvalidData, error))?;
                if message.chars().any(char::is_control) {
                    return Err(Error::new(ErrorKind::InvalidData, "Peer message contains control characters"));
                }
                reader.set_limit((MAX_MESSAGE_BYTES + 1) as u64);
                if events.send(ChatEvent::Received(message)).is_err() { return Ok(()); }
            }
            message = messages.recv() => {
                let Some(message) = message else { return Ok(()); };
                if message.len() >= MAX_MESSAGE_BYTES || message.chars().any(char::is_control) {
                    return Err(Error::new(ErrorKind::InvalidInput, "Invalid outgoing message"));
                }
                let payload = format!("{message}\n");
                tokio::time::timeout(Duration::from_secs(10), writer.write_all(payload.as_bytes()))
                    .await.map_err(|_| Error::new(ErrorKind::TimedOut, "Sending timed out"))??;
                if events.send(ChatEvent::Sent(message)).is_err() { return Ok(()); }
            }
        }
    }
}

fn render_input(frame: &mut Frame, area: Rect, title: &str, input: &str, invalid: bool) {
    let block = Block::default()
        .title(title)
        .borders(Borders::ALL)
        .border_style(Style::default().fg(if invalid { CP_RED } else { CP_CYAN }));
    let inner = block.inner(area);
    let width = inner.width.saturating_sub(1) as usize;
    let visible = &input[input.len().saturating_sub(width)..];
    frame.render_widget(
        Paragraph::new(visible)
            .style(Style::default().fg(CP_WHITE))
            .block(block),
        area,
    );
    if inner.width > 0 && inner.height > 0 {
        frame.set_cursor_position((inner.x + visible.len() as u16, inner.y));
    }
}

pub fn render(frame: &mut Frame, screen: &NightfallScreen) {
    let area = app_frame(frame, frame.area());
    if matches!(screen.phase, Phase::Chat | Phase::Closed) {
        render_chat(frame, area, screen);
        return;
    }
    let columns = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Min(0),
            Constraint::Length(area.width.min(72)),
            Constraint::Min(0),
        ])
        .split(area);
    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Min(0),
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Length(2),
            Constraint::Length(3),
            Constraint::Length(3),
            Constraint::Length(1),
            Constraint::Min(0),
        ])
        .split(columns[1]);

    frame.render_widget(
        Paragraph::new("NIGHTFALL")
            .alignment(Alignment::Center)
            .style(Style::default().fg(CP_YELLOW).add_modifier(Modifier::BOLD)),
        rows[1],
    );

    frame.render_widget(
        Tabs::new(vec!["Listen", "Connect"])
            .select(if screen.mode == Mode::Listen { 0 } else { 1 })
            .style(Style::default().fg(CP_WHITE))
            .highlight_style(Style::default().fg(CP_YELLOW).add_modifier(Modifier::BOLD)),
        rows[2],
    );

    frame.render_widget(
        Paragraph::new(screen.local_address.as_str())
            .style(Style::default().fg(CP_WHITE))
            .wrap(Wrap { trim: true }),
        rows[3],
    );
    if screen.mode == Mode::Connect && screen.phase == Phase::Setup {
        render_input(frame, rows[4], " Peer IPv6 ", &screen.ipv6, screen.invalid);
    } else {
        frame.render_widget(
            Paragraph::new(format!("TCP / IPv6   Port {CHAT_PORT}"))
                .style(Style::default().fg(CP_WHITE)),
            rows[4],
        );
    }

    frame.render_widget(
        Paragraph::new(screen.status.as_str())
            .style(Style::default().fg(if screen.invalid { CP_RED } else { CP_CYAN }))
            .wrap(Wrap { trim: true }),
        rows[5],
    );
    frame.render_widget(
        Paragraph::new(if screen.phase == Phase::Waiting {
            "[ Esc ] Cancel"
        } else {
            "[ Tab ] Mode    [ Enter ] Start    [ Esc ] Back"
        })
        .alignment(Alignment::Center)
        .style(Style::default().fg(CP_RED_DIM)),
        rows[6],
    );
}

fn render_chat(frame: &mut Frame, area: Rect, screen: &NightfallScreen) {
    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1),
            Constraint::Length(3),
            Constraint::Min(0),
            Constraint::Length(3),
            Constraint::Length(1),
        ])
        .split(area);
    frame.render_widget(
        Paragraph::new("NIGHTFALL")
            .style(Style::default().fg(CP_YELLOW).add_modifier(Modifier::BOLD)),
        rows[0],
    );
    frame.render_widget(
        Paragraph::new(screen.status.as_str())
            .style(Style::default().fg(if screen.invalid { CP_RED } else { CP_CYAN }))
            .wrap(Wrap { trim: true }),
        rows[1],
    );
    let lines: Vec<Line> = screen
        .history
        .iter()
        .map(|(sent, message)| {
            Line::from(vec![
                Span::styled(
                    if *sent { "You: " } else { "Peer: " },
                    Style::default().fg(if *sent { CP_YELLOW } else { CP_CYAN }),
                ),
                Span::styled(message.as_str(), Style::default().fg(CP_WHITE)),
            ])
        })
        .collect();
    let transcript = Paragraph::new(lines).wrap(Wrap { trim: false });
    let bottom = transcript
        .line_count(rows[2].width)
        .saturating_sub(rows[2].height as usize)
        .min(u16::MAX as usize) as u16;
    frame.render_widget(
        transcript.scroll((bottom.saturating_sub(screen.scroll_back), 0)),
        rows[2],
    );
    if screen.phase == Phase::Chat {
        render_input(frame, rows[3], " Message ", &screen.input, false);
    }
    frame.render_widget(
        Paragraph::new(if screen.phase == Phase::Chat {
            "[ Enter ] Send    [ PgUp / PgDn ] History    [ Esc ] Disconnect"
        } else {
            "[ Enter ] Retry    [ Esc ] Back"
        })
        .style(Style::default().fg(CP_RED_DIM)),
        rows[4],
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::{backend::TestBackend, Terminal};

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
        screen.events_tx.send(ChatEvent::Connected("[::1]:62600".into())).unwrap();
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
}
