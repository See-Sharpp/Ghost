use std::{sync::mpsc, time::Duration};

use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::TcpStream,
};

use crate::connectivity::hybrid_connection::init_connection;
use crate::identity::{code, discovery, handshake, keys};

use crate::ui::nightfall::{ChatEvent, ConnectionRequest, MAX_MESSAGE_BYTES};

pub(super) async fn connect_peer(
    request: ConnectionRequest,
    port: u16,
) -> Result<TcpStream, String> {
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
        ConnectionRequest::ConnectCode(words) => connect_by_code(words, port)
            .await
            .map(|(stream, _identity)| stream),
    }
}

/// 5 words -> DHT lookup (note 1, then note 2) -> connect to the owner's address.
/// Also returns the owner's identity key, so the handshake can confirm we reached the right person.
async fn connect_by_code(words: Vec<String>, port: u16) -> Result<(TcpStream, [u8; 32]), String> {
    let found = tokio::task::spawn_blocking(move || discovery::lookup_code(&words))
        .await
        .map_err(|error| error.to_string())?
        .map_err(|error| error.to_string())?;
    let target = init_connection::build_yggdrasil_address(&found.address.to_string(), port)
        .map_err(|error| error.to_string())?;
    match tokio::time::timeout(
        Duration::from_secs(10),
        init_connection::handle_outbound_connection(&target),
    )
    .await
    {
        Ok(result) => result
            .map(|stream| (stream, found.identity_public))
            .map_err(|error| error.to_string()),
        Err(_) => Err("Found them, but connecting timed out (are they in Listen mode?)".into()),
    }
}

/// One whole session: connect, prove identities (handshake), then chat.
pub(super) async fn run_session(
    request: ConnectionRequest,
    port: u16,
    messages: tokio::sync::mpsc::Receiver<String>,
    events: &mpsc::Sender<ChatEvent>,
) -> Result<(), String> {
    let (mut stream, expected_identity) = match request {
        ConnectionRequest::ConnectCode(words) => {
            let (stream, identity) = connect_by_code(words, port).await?;
            (stream, Some(identity))
        }
        other => (connect_peer(other, port).await?, None),
    };

    let me = keys::current().map_err(|error| error.to_string())?;
    let peer = tokio::time::timeout(
        Duration::from_secs(15),
        handshake::exchange(&mut stream, &me),
    )
    .await
    .map_err(|_| "The other side didn't answer the Ghost handshake".to_string())??;

    // If we looked up a code, whoever answered must be that code's owner.
    if let Some(expected) = expected_identity {
        if peer.identity_public != expected {
            return Err("Whoever answered is not the owner of that code".into());
        }
    }

    // Show their 5 words (the slow scramble runs off the async threads).
    let code_public = peer.code_public;
    let peer_words = tokio::task::spawn_blocking(move || code::code_words(&code_public))
        .await
        .map_err(|error| error.to_string())?
        .map_err(|error| error.to_string())?;
    let _ = events.send(ChatEvent::PeerIdentified(peer_words.join(" ")));

    exchange_messages(stream, messages, events)
        .await
        .map_err(|error| error.to_string())
}

pub(super) async fn exchange_messages(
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
