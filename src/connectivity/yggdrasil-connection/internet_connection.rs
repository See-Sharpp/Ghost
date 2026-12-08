use std::net::{SocketAddr, TcpStream};
use std::time::Duration;

const CONNECTIVITY_ADDRESS: &str = "1.1.1.1:53";
const CONNECTIVITY_TIMEOUT: Duration = Duration::from_millis(500);

pub fn has_internet() -> bool {
    let address: SocketAddr = CONNECTIVITY_ADDRESS
        .parse()
        .expect("Couldn't parse address");

    TcpStream::connect_timeout(&address, CONNECTIVITY_TIMEOUT).is_ok()
}
