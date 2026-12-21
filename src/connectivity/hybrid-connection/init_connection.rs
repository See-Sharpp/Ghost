use crate::encryption::crypto::{
    derive_encryption_key, encrypt_symmetric_key, generate_secret, generate_shared_secret,
    generate_symmetric_key, NONCE_BYTES, TAG_BYTES,
};
use chacha20poly1305::{aead::Aead, ChaCha20Poly1305, KeyInit};
use std::error::Error;
use std::string::String;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use x25519_dalek::PublicKey;
use yggdrasilctl::Endpoint;

#[cfg(unix)]
const ADMIN_SOCKET: &str = "/var/run/yggdrasil.sock";
#[cfg(unix)]
const FALLBACK_ADMIN_SOCKET: &str = "/private/var/run/yggdrasil.sock";
#[cfg(windows)]
const ADMIN_ADDRESS: &str = "127.0.0.1:9001";
const ENCRYPTED_KEY_BYTES: usize = 32 + TAG_BYTES;

// TODO: needed to add ATOMIC BOOLEAN for single connection

pub fn get_ipv6() -> Result<String, Box<dyn Error>> {
    // --- MAC & LINUX CONFIGURATION ---
    #[cfg(unix)]
    let socket = match std::os::unix::net::UnixStream::connect(ADMIN_SOCKET) {
        Ok(s) => s,
        Err(_) => std::os::unix::net::UnixStream::connect(FALLBACK_ADMIN_SOCKET)?,
    };

    // --- WINDOWS CONFIGURATION ---
    #[cfg(windows)]
    let socket = std::net::TcpStream::connect(ADMIN_ADDRESS)?;

    let mut client = Endpoint::attach(socket);

    // Require elevated permission
    match client.get_self()? {
        Ok(response) => Ok(response.address.to_string()),
        Err(_) => Err(Box::from("failed to connect to yggdrasilctl")),
    }
}

pub fn build_yggdrasil_address(raw_ip: &str, port: u16) -> Result<String, Box<dyn Error>> {
    let ip = raw_ip.trim();
    if ip.is_empty() {
        return Err(Box::from("Ip address is empty"));
    }
    Ok(format!("[{}]:{}", ip, port))
}

/// Listens for a single incoming Yggdrasil connection and performs a bidirectional data swap.
pub async fn handle_inbound_connection(
    port: u16,
) -> Result<TcpStream, Box<dyn Error + Send + Sync>> {
    let listener = TcpListener::bind(format!("[::]:{}", port)).await?;
    println!("[Listener] Sitting on port {port}. Awaiting peer connection...");

    let (stream, peer_addr) = listener.accept().await?;
    println!("[Connected] Inbound line established from: {peer_addr}\n");

    Ok(stream)
}

/// Connects to a target peer's Yggdrasil address and performs a bidirectional data swap.
pub async fn handle_outbound_connection(target_address: &str) -> Result<TcpStream, Box<dyn Error>> {
    println!("[System] Dialing target connection at {target_address}...");
    let stream = TcpStream::connect(target_address).await?;
    println!("[Connected] Outbound line established to: {target_address}\n");
    Ok(stream)
}

pub async fn perform_handshake(
    active_stream: &mut TcpStream,
    is_initiator: bool,
) -> std::io::Result<[u8; 32]> {
    use std::io::{Error, ErrorKind};
    // generate secrets for both participants
    let (my_secret, my_public_key) = generate_secret();

    // Send our public key
    active_stream.write_all(my_public_key.as_bytes()).await?;

    // Receive the peer's public key as bytes
    let mut peer_public_key_bytes = [0u8; 32];
    active_stream.read_exact(&mut peer_public_key_bytes).await?;

    // public key
    let peer_public_key = PublicKey::from(peer_public_key_bytes);

    // Generate shared secret
    let shared_secret = generate_shared_secret(my_secret, &peer_public_key);
    if shared_secret == [0u8; 32] {
        return Err(Error::new(
            ErrorKind::InvalidData,
            "Invalid peer public key",
        ));
    }

    // Generate and Encrypt symmetric key
    let symmetric_key = if is_initiator {
        let symmetric_key = generate_symmetric_key();

        let (encrypted_key, nonce) = encrypt_symmetric_key(shared_secret, symmetric_key)
            .map_err(|_| Error::new(ErrorKind::InvalidData, "Failed to encrypt symmetric key"))?;

        active_stream.write_all(&nonce).await?;
        active_stream.write_all(&encrypted_key).await?;
        symmetric_key
    } else {
        let mut nonce = [0u8; NONCE_BYTES];
        let mut encrypted_key = [0u8; ENCRYPTED_KEY_BYTES];

        active_stream.read_exact(&mut nonce).await?;
        active_stream.read_exact(&mut encrypted_key).await?;

        let key = derive_encryption_key(shared_secret);
        let cipher = ChaCha20Poly1305::new_from_slice(&key).unwrap();

        let symmetric_key: [u8; 32] = cipher
            .decrypt(&nonce.into(), encrypted_key.as_ref())
            .map_err(|_| Error::new(ErrorKind::InvalidData, "Failed to decrypt symmetric key"))?
            .try_into()
            .map_err(|_| Error::new(ErrorKind::InvalidData, "Invalid symmetric key length"))?;

        symmetric_key
    };
    Ok(symmetric_key)
}

#[allow(dead_code)]
pub async fn start_initial_connection(
    port: u16,
    target_address: &str,
) -> Result<(), Box<dyn Error>> {
    println!("[System] Actively listening on port {port} AND dialing {target_address}...");
    println!("--- Waiting for connection synchronization ---");

    let (mut active_stream, is_initiator) = tokio::select! {
        inbound_res = handle_inbound_connection(port) => {
            let stream = inbound_res.map_err(|e| e as Box<dyn Error>)?;
            (stream, false)
        }

        outbound_res = handle_outbound_connection(target_address)=>{
            (outbound_res?, true)
        }
    };

    let _symmetric_key = perform_handshake(&mut active_stream, is_initiator).await?;

    println!("\n[System] Connection established! Starting chat room...");
    println!("--- CHAT START (Press Ctrl+C to Exit) ---\n");
    let (mut reader, mut writer) = active_stream.into_split();

    let read_task = tokio::spawn(async move {
        let mut buf = [0; 1024];
        loop {
            match reader.read(&mut buf).await {
                Ok(0) => {
                    println!("[System] Connection closed.");
                    break;
                }
                Ok(n) => {
                    let msg = String::from_utf8_lossy(&buf[..n]);
                    println!("[System] Received {} bytes from {:?}.", n, msg);
                    std::io::Write::flush(&mut std::io::stdout()).unwrap();
                }
                Err(_) => {
                    println!("[System] Connection closed.");
                    break;
                }
            }
        }
    });

    let write_task = tokio::spawn(async move {
        loop {
            let mut input = String::new();
            if std::io::stdin().read_line(&mut input).is_ok() {
                if input.trim().is_empty() {
                    continue;
                }

                // Write typed text natively out down the TCP pipe
                if writer.write_all(input.as_bytes()).await.is_err() {
                    println!("[System] Failed to send message.");
                    break;
                }
            }
        }
    });

    tokio::select! {
        _ = read_task => {},
        _ = write_task => {},
    }

    Ok(())
}
