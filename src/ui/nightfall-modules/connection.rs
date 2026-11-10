use std::{sync::mpsc, time::Duration};

use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
};

use crate::connectivity::hybrid_connection::init_connection;
use crate::encryption::crypto::{decrypt_message, encrypt_message};

use crate::ui::nightfall::{ChatEvent, ConnectionRequest, MAX_MESSAGE_BYTES};

pub(super) async fn connect_peer(
    request: ConnectionRequest,
    port: u16,
) -> Result<(TcpStream, [u8; 32]), String> {
    let is_initiator = matches!(&request, ConnectionRequest::Connect(_));
    let mut stream = match request {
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
    }?;
    let key = tokio::time::timeout(
        Duration::from_secs(10),
        init_connection::perform_handshake(&mut stream, is_initiator),
    )
    .await
    .map_err(|_| "Encryption handshake timed out".to_string())?
    .map_err(|error| error.to_string())?;
    Ok((stream, key))
}

pub(super) async fn exchange_messages(
    stream: TcpStream,
    symmetric_key: [u8; 32],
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
    let (mut reader, mut writer) = stream.into_split();
    let receive = async {
        loop {
            let mut length = [0u8; 4];
            if reader.read(&mut length[..1]).await? == 0 {
                return Ok(());
            }
            reader.read_exact(&mut length[1..]).await?;
            let length = u32::from_be_bytes(length) as usize;
            if !(16..MAX_MESSAGE_BYTES + 16).contains(&length) {
                return Err(Error::new(
                    ErrorKind::InvalidData,
                    "Invalid encrypted message length",
                ));
            }
            let mut nonce = [0u8; 12];
            let mut ciphertext = vec![0u8; length];
            reader.read_exact(&mut nonce).await?;
            reader.read_exact(&mut ciphertext).await?;
            let plaintext = decrypt_message(&symmetric_key, &ciphertext, nonce)
                .map_err(|_| Error::new(ErrorKind::InvalidData, "Message authentication failed"))?;
            let message = String::from_utf8(plaintext)
                .map_err(|error| Error::new(ErrorKind::InvalidData, error))?;
            if message.chars().any(char::is_control) {
                return Err(Error::new(
                    ErrorKind::InvalidData,
                    "Peer message contains control characters",
                ));
            }
            if events.send(ChatEvent::Received(message)).is_err() {
                return Ok(());
            }
        }
    };
    let send = async {
        while let Some(message) = messages.recv().await {
            if message.len() >= MAX_MESSAGE_BYTES || message.chars().any(char::is_control) {
                return Err(Error::new(
                    ErrorKind::InvalidInput,
                    "Invalid outgoing message",
                ));
            }
            let (ciphertext, nonce) = encrypt_message(&symmetric_key, message.as_bytes())
                .map_err(|_| Error::new(ErrorKind::InvalidData, "Message encryption failed"))?;
            // Binary frames: ciphertext length, nonce, then ciphertext (including its tag).
            let mut frame = Vec::with_capacity(4 + nonce.len() + ciphertext.len());
            frame.extend_from_slice(&(ciphertext.len() as u32).to_be_bytes());
            frame.extend_from_slice(&nonce);
            frame.extend_from_slice(&ciphertext);
            tokio::time::timeout(Duration::from_secs(10), writer.write_all(&frame))
                .await
                .map_err(|_| Error::new(ErrorKind::TimedOut, "Sending timed out"))??;
            if events.send(ChatEvent::Sent(message)).is_err() {
                return Ok(());
            }
        }
        Ok(())
    };
    // Keep partial reads alive while outgoing messages are processed.
    tokio::select! {
        result = receive => result,
        result = send => result,
    }
}
