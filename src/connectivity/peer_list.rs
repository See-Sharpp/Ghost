const URLS: [&str; 4] = [
    "https://raw.githubusercontent.com/yggdrasil-network/public-peers/master/europe/armenia.md",
    "https://raw.githubusercontent.com/yggdrasil-network/public-peers/master/asia/hong-kong.md",
    "https://raw.githubusercontent.com/yggdrasil-network/public-peers/master/asia/india.md",
    "https://raw.githubusercontent.com/yggdrasil-network/public-peers/master/europe/russia.md",
];

async fn fetch_tls_peers(url: &str) -> Result<Vec<String>, reqwest::Error> {
    let contents = reqwest::get(url).await?.text().await?;

    let peers = contents
        .lines()
        .map(str::trim)
        .filter(|s| s.starts_with("* `tls://"))
        .filter_map(|line| {
            line.strip_prefix("* `")
                .and_then(|line| line.strip_suffix('`'))
                .map(String::from)
        })
        .collect();

    Ok(peers)
}

pub async fn get_peer_list() -> Result<Vec<String>, reqwest::Error> {
    let mut peer: Vec<String> = Vec::new();

    for url in URLS {
        let peers = fetch_tls_peers(url).await?;

        for p in peers {
            peer.push(p);
        }
    }

    Ok(peer)
}
