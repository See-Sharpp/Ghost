#![allow(dead_code)]
pub enum Peer {
    Words(Vec<String>),
    Alias(String),
}
pub fn block_peer(peer_id: Peer) {
    match peer_id {
        Peer::Words(_) | Peer::Alias(_) => {}
    }
}
