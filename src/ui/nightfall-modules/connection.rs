use std::{sync::mpsc, time::Duration};

use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::TcpStream,
};

use crate::connectivity::hybrid_connection::init_connection;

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
    }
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
