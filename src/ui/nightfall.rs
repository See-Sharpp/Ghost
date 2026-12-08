use std::{collections::VecDeque, net::Ipv6Addr, sync::mpsc};

use crossterm::event::KeyCode;
use tokio::{runtime::Runtime, task::JoinHandle};

use crate::connectivity::hybrid_connection::init_connection;

#[path = "nightfall-modules/connection.rs"]
mod connection;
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

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Listen,
    Connect,
}

#[derive(Debug, PartialEq, Eq)]
pub enum ConnectionRequest {
    Listen,
    /// Connect straight to an IPv6 address.
    Connect(String),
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
    LocalAddress(Result<String, String>),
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
    ipv6: String,
    status: String,
    invalid: bool,
    local_address: String,
    input: String,
    input_cursor: usize,
    history: VecDeque<(bool, String)>,
    scroll_back: u16,
    events_tx: mpsc::Sender<ChatEvent>,
    events_rx: mpsc::Receiver<ChatEvent>,
    outgoing: Option<tokio::sync::mpsc::Sender<String>>,
    session: Option<JoinHandle<()>>,
    address_lookup: Option<JoinHandle<()>>,
    redraw: bool,
    peer_code: Option<String>,
    transport: String,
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
            input_cursor: 0,
            history: VecDeque::new(),
            scroll_back: 0,
            events_tx,
            events_rx,
            outgoing: None,
            session: None,
            address_lookup: None,
            redraw: false,
            peer_code: None,
            transport: "Yggdrasil".into(),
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
            ConnectionRequest::ConnectCode(words) => {
                format!("Looking up {} on the DHT...", words.join(" "))
            }
        };
        self.peer_code = None;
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
        while let Ok(event) = self.events_rx.try_recv() {
            match event {
                ChatEvent::TransportChanged(transport) => {
                    self.transport = transport;
                    self.redraw = true;
                }
                ChatEvent::LocalAddress(result) => {
                    self.local_address = match result {
                        Ok(address) => format!("Local IPv6: {address}"),
                        Err(error) => format!("Local IPv6 unavailable: {error}"),
                    };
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
        self.stop_tasks();
        self.outgoing = None;
        (self.events_tx, self.events_rx) = mpsc::channel();
        self.phase = Phase::Setup;
        self.input.clear();
        self.input_cursor = 0;
        self.history.clear();
        self.peer_code = None;
        self.reset_status();
    }

    fn stop_tasks(&mut self) {
        for task in [self.session.take(), self.address_lookup.take()]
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
            _ if self.mode == Mode::Connect
                && edit_input(&mut self.ipv6, key, PEER_INPUT_LIMIT) =>
            {
                self.reset_status();
            }
            KeyCode::Enter => {
                // Accept either a raw IPv6 address or a 5-word code.
                if let Ok(address) = self.ipv6.trim().parse::<Ipv6Addr>() {
                    self.status = format!("Peer selected: [{address}]:{CHAT_PORT}");
                    self.invalid = false;
                    return Some(ConnectionRequest::Connect(address.to_string()));
                }
                if let Some(words) = crate::identity::code::parse_code(&self.ipv6) {
                    self.status = format!("Code selected: {}", words.join(" "));
                    self.invalid = false;
                    return Some(ConnectionRequest::ConnectCode(words));
                }
                self.status = "Not a 5-word code or an IPv6 address".to_string();
                self.invalid = true;
            }
            _ => {}
        }
        None
    }

    fn reset_status(&mut self) {
        self.status = match self.mode {
            Mode::Listen => format!("Ready to listen on port {CHAT_PORT}"),
            Mode::Connect => "Type their 5-word code (or an IPv6 address)".to_string(),
        };
        self.invalid = false;
    }
}

impl Drop for NightfallScreen {
    fn drop(&mut self) {
        self.stop_tasks();
    }
}

fn edit_input(input: &mut String, key: KeyCode, limit: usize) -> bool {
    match key {
        KeyCode::Char(character)
            if character.is_ascii() && !character.is_ascii_control() && input.len() < limit =>
        {
            input.push(character);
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
