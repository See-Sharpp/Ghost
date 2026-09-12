use std::net::{SocketAddr, TcpStream};
use std::time::Duration;

pub fn has_internet() -> bool {
    let address: SocketAddr = "1.1.1.1:53".parse().expect("Couldn't parse address");

    TcpStream::connect_timeout(&address, Duration::from_millis(500)).is_ok()
}
