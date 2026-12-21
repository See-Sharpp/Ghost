use std::{sync::mpsc, time::Duration};

use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
};

use crate::encryption::crypto::{decrypt_message, encrypt_message};
use crate::ui::nightfall::ChatEvent;

use super::{
    direct,
    protocol::{Message, MAX_ENCODED_MESSAGE},
};

pub(crate) async fn exchange_messages(
    stream: TcpStream,
    symmetric_key: [u8; 32],
    messages: tokio::sync::mpsc::Receiver<String>,
    events: &mpsc::Sender<ChatEvent>,
) -> std::io::Result<()> {
    exchange_with_stun(
        stream,
        symmetric_key,
        messages,
        events,
        direct::DEFAULT_STUN_SERVER,
    )
    .await
}

async fn exchange_with_stun(
    stream: TcpStream,
    symmetric_key: [u8; 32],
    messages: tokio::sync::mpsc::Receiver<String>,
    events: &mpsc::Sender<ChatEvent>,
    stun_server: &str,
) -> std::io::Result<()> {
    let (candidate_tx, candidate_rx) = tokio::sync::mpsc::channel(1);
    let (peer_candidate_tx, _peer_candidate_rx) = tokio::sync::watch::channel(None);
    let chat = exchange_yggdrasil_messages(
        stream,
        symmetric_key,
        messages,
        events,
        candidate_rx,
        peer_candidate_tx,
    );
    let discovery = direct::discovery_endpoint(stun_server);
    tokio::pin!(chat, discovery);

    // Retain the socket and endpoint until chat ends; failed discovery is nonfatal.
    let _direct_candidate = tokio::select! {
        result = &mut chat => return result,
        candidate = &mut discovery => candidate,
    };
    if let Ok((_, endpoint)) = &_direct_candidate {
        let _ = candidate_tx.send(*endpoint).await;
    }
    chat.await
}

async fn exchange_yggdrasil_messages(
    stream: TcpStream,
    symmetric_key: [u8; 32],
    mut messages: tokio::sync::mpsc::Receiver<String>,
    events: &mpsc::Sender<ChatEvent>,
    mut candidates: tokio::sync::mpsc::Receiver<std::net::SocketAddrV4>,
    peer_candidate: tokio::sync::watch::Sender<Option<std::net::SocketAddrV4>>,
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
            if !(18..=MAX_ENCODED_MESSAGE + 16).contains(&length) {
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
            match Message::decode(&plaintext)? {
                Message::Chat(message) => {
                    if events.send(ChatEvent::Received(message)).is_err() {
                        return Ok(());
                    }
                }
                Message::Candidates(endpoint) => {
                    peer_candidate.send_replace(Some(endpoint));
                }
                _ => {
                    return Err(Error::new(
                        ErrorKind::InvalidData,
                        "Unexpected session message",
                    ))
                }
            }
        }
    };
    let send = async {
        let mut candidates_open = true;
        loop {
            let message = tokio::select! {
                text = messages.recv() => {
                    let Some(text) = text else { return Ok(()); };
                    Message::Chat(text)
                }
                endpoint = candidates.recv(), if candidates_open => {
                    match endpoint {
                        Some(endpoint) => Message::Candidates(endpoint),
                        None => {
                            candidates_open = false;
                            continue;
                        }
                    }
                }
            };
            let encoded = message
                .encode()
                .map_err(|error| Error::new(ErrorKind::InvalidInput, error))?;
            let (ciphertext, nonce) = encrypt_message(&symmetric_key, &encoded)
                .map_err(|_| Error::new(ErrorKind::InvalidData, "Message encryption failed"))?;
            // Binary frames: ciphertext length, nonce, then ciphertext (including its tag).
            let mut frame = Vec::with_capacity(4 + nonce.len() + ciphertext.len());
            frame.extend_from_slice(&(ciphertext.len() as u32).to_be_bytes());
            frame.extend_from_slice(&nonce);
            frame.extend_from_slice(&ciphertext);
            tokio::time::timeout(Duration::from_secs(10), writer.write_all(&frame))
                .await
                .map_err(|_| Error::new(ErrorKind::TimedOut, "Sending timed out"))??;
            if let Message::Chat(text) = message {
                if events.send(ChatEvent::Sent(text)).is_err() {
                    return Ok(());
                }
            }
        }
    };
    // Keep partial reads alive while outgoing messages are processed.
    tokio::select! {
        result = receive => result,
        result = send => result,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use stun::{
        message::{Message as StunMessage, Setter, BINDING_SUCCESS},
        xoraddr::XorMappedAddress,
    };
    use tokio::{
        net::{TcpListener, UdpSocket},
        time::timeout,
    };

    async fn read_message(peer: &mut TcpStream) -> Message {
        let length = peer.read_u32().await.unwrap() as usize;
        let mut nonce = [0; 12];
        let mut ciphertext = vec![0; length];
        peer.read_exact(&mut nonce).await.unwrap();
        peer.read_exact(&mut ciphertext).await.unwrap();
        Message::decode(&decrypt_message(&[7; 32], &ciphertext, nonce).unwrap()).unwrap()
    }

    #[tokio::test]
    async fn stores_peer_candidate_without_displaying_control_messages() {
        timeout(Duration::from_secs(5), async {
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let (accepted, connected) = tokio::join!(
                listener.accept(),
                TcpStream::connect(listener.local_addr().unwrap())
            );
            let stream = accepted.unwrap().0;
            let mut peer = connected.unwrap();
            let (_outgoing, messages) = tokio::sync::mpsc::channel(8);
            let (_candidate_tx, candidate_rx) = tokio::sync::mpsc::channel(1);
            let (peer_candidate_tx, mut peer_candidate_rx) = tokio::sync::watch::channel(None);
            let (events_tx, events_rx) = mpsc::channel();
            let session = tokio::spawn(async move {
                exchange_yggdrasil_messages(
                    stream,
                    [7; 32],
                    messages,
                    &events_tx,
                    candidate_rx,
                    peer_candidate_tx,
                )
                .await
            });
            let endpoint = "203.0.113.20:45000".parse().unwrap();
            for message in [Message::Candidates(endpoint), Message::Chat("hello".into())] {
                let (ciphertext, nonce) =
                    encrypt_message(&[7; 32], &message.encode().unwrap()).unwrap();
                peer.write_u32(ciphertext.len() as u32).await.unwrap();
                peer.write_all(&nonce).await.unwrap();
                peer.write_all(&ciphertext).await.unwrap();
            }
            peer_candidate_rx.changed().await.unwrap();
            assert_eq!(*peer_candidate_rx.borrow(), Some(endpoint));
            peer.shutdown().await.unwrap();
            session.await.unwrap().unwrap();
            let mut received = Vec::new();
            for event in events_rx.try_iter() {
                match event {
                    ChatEvent::Received(text) => received.push(text),
                    ChatEvent::Connected(_) => {}
                    _ => panic!("unexpected chat event for a control message"),
                }
            }
            assert_eq!(received, ["hello"]);
        })
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn discovery_runs_alongside_chat_and_keeps_socket_open() {
        timeout(Duration::from_secs(5), async {
            let stun = UdpSocket::bind("127.0.0.1:0").await.unwrap();
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let (accepted, connected) = tokio::join!(
                listener.accept(),
                TcpStream::connect(listener.local_addr().unwrap())
            );
            let stream = accepted.unwrap().0;
            let mut peer = connected.unwrap();
            let (outgoing, messages) = tokio::sync::mpsc::channel(8);
            let (events_tx, _events_rx) = mpsc::channel();
            let server = stun.local_addr().unwrap().to_string();
            let session = tokio::spawn(async move {
                exchange_with_stun(stream, [7; 32], messages, &events_tx, &server).await
            });

            let mut buffer = [0; 2048];
            let (length, source) = stun.recv_from(&mut buffer).await.unwrap();
            let mut request = StunMessage::new();
            request.unmarshal_binary(&buffer[..length]).unwrap();
            let mut response = StunMessage::new();
            response.set_type(BINDING_SUCCESS);
            response.transaction_id = request.transaction_id;
            response.write_header();
            XorMappedAddress {
                ip: source.ip(),
                port: source.port(),
            }
            .add_to(&mut response)
            .unwrap();
            stun.send_to(&response.raw, source).await.unwrap();

            outgoing.send("still chatting".into()).await.unwrap();
            let mut received_chat = false;
            let mut received_candidate = false;
            for _ in 0..2 {
                match read_message(&mut peer).await {
                    Message::Chat(text) => {
                        assert_eq!(text, "still chatting");
                        received_chat = true;
                    }
                    Message::Candidates(endpoint) => {
                        assert_eq!(std::net::SocketAddr::V4(endpoint), source);
                        received_candidate = true;
                    }
                    _ => panic!("unexpected message"),
                }
            }
            assert!(received_chat && received_candidate);
            assert!(UdpSocket::bind(("0.0.0.0", source.port())).await.is_err());

            drop(outgoing);
            session.await.unwrap().unwrap();
            assert!(UdpSocket::bind(source).await.is_ok());
        })
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn pending_discovery_does_not_block_chat_and_is_cancelled_on_exit() {
        timeout(Duration::from_secs(5), async {
            let stun = UdpSocket::bind("127.0.0.1:0").await.unwrap();
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let (accepted, connected) = tokio::join!(
                listener.accept(),
                TcpStream::connect(listener.local_addr().unwrap())
            );
            let stream = accepted.unwrap().0;
            let mut peer = connected.unwrap();
            let (outgoing, messages) = tokio::sync::mpsc::channel(8);
            let (events_tx, _events_rx) = mpsc::channel();
            let server = stun.local_addr().unwrap().to_string();
            let session = tokio::spawn(async move {
                exchange_with_stun(stream, [7; 32], messages, &events_tx, &server).await
            });
            let mut buffer = [0; 2048];
            let (_, source) = stun.recv_from(&mut buffer).await.unwrap();
            // The server deliberately never responds.
            outgoing
                .send("discovery is still pending".into())
                .await
                .unwrap();
            assert_eq!(
                read_message(&mut peer).await,
                Message::Chat("discovery is still pending".into())
            );
            assert!(UdpSocket::bind(("0.0.0.0", source.port())).await.is_err());
            drop(outgoing);
            timeout(Duration::from_millis(500), session)
                .await
                .unwrap()
                .unwrap()
                .unwrap();
            assert!(UdpSocket::bind(source).await.is_ok());
        })
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn discovery_failure_does_not_close_chat() {
        timeout(Duration::from_secs(5), async {
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let (accepted, connected) = tokio::join!(
                listener.accept(),
                TcpStream::connect(listener.local_addr().unwrap())
            );
            let stream = accepted.unwrap().0;
            let mut peer = connected.unwrap();
            let (outgoing, messages) = tokio::sync::mpsc::channel(8);
            let (events_tx, _events_rx) = mpsc::channel();
            let session = tokio::spawn(async move {
                exchange_with_stun(stream, [7; 32], messages, &events_tx, "missing-port").await
            });
            outgoing.send("fallback works".into()).await.unwrap();
            assert_eq!(
                read_message(&mut peer).await,
                Message::Chat("fallback works".into())
            );
            drop(outgoing);
            session.await.unwrap().unwrap();
        })
        .await
        .unwrap();
    }
}
