use std::{
    collections::VecDeque,
    net::{Ipv6Addr, SocketAddrV6},
    sync::{
        atomic::{AtomicUsize, Ordering},
        mpsc,
    },
};

use crossterm::event::KeyCode;
use tokio::{runtime::Runtime, task::JoinHandle};

use crate::{
    identity::code,
    peers::store_peers::{self, StoredPeer},
};

#[cfg(test)]
use crate::connectivity::hybrid_connection::init_connection;

#[path = "nightfall-modules/connection.rs"]
mod connection;
#[path = "nightfall-modules/recent.rs"]
mod recent;
#[path = "nightfall-modules/view.rs"]
mod view;
use connection::run_session;
#[cfg(test)]
use connection::{connect_peer, exchange_messages};
pub use view::render;

pub const CHAT_PORT: u16 = 62600;
pub const MAX_MESSAGE_BYTES: usize = 4096;
pub const MAX_HISTORY: usize = 100;
const OUTGOING_QUEUE_CAPACITY: usize = 32;
const PEER_INPUT_LIMIT: usize = 128;
const HISTORY_SCROLL_STEP: u16 = 5;
const CONNECT_HINT: &str = "Enter an alias or 5-word code";
const SHOWN_RECENT: usize = 3;
const TIPS: [&str; 5] = [
    "Share your code, not your IP.",
    "Word order matters.",
    "Both peers need Yggdrasil.",
    "Verify their code before connecting.",
    "Keep Nightfall open while listening.",
];
static NEXT_TIP: AtomicUsize = AtomicUsize::new(0);

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Listen,
    Connect,
}

#[derive(Debug, PartialEq, Eq)]
pub enum ConnectionRequest {
    Listen,
    /// Connect straight to an IPv6 address.
    #[allow(dead_code)]
    Connect(String),
    /// Reconnect to a saved address and verify its owner's code.
    ConnectSaved {
        ipv6: Ipv6Addr,
        words: Vec<String>,
    },
    /// Look up a 5-word code on the DHT, then connect to its owner.
    ConnectCode(Vec<String>),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Setup,
    Waiting,
    Chat,
    Closed,
}

pub enum ChatEvent {
    TransportChanged(String),
    MyCode(Result<Vec<String>, String>),
    /// The handshake proved who is on the other side; this is their 5-word code.
    PeerIdentified(String),
    Connected(String),
    Received(String),
    Sent(String),
    Closed(Result<(), String>),
}

pub struct NightfallScreen {
    mode: Mode,
    phase: Phase,
    peer_input: String,
    my_code: String,
    recent: Vec<String>,
    recent_selected: Option<usize>,
    tip: usize,
    status: String,
    invalid: bool,
    input: String,
    input_cursor: usize,
    history: VecDeque<(bool, String)>,
    scroll_back: u16,
    events_tx: mpsc::Sender<ChatEvent>,
    events_rx: mpsc::Receiver<ChatEvent>,
    outgoing: Option<tokio::sync::mpsc::Sender<String>>,
    session: Option<JoinHandle<()>>,
    code_lookup: Option<JoinHandle<()>>,
    redraw: bool,
    peer_code: Option<String>,
    store_error: Option<String>,
    transport: String,
}
impl NightfallScreen {
    pub fn new() -> Self {
        let (events_tx, events_rx) = mpsc::channel();
        Self {
            mode: Mode::Connect,
            phase: Phase::Setup,
            peer_input: String::new(),
            my_code: "Generating your code...".into(),
            recent: Vec::new(),
            recent_selected: None,
            tip: 0,
            status: CONNECT_HINT.into(),
            invalid: false,
            input: String::new(),
            input_cursor: 0,
            history: VecDeque::new(),
            scroll_back: 0,
            events_tx,
            events_rx,
            outgoing: None,
            session: None,
            code_lookup: None,
            redraw: false,
            peer_code: None,
            store_error: None,
            transport: "Yggdrasil".into(),
        }
    }

    pub fn open(&mut self, runtime: &Runtime) {
        self.mode = Mode::Connect;
        self.peer_input.clear();
        self.recent = recent::load();
        self.recent_selected = None;
        self.tip = NEXT_TIP.fetch_add(1, Ordering::Relaxed) % TIPS.len();
        self.reset_status();
        let code_events = self.events_tx.clone();
        self.code_lookup = Some(runtime.spawn_blocking(move || {
            let result = crate::identity::code::my_words().map_err(|error| error.to_string());
            let _ = code_events.send(ChatEvent::MyCode(result));
        }));
    }

    pub fn start(&mut self, request: ConnectionRequest, runtime: &Runtime) {
        if !matches!(self.phase, Phase::Setup | Phase::Closed) {
            return;
        }
        self.status = match &request {
            ConnectionRequest::Listen => "Listening for a peer...".to_string(),
            ConnectionRequest::Connect(ipv6) => format!("Connecting to [{ipv6}]:{CHAT_PORT}..."),
            ConnectionRequest::ConnectSaved { words, .. } => {
                format!("Connecting to {}...", words.join(" ").to_uppercase())
            }
            ConnectionRequest::ConnectCode(words) => {
                format!("Looking up {} on the DHT...", words.join(" "))
            }
        };
        self.peer_code = None;
        self.store_error = None;
        self.transport = "Yggdrasil".into();
        self.phase = Phase::Waiting;
        self.invalid = false;
        self.history.clear();
        self.input.clear();
        self.input_cursor = 0;
        self.scroll_back = 0;
        self.redraw = true;
        let (outgoing, messages) = tokio::sync::mpsc::channel(OUTGOING_QUEUE_CAPACITY);
        self.outgoing = Some(outgoing);
        let events = self.events_tx.clone();
        self.session = Some(runtime.spawn(async move {
            let result = run_session(request, CHAT_PORT, messages, &events).await;
            let _ = events.send(ChatEvent::Closed(result));
        }));
    }

    pub fn poll(&mut self) {
        if self.poll_with_store(store_peers::add_peer) {
            recent::save(&self.recent);
        }
    }

    fn poll_with_store(
        &mut self,
        mut save_peer: impl FnMut(Vec<String>, Option<String>, Ipv6Addr) -> anyhow::Result<()>,
    ) -> bool {
        let mut recent_changed = false;
        while let Ok(event) = self.events_rx.try_recv() {
            match event {
                ChatEvent::TransportChanged(transport) => {
                    self.transport = transport;
                    self.redraw = true;
                }
                ChatEvent::MyCode(result) => {
                    self.my_code = match result {
                        Ok(words) => words.join(" ").to_uppercase(),
                        Err(error) => format!("Code unavailable: {error}"),
                    };
                    self.redraw = true;
                }
                ChatEvent::PeerIdentified(code) => {
                    self.peer_code = Some(code);
                }
                ChatEvent::Connected(peer) => {
                    self.phase = Phase::Chat;
                    self.status = match &self.peer_code {
                        Some(code) => format!("Connected to {code}"),
                        None => format!("Connected to {peer}"),
                    };
                    if let Some(code) = &self.peer_code {
                        match code::parse_code(code) {
                            Some(words) => {
                                self.store_error = peer
                                    .parse::<SocketAddrV6>()
                                    .map_err(anyhow::Error::from)
                                    .and_then(|address| save_peer(words, None, *address.ip()))
                                    .err()
                                    .map(|error| format!("Peer not saved: {error:#}"));
                                recent::push_front(&mut self.recent, code);
                                recent_changed = true;
                            }
                            None => self.store_error = Some("Peer code is invalid".into()),
                        }
                    }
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
        recent_changed
    }

    pub fn take_redraw(&mut self) -> bool {
        std::mem::take(&mut self.redraw)
    }

    pub fn close(&mut self) {
        self.stop_tasks();
        self.outgoing = None;
        (self.events_tx, self.events_rx) = mpsc::channel();
        self.phase = Phase::Setup;
        self.input.clear();
        self.input_cursor = 0;
        self.history.clear();
        self.peer_code = None;
        self.store_error = None;
        self.reset_status();
    }

    fn stop_tasks(&mut self) {
        for task in [self.session.take(), self.code_lookup.take()]
            .into_iter()
            .flatten()
        {
            task.abort();
        }
    }

    fn push_message(&mut self, sent: bool, message: String) {
        if self.history.len() == MAX_HISTORY {
            self.history.pop_front();
        }
        self.history.push_back((sent, message));
    }

    pub fn handle_key(&mut self, key: KeyCode) -> Option<ConnectionRequest> {
        self.handle_key_with_lookup(key, |input| {
            if let Some(peer) = store_peers::load_peer(input.clone())? {
                return Ok(Some(peer));
            }
            match code::parse_code(&input) {
                Some(words) => store_peers::load_peer_by_words(&words),
                None => Ok(None),
            }
        })
    }

    fn handle_key_with_lookup(
        &mut self,
        key: KeyCode,
        lookup: impl FnOnce(String) -> anyhow::Result<Option<StoredPeer>>,
    ) -> Option<ConnectionRequest> {
        if matches!(self.phase, Phase::Chat | Phase::Closed) {
            match key {
                KeyCode::PageUp => {
                    self.scroll_back = self.scroll_back.saturating_add(HISTORY_SCROLL_STEP);
                    return None;
                }
                KeyCode::PageDown => {
                    self.scroll_back = self.scroll_back.saturating_sub(HISTORY_SCROLL_STEP);
                    return None;
                }
                _ => {}
            }
        }
        if self.phase == Phase::Waiting {
            return None;
        }
        if self.phase == Phase::Chat {
            edit_message_input(
                &mut self.input,
                &mut self.input_cursor,
                key,
                MAX_MESSAGE_BYTES - 1,
            );
            match key {
                KeyCode::Enter if !self.input.trim().is_empty() => {
                    if let Some(outgoing) = &self.outgoing {
                        match outgoing.try_send(self.input.clone()) {
                            Ok(()) => {
                                self.input.clear();
                                self.input_cursor = 0;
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
        match key {
            KeyCode::Tab | KeyCode::Left | KeyCode::Right => {
                self.phase = Phase::Setup;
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
            KeyCode::Up | KeyCode::Down if self.mode == Mode::Connect => {
                self.select_recent(key == KeyCode::Down);
            }
            _ if self.mode == Mode::Connect && edit_code_input(&mut self.peer_input, key) => {
                self.recent_selected = None;
                self.reset_status();
            }
            KeyCode::Enter => {
                let input = self.peer_input.trim();
                if input.is_empty() {
                    self.status = CONNECT_HINT.into();
                    self.invalid = true;
                    return None;
                }
                let typed_code = code::parse_code(input);
                let words = match lookup(input.to_lowercase()) {
                    Ok(Some(peer)) => match code::parse_code(&peer.words.join(" ")) {
                        Some(words) => {
                            if let Some(ipv6) = peer.ipv6 {
                                self.status =
                                    format!("Code selected: {}", words.join(" ").to_uppercase());
                                self.invalid = false;
                                return Some(ConnectionRequest::ConnectSaved { ipv6, words });
                            }
                            Some(words)
                        }
                        None => {
                            self.status = "Saved peer code is invalid".into();
                            self.invalid = true;
                            return None;
                        }
                    },
                    Ok(None) => typed_code,
                    Err(error) if typed_code.is_none() => {
                        self.status = format!("Could not load peers: {error:#}");
                        self.invalid = true;
                        return None;
                    }
                    Err(_) => typed_code,
                };
                if let Some(words) = words {
                    self.status = format!("Code selected: {}", words.join(" ").to_uppercase());
                    self.invalid = false;
                    return Some(ConnectionRequest::ConnectCode(words));
                }
                self.status = "Alias not found; enter 5 words".to_string();
                self.invalid = true;
            }
            _ => {}
        }
        None
    }

    fn select_recent(&mut self, forward: bool) {
        let shown = self.recent.len().min(SHOWN_RECENT);
        if shown == 0 {
            return;
        }
        let next = match (self.recent_selected, forward) {
            (None, true) => 0,
            (None, false) => shown - 1,
            (Some(index), true) => (index + 1) % shown,
            (Some(index), false) => (index + shown - 1) % shown,
        };
        self.recent_selected = Some(next);
        self.peer_input = self.recent[next].to_uppercase();
        self.reset_status();
    }

    fn reset_status(&mut self) {
        self.status = match self.mode {
            Mode::Listen => "Ready to listen".to_string(),
            Mode::Connect => CONNECT_HINT.to_string(),
        };
        self.invalid = false;
    }
}

impl Drop for NightfallScreen {
    fn drop(&mut self) {
        self.stop_tasks();
    }
}

fn edit_code_input(input: &mut String, key: KeyCode) -> bool {
    match key {
        KeyCode::Char(character)
            if character.is_ascii()
                && !character.is_ascii_control()
                && input.len() < PEER_INPUT_LIMIT =>
        {
            input.push(character.to_ascii_uppercase());
        }
        KeyCode::Backspace => {
            input.pop();
        }
        _ => return false,
    }
    true
}

fn edit_message_input(input: &mut String, cursor: &mut usize, key: KeyCode, limit: usize) -> bool {
    match key {
        KeyCode::Left if *cursor > 0 => *cursor -= 1,
        KeyCode::Right if *cursor < input.len() => *cursor += 1,
        KeyCode::Home => *cursor = 0,
        KeyCode::End => *cursor = input.len(),
        KeyCode::Char(character)
            if character.is_ascii() && !character.is_ascii_control() && input.len() < limit =>
        {
            input.insert(*cursor, character);
            *cursor += 1;
        }
        KeyCode::Backspace if *cursor > 0 => {
            *cursor -= 1;
            input.remove(*cursor);
        }
        KeyCode::Delete if *cursor < input.len() => {
            input.remove(*cursor);
        }
        _ => return false,
    }
    true
}

#[path = "nightfall-modules/tests.rs"]
#[cfg(test)]
mod tests;
