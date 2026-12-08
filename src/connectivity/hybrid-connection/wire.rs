use super::protocol::{Message, MAX_ENCODED_MESSAGE};
use crate::encryption::crypto::{decrypt_message, encrypt_message, NONCE_BYTES, TAG_BYTES};
use std::io::{Error, ErrorKind, Result};
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

const LENGTH_BYTES: usize = 4;
const MIN_CIPHERTEXT_BYTES: usize = 2 + TAG_BYTES;
const WRITE_TIMEOUT: Duration = Duration::from_secs(3);

pub(crate) async fn read(
    reader: &mut (impl AsyncRead + Unpin),
    key: &[u8; 32],
) -> Result<Option<Message>> {
    let mut length = [0; LENGTH_BYTES];
    if reader.read(&mut length[..1]).await? == 0 {
        return Ok(None);
    }
    reader.read_exact(&mut length[1..]).await?;
    let length = u32::from_be_bytes(length) as usize;
    if !(MIN_CIPHERTEXT_BYTES..=MAX_ENCODED_MESSAGE + TAG_BYTES).contains(&length) {
        return Err(Error::new(
            ErrorKind::InvalidData,
            "Invalid encrypted frame length",
        ));
    }
    let mut nonce = [0; NONCE_BYTES];
    reader.read_exact(&mut nonce).await?;
    let mut ciphertext = vec![0; length];
    reader.read_exact(&mut ciphertext).await?;
    let plaintext = decrypt_message(key, &ciphertext, nonce)
        .map_err(|_| Error::new(ErrorKind::InvalidData, "Invalid frame authentication"))?;
    Message::decode(&plaintext).map(Some)
}

pub(crate) async fn write(
    writer: &mut (impl AsyncWrite + Unpin),
    key: &[u8; 32],
    message: &Message,
) -> Result<()> {
    let (ciphertext, nonce) = encrypt_message(key, &message.encode()?)
        .map_err(|_| Error::new(ErrorKind::InvalidData, "Message encryption failed"))?;
    let mut frame = Vec::with_capacity(ciphertext.len() + LENGTH_BYTES + NONCE_BYTES);
    frame.extend_from_slice(&(ciphertext.len() as u32).to_be_bytes());
    frame.extend_from_slice(&nonce);
    frame.extend_from_slice(&ciphertext);
    tokio::time::timeout(WRITE_TIMEOUT, writer.write_all(&frame))
        .await
        .map_err(|_| Error::new(ErrorKind::TimedOut, "Frame write timed out"))?
}
