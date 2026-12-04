use super::protocol::{Message, MAX_ENCODED_MESSAGE};
use crate::encryption::crypto::{decrypt_message, encrypt_message};
use std::io::{Error, ErrorKind, Result};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

pub(crate) async fn read(
    reader: &mut (impl AsyncRead + Unpin),
    key: &[u8; 32],
) -> Result<Option<Message>> {
    let mut length = [0; 4];
    if reader.read(&mut length[..1]).await? == 0 {
        return Ok(None);
    }
    reader.read_exact(&mut length[1..]).await?;
    let length = u32::from_be_bytes(length) as usize;
    if !(18..=MAX_ENCODED_MESSAGE + 16).contains(&length) {
        return Err(Error::new(
            ErrorKind::InvalidData,
            "Invalid encrypted frame length",
        ));
    }
    let mut nonce = [0; 12];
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
    let mut frame = Vec::with_capacity(ciphertext.len() + 16);
    frame.extend_from_slice(&(ciphertext.len() as u32).to_be_bytes());
    frame.extend_from_slice(&nonce);
    frame.extend_from_slice(&ciphertext);
    tokio::time::timeout(std::time::Duration::from_secs(3), writer.write_all(&frame))
        .await
        .map_err(|_| Error::new(ErrorKind::TimedOut, "Frame write timed out"))?
}
