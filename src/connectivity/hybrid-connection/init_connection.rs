use std::string::String;
use std::error::Error;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use yggdrasilctl::Endpoint;

// TODO: needed to add ATOMIC BOOLEAN for single connection


pub fn get_ipv6() -> Result<String, Box<dyn Error>> {
    // --- MAC & LINUX CONFIGURATION ---
    #[cfg(unix)]
    let socket = match std::os::unix::net::UnixStream::connect("/var/run/yggdrasil.sock") {
        Ok(s) => s,
        Err(_) => std::os::unix::net::UnixStream::connect("/private/var/run/yggdrasil.sock")?,
    };

    // --- WINDOWS CONFIGURATION ---
    #[cfg(windows)]
    let socket = std::net::TcpStream::connect("127.0.0.1:9001")?;

    let mut client = Endpoint::attach(socket);

    // Require elevated permission
    match client.get_self()? {
        Ok(response) => Ok(response.address.to_string()),
        Err(err) => {
            Err(Box::from("failed to connect to yggdrasilctl"))
        }
    }
}

pub fn build_yggdrasil_address(raw_ip: &str, port:u16) -> Result<String, Box<dyn Error>> {
    let ip = raw_ip.trim();
    if raw_ip.is_empty() {
        return Err(Box::from("Ip address is empty"));
    }
    Ok(format!("[{}]:{}", raw_ip, port))
}

/// Listens for a single incoming Yggdrasil connection and performs a bidirectional data swap.
pub async fn handle_inbound_connection(port:u16) -> Result<TcpStream, Box<dyn Error + Send + Sync>> {

    let listener = TcpListener::bind(format!("[::]:{}",port)).await?;
    println!("[Listener] Sitting on port {port}. Awaiting peer connection...");

    let(stream, peer_addr) = listener.accept().await?;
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

pub async fn start_initial_connection(port:u16, target_address:&str) -> Result<(), Box<dyn Error>>{
    println!("[System] Actively listening on port {port} AND dialing {target_address}...");
    println!("--- Waiting for connection synchronization ---");

    let active_stream = tokio::select! {
        inbound_res = handle_inbound_connection(port) => {
            inbound_res.map_err(|e| e as Box<dyn Error>)?
        }

        outbound_res = handle_outbound_connection(target_address)=>{
            outbound_res?
        }
    };

    println!("\n[System] Secure connection locked! Starting chat room...");
    println!("--- CHAT START (Press Ctrl+C to Exit) ---\n");

    let (mut reader, mut writer) = active_stream.into_split();

    let read_task = tokio::spawn(async move {
        let mut buf = [0;1024];
        loop{
            match reader.read(&mut buf).await {
                Ok(0)=>{
                    println!("[System] Connection closed.");
                    break;
                }
                Ok(n)=>{
                    let msg = String::from_utf8_lossy(&buf[..n]);
                    println!("[System] Received {} bytes from {:?}.", n, msg);
                    std::io::Write::flush(&mut std::io::stdout()).unwrap();
                }
                Err(_)=>{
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
                if input.trim().is_empty() { continue; }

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














