use std::{
    io::{Error, ErrorKind, Result},
    net::{Ipv4Addr, SocketAddrV4},
};

use crate::ui::nightfall::MAX_MESSAGE_BYTES;

const VERSION: u8 = 1;
const CHAT: u8 = 1;
const CANDIDATES: u8 = 2;
const DIRECT_OFFER: u8 = 3;
const DATA: u8 = 4;
const ACK: u8 = 5;
const READY: u8 = 6;
const ACTIVATE: u8 = 7;
const FALLBACK: u8 = 8;
const RETRY: u8 = 9;
const PING: u8 = 10;
const PONG: u8 = 11;
pub(crate) const MAX_DIRECT_RETRIES: u8 = 3;
pub(crate) const MAX_ENCODED_MESSAGE: usize = MAX_MESSAGE_BYTES + 9;
pub(crate) const MAX_CERTIFICATE_BYTES: usize = 2048;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct DirectOffer {
    pub attempt: u8,
    pub endpoint: SocketAddrV4,
    pub certificate: Vec<u8>,
    pub fingerprint: [u8; 32],
    pub signature: [u8; 64],
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Message {
    Chat(String),
    Candidates(SocketAddrV4),
    DirectOffer(DirectOffer),
    Data { id: u64, text: String },
    Ack(u64),
    Ready([u8; 32]),
    Activate([u8; 32]),
    Fallback(u8),
    Retry(u8),
    Ping,
    Pong,
}

impl Message {
    pub(crate) fn encode(&self) -> Result<Vec<u8>> {
        let mut bytes = vec![VERSION];
        match self {
            Self::Chat(text) => {
                validate_text(text)?;
                bytes.push(CHAT);
                bytes.extend_from_slice(text.as_bytes());
            }
            Self::Candidates(endpoint) => {
                validate_endpoint(endpoint)?;
                bytes.push(CANDIDATES);
                bytes.extend_from_slice(&endpoint.ip().octets());
                bytes.extend_from_slice(&endpoint.port().to_be_bytes());
            }
            Self::DirectOffer(offer) => {
                validate_endpoint(&offer.endpoint)?;
                if offer.certificate.is_empty()
                    || offer.certificate.len() > MAX_CERTIFICATE_BYTES
                    || offer.attempt > MAX_DIRECT_RETRIES
                {
                    return Err(invalid("Invalid direct offer"));
                }
                bytes.extend_from_slice(&[DIRECT_OFFER, offer.attempt]);
                bytes.extend_from_slice(&offer.endpoint.ip().octets());
                bytes.extend_from_slice(&offer.endpoint.port().to_be_bytes());
                bytes.extend_from_slice(&(offer.certificate.len() as u16).to_be_bytes());
                bytes.extend_from_slice(&offer.certificate);
                bytes.extend_from_slice(&offer.fingerprint);
                bytes.extend_from_slice(&offer.signature);
            }
            Self::Data { id, text } => {
                validate_text(text)?;
                if *id == 0 {
                    return Err(invalid("Invalid message ID"));
                }
                bytes.push(DATA);
                bytes.extend_from_slice(&id.to_be_bytes());
                bytes.extend_from_slice(text.as_bytes());
            }
            Self::Ack(id) => {
                bytes.push(ACK);
                bytes.extend_from_slice(&id.to_be_bytes());
            }
            Self::Ready(tag) | Self::Activate(tag) => {
                bytes.push(if matches!(self, Self::Ready(_)) {
                    READY
                } else {
                    ACTIVATE
                });
                bytes.extend_from_slice(tag);
            }
            Self::Fallback(attempt) => {
                if *attempt > MAX_DIRECT_RETRIES {
                    return Err(invalid("Invalid fallback generation"));
                }
                bytes.extend_from_slice(&[FALLBACK, *attempt]);
            }
            Self::Retry(attempt) => {
                if !(1..=MAX_DIRECT_RETRIES).contains(attempt) {
                    return Err(invalid("Invalid retry"));
                }
                bytes.extend_from_slice(&[RETRY, *attempt]);
            }
            Self::Ping => bytes.push(PING),
            Self::Pong => bytes.push(PONG),
        }
        Ok(bytes)
    }

    pub(crate) fn decode(bytes: &[u8]) -> Result<Self> {
        if bytes.len() < 2 || bytes.len() > MAX_ENCODED_MESSAGE || bytes[0] != VERSION {
            return Err(invalid("Invalid session message or unsupported version"));
        }
        match bytes[1] {
            CHAT => {
                let text =
                    std::str::from_utf8(&bytes[2..]).map_err(|_| invalid("Invalid chat UTF-8"))?;
                validate_text(text)?;
                Ok(Self::Chat(text.to_owned()))
            }
            CANDIDATES if bytes.len() == 8 => {
                let endpoint = SocketAddrV4::new(
                    Ipv4Addr::new(bytes[2], bytes[3], bytes[4], bytes[5]),
                    u16::from_be_bytes([bytes[6], bytes[7]]),
                );
                validate_endpoint(&endpoint)?;
                Ok(Self::Candidates(endpoint))
            }
            DIRECT_OFFER if bytes.len() >= 107 => {
                let cert_len = u16::from_be_bytes([bytes[9], bytes[10]]) as usize;
                if cert_len == 0
                    || cert_len > MAX_CERTIFICATE_BYTES
                    || bytes.len() != 107 + cert_len
                    || bytes[2] > MAX_DIRECT_RETRIES
                {
                    return Err(invalid("Invalid direct offer length"));
                }
                let endpoint = SocketAddrV4::new(
                    Ipv4Addr::new(bytes[3], bytes[4], bytes[5], bytes[6]),
                    u16::from_be_bytes([bytes[7], bytes[8]]),
                );
                validate_endpoint(&endpoint)?;
                Ok(Self::DirectOffer(DirectOffer {
                    attempt: bytes[2],
                    endpoint,
                    certificate: bytes[11..11 + cert_len].to_vec(),
                    fingerprint: bytes[11 + cert_len..43 + cert_len].try_into().unwrap(),
                    signature: bytes[43 + cert_len..].try_into().unwrap(),
                }))
            }
            DATA if bytes.len() >= 10 => {
                let id = u64::from_be_bytes(bytes[2..10].try_into().unwrap());
                let text =
                    std::str::from_utf8(&bytes[10..]).map_err(|_| invalid("Invalid chat UTF-8"))?;
                validate_text(text)?;
                if id == 0 {
                    return Err(invalid("Invalid message ID"));
                }
                Ok(Self::Data {
                    id,
                    text: text.to_owned(),
                })
            }
            ACK if bytes.len() == 10 => Ok(Self::Ack(u64::from_be_bytes(
                bytes[2..].try_into().unwrap(),
            ))),
            READY if bytes.len() == 34 => Ok(Self::Ready(bytes[2..].try_into().unwrap())),
            ACTIVATE if bytes.len() == 34 => Ok(Self::Activate(bytes[2..].try_into().unwrap())),
            FALLBACK if bytes.len() == 3 && bytes[2] <= MAX_DIRECT_RETRIES => {
                Ok(Self::Fallback(bytes[2]))
            }
            RETRY if bytes.len() == 3 && (1..=MAX_DIRECT_RETRIES).contains(&bytes[2]) => {
                Ok(Self::Retry(bytes[2]))
            }
            PING if bytes.len() == 2 => Ok(Self::Ping),
            PONG if bytes.len() == 2 => Ok(Self::Pong),
            _ => Err(invalid("Invalid session message type or length")),
        }
    }
}

fn validate_text(text: &str) -> Result<()> {
    if text.len() >= MAX_MESSAGE_BYTES || text.chars().any(char::is_control) {
        return Err(invalid("Invalid chat message"));
    }
    Ok(())
}

fn validate_endpoint(endpoint: &SocketAddrV4) -> Result<()> {
    if endpoint.ip().is_unspecified()
        || endpoint.ip().is_multicast()
        || endpoint.ip().is_broadcast()
        || endpoint.port() == 0
    {
        return Err(invalid("Invalid candidate endpoint"));
    }
    Ok(())
}

fn invalid(message: &str) -> Error {
    Error::new(ErrorKind::InvalidData, message)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_chat_and_candidates() {
        for message in [
            Message::Chat("hello".into()),
            Message::Chat("x".repeat(MAX_MESSAGE_BYTES - 1)),
            Message::Candidates("203.0.113.10:45000".parse().unwrap()),
            Message::DirectOffer(DirectOffer {
                attempt: 3,
                endpoint: "203.0.113.10:45000".parse().unwrap(),
                certificate: vec![42; MAX_CERTIFICATE_BYTES],
                fingerprint: [1; 32],
                signature: [2; 64],
            }),
            Message::Data {
                id: 1,
                text: "x".repeat(MAX_MESSAGE_BYTES - 1),
            },
            Message::Ack(1),
            Message::Ready([3; 32]),
            Message::Activate([3; 32]),
            Message::Fallback(0),
            Message::Retry(3),
            Message::Ping,
            Message::Pong,
        ] {
            assert_eq!(
                Message::decode(&message.encode().unwrap()).unwrap(),
                message
            );
        }
    }

    #[test]
    fn rejects_invalid_messages() {
        for bytes in [
            vec![],
            vec![1],
            vec![2, CHAT],
            vec![1, 99],
            vec![1, CHAT, 255],
            vec![1, CHAT, b'\n'],
            vec![1, CANDIDATES],
            vec![1, CANDIDATES, 203, 0, 113, 1, 0, 0],
            vec![1, CANDIDATES, 0, 0, 0, 0, 1, 1],
            vec![1, CANDIDATES, 224, 0, 0, 1, 1, 1],
            vec![1, CANDIDATES, 255, 255, 255, 255, 1, 1],
            vec![1; MAX_ENCODED_MESSAGE + 1],
        ] {
            assert!(Message::decode(&bytes).is_err(), "{bytes:?}");
        }
    }
}
