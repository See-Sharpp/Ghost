use std::{
    net::{IpAddr, SocketAddrV4},
    time::Duration,
};

use anyhow::{bail, Context, Result};
use stun::{
    message::{Getter, Message, BINDING_REQUEST, BINDING_SUCCESS},
    xoraddr::XorMappedAddress,
};
use tokio::{
    net::{lookup_host, UdpSocket},
    time::timeout,
};

pub(super) const DEFAULT_STUN_SERVER: &str = "stun.l.google.com:19302";
const DISCOVERY_TIMEOUT: Duration = Duration::from_secs(8);
const RESPONSE_TIMEOUT: Duration = Duration::from_secs(1);
const BINDING_ATTEMPTS: usize = 3;
const RESPONSE_BUFFER_BYTES: usize = 2048;
const LOCAL_BIND_ADDRESS: &str = "0.0.0.0:0";

pub async fn discovery_endpoint(stun_server: &str) -> Result<(UdpSocket, SocketAddrV4)> {
    timeout(DISCOVERY_TIMEOUT, async {
        let server = lookup_host(stun_server)
            .await?
            .find(|r| r.is_ipv4())
            .context("No IPv4 address found")?;

        let socket = UdpSocket::bind(LOCAL_BIND_ADDRESS).await?;

        let mut request = Message::new();
        request.set_type(BINDING_REQUEST);
        request.new_transaction_id()?;
        request.write_header();

        let mut buffer = [0u8; RESPONSE_BUFFER_BYTES];

        for _ in 0..BINDING_ATTEMPTS {
            socket.send_to(&request.raw, server).await?;
            let response = timeout(RESPONSE_TIMEOUT, async {
                loop {
                    let (length, source) = socket.recv_from(&mut buffer).await?;
                    if source != server {
                        continue;
                    }
                    let mut response = Message::new();
                    if response.unmarshal_binary(&buffer[..length]).is_err() {
                        continue;
                    }
                    if response.transaction_id != request.transaction_id {
                        continue;
                    }

                    return Ok::<Message, std::io::Error>(response);
                }
            })
            .await;

            let response = match response {
                Ok(result) => result?,
                Err(_) => continue,
            };

            if response.typ != BINDING_SUCCESS {
                bail!("Stun server rejected the binding request");
            }
            let mut mapped = XorMappedAddress::default();
            mapped.get_from(&response)?;

            let IpAddr::V4(ip) = mapped.ip else {
                bail!("Stun server returned non IPv4 address.");
            };

            if ip.is_unspecified() || ip.is_multicast() || mapped.port == 0 {
                bail!("STUN returned an invalid endpoint");
            }

            return Ok((socket, SocketAddrV4::new(ip, mapped.port)));
        }
        bail!("Stun server did not respond")
    })
    .await
    .context("STUN discovery timed out")?
}

#[cfg(test)]
mod tests {
    use super::*;
    use stun::message::{Setter, BINDING_ERROR};

    fn response_for(request: &Message, mapped: SocketAddrV4) -> Message {
        let mut response = Message::new();
        response.set_type(BINDING_SUCCESS);
        response.transaction_id = request.transaction_id;
        response.write_header();
        XorMappedAddress {
            ip: IpAddr::V4(*mapped.ip()),
            port: mapped.port(),
        }
        .add_to(&mut response)
        .unwrap();
        response
    }

    #[tokio::test]
    async fn ignores_unrelated_packets_and_returns_endpoint_with_original_socket() {
        timeout(Duration::from_secs(5), async {
            let server = UdpSocket::bind("127.0.0.1:0").await.unwrap();
            let stranger = UdpSocket::bind("127.0.0.1:0").await.unwrap();
            let address = server.local_addr().unwrap().to_string();
            let discovery = tokio::spawn(async move { discovery_endpoint(&address).await });
            let mut buffer = [0; 2048];
            let (length, client) = server.recv_from(&mut buffer).await.unwrap();
            let mut request = Message::new();
            request.unmarshal_binary(&buffer[..length]).unwrap();
            assert_eq!(request.typ, BINDING_REQUEST);

            let expected: SocketAddrV4 = "203.0.113.10:45000".parse().unwrap();
            let response = response_for(&request, expected);
            // Matching transaction from the wrong server must not be trusted.
            let forged = response_for(&request, "203.0.113.20:1234".parse().unwrap());
            stranger.send_to(&forged.raw, client).await.unwrap();
            server.send_to(b"not a STUN packet", client).await.unwrap();
            let mut wrong_transaction = forged;
            wrong_transaction.transaction_id.0[0] ^= 1;
            wrong_transaction.write_header();
            server
                .send_to(&wrong_transaction.raw, client)
                .await
                .unwrap();
            server.send_to(&response.raw, client).await.unwrap();

            let (socket, endpoint) = discovery.await.unwrap().unwrap();
            assert_eq!(endpoint, expected);
            assert_eq!(socket.local_addr().unwrap().port(), client.port());
            socket
                .send_to(b"same socket", server.local_addr().unwrap())
                .await
                .unwrap();
            let (length, source) = server.recv_from(&mut buffer).await.unwrap();
            assert_eq!(source, client);
            assert_eq!(&buffer[..length], b"same socket");
        })
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn rejects_error_responses_and_invalid_mapped_addresses() {
        timeout(Duration::from_secs(5), async {
            for case in [
                "error",
                "missing-address",
                "zero-port",
                "unspecified",
                "multicast",
                "ipv6",
            ] {
                let server = UdpSocket::bind("127.0.0.1:0").await.unwrap();
                let address = server.local_addr().unwrap().to_string();
                let discovery = tokio::spawn(async move { discovery_endpoint(&address).await });
                let mut buffer = [0; 2048];
                let (length, client) = server.recv_from(&mut buffer).await.unwrap();
                let mut request = Message::new();
                request.unmarshal_binary(&buffer[..length]).unwrap();
                let mut response = Message::new();
                response.set_type(if case == "error" {
                    BINDING_ERROR
                } else {
                    BINDING_SUCCESS
                });
                response.transaction_id = request.transaction_id;
                response.write_header();
                if case != "missing-address" {
                    let (ip, port) = match case {
                        "zero-port" => ("203.0.113.1", 0),
                        "unspecified" => ("0.0.0.0", 45000),
                        "multicast" => ("224.0.0.1", 45000),
                        "ipv6" => ("::1", 45000),
                        _ => ("203.0.113.1", 45000),
                    };
                    XorMappedAddress {
                        ip: ip.parse().unwrap(),
                        port,
                    }
                    .add_to(&mut response)
                    .unwrap();
                }
                server.send_to(&response.raw, client).await.unwrap();
                assert!(discovery.await.unwrap().is_err(), "{case}");
                assert!(UdpSocket::bind(client).await.is_ok(), "{case}");
            }
        })
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn stops_after_three_unanswered_requests() {
        timeout(Duration::from_secs(5), async {
            let server = UdpSocket::bind("127.0.0.1:0").await.unwrap();
            let address = server.local_addr().unwrap().to_string();
            let discovery = tokio::spawn(async move { discovery_endpoint(&address).await });
            let mut buffer = [0; 2048];
            let mut requests = Vec::new();
            for _ in 0..3 {
                let (length, client) = server.recv_from(&mut buffer).await.unwrap();
                requests.push((buffer[..length].to_vec(), client));
            }
            let error = discovery.await.unwrap().unwrap_err();
            assert!(error.to_string().contains("did not respond"));
            assert_eq!(requests[0], requests[1]);
            assert_eq!(requests[1], requests[2]);
            assert!(server.try_recv_from(&mut buffer).is_err());
            assert!(UdpSocket::bind(requests[0].1).await.is_ok());
        })
        .await
        .unwrap();
    }
}
