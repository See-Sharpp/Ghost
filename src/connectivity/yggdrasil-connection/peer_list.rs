use anyhow::{bail, Context, Result};
use std::time::Duration;

const URLS: [&str; 4] = [
    "https://raw.githubusercontent.com/yggdrasil-network/public-peers/master/europe/armenia.md",
    "https://raw.githubusercontent.com/yggdrasil-network/public-peers/master/asia/hong-kong.md",
    "https://raw.githubusercontent.com/yggdrasil-network/public-peers/master/asia/india.md",
    "https://raw.githubusercontent.com/yggdrasil-network/public-peers/master/europe/russia.md",
];
const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);
const USER_AGENT: &str = "ghost-tui";

pub(super) fn validate_peer(peer: &str) -> Result<()> {
    let url = reqwest::Url::parse(peer).context("Invalid public peer URL")?;
    if url.scheme() != "tls"
        || url.host_str().is_none()
        || url.port().is_none_or(|port| port == 0)
        || !url.username().is_empty()
        || url.password().is_some()
        || url.fragment().is_some()
        || peer.chars().any(char::is_whitespace)
        || peer.chars().any(char::is_control)
    {
        bail!("Invalid public TLS peer URL");
    }
    Ok(())
}

fn parse_tls_peers(contents: &str) -> Vec<String> {
    contents
        .lines()
        .map(str::trim)
        .filter_map(|line| {
            line.strip_prefix("* `")
                .or_else(|| line.strip_prefix("- `"))?
                .split_once('`')
                .map(|(peer, _)| peer)
        })
        .filter(|peer| validate_peer(peer).is_ok())
        .map(String::from)
        .collect()
}

pub async fn get_peer_list() -> Result<Vec<String>> {
    get_peer_list_from(&URLS).await
}

async fn get_peer_list_from(urls: &[&str]) -> Result<Vec<String>> {
    let client = reqwest::Client::builder()
        .connect_timeout(CONNECT_TIMEOUT)
        .timeout(REQUEST_TIMEOUT)
        .user_agent(USER_AGENT)
        .build()?;
    let mut peers = Vec::new();
    let mut failures = Vec::new();
    for &url in urls {
        let response = async {
            let contents = client
                .get(url)
                .send()
                .await?
                .error_for_status()?
                .text()
                .await?;
            Ok::<_, reqwest::Error>(parse_tls_peers(&contents))
        }
        .await;
        match response {
            Ok(found) => {
                for peer in found {
                    if !peers.contains(&peer) {
                        peers.push(peer);
                    }
                }
            }
            Err(error) => failures.push(error.to_string()),
        }
    }
    if peers.is_empty() {
        bail!("No usable public TLS peers found. {}", failures.join("; "));
    }
    Ok(peers)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_nested_public_peer_bullets_and_rejects_bad_urls() {
        let peers = parse_tls_peers(
            "# Peers\n  * `tls://example.org:443`\n- `tls://[2001:db8::1]:1234` (test)\n\
             * `tcp://example.org:443`\n* `tls://example.org`\n* `tls://example.org:0`\n\
             * `tls://user:pass@example.org:443`\n* `tls://bad host:443`\n",
        );
        assert_eq!(peers, ["tls://example.org:443", "tls://[2001:db8::1]:1234"]);
    }

    #[tokio::test]
    async fn tolerates_failed_sources_deduplicates_and_rejects_empty_results() {
        use tokio::{
            io::{AsyncReadExt, AsyncWriteExt},
            net::TcpListener,
        };
        tokio::time::timeout(Duration::from_secs(5), async {
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let url = format!("http://{}", listener.local_addr().unwrap());
            let server = tokio::spawn(async move {
                for (status, body) in [
                    ("503 Service Unavailable", "unavailable"),
                    ("200 OK", "* `tls://one.example:443`\n* `tls://one.example:443`"),
                    ("200 OK", "* `tls://one.example:443`\n* `tls://two.example:443`"),
                    ("200 OK", "# No peers listed"),
                ] {
                    let (mut socket, _) = listener.accept().await.unwrap();
                    let mut request = vec![0; 4096];
                    let mut received = 0;
                    while !request[..received].windows(4).any(|bytes| bytes == b"\r\n\r\n") {
                        let count = socket.read(&mut request[received..]).await.unwrap();
                        assert_ne!(count, 0);
                        received += count;
                    }
                    let response = format!(
                        "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    socket.write_all(response.as_bytes()).await.unwrap();
                }
            });
            let peers = get_peer_list_from(&[&url, &url, &url]).await.unwrap();
            assert_eq!(peers, ["tls://one.example:443", "tls://two.example:443"]);
            assert!(get_peer_list_from(&[&url]).await.is_err());
            server.await.unwrap();
        }).await.unwrap();
    }
}
