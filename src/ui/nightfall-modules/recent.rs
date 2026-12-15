//! Recently connected peers (their 5-word codes), remembered in Ghost's store file.

use crate::identity::keys;

const RECENT_PEERS: &str = "recent_peers_v1";
pub const MAX_RECENT: usize = 10;

/// Newest first. Empty when nothing is saved or the store can't be read.
pub fn load() -> Vec<String> {
    keys::open_store()
        .ok()
        .and_then(|store| store.get_as::<Vec<String>>(RECENT_PEERS))
        .unwrap_or_default()
}

/// Moves `code` to the front of `list` (no duplicates, capped at `MAX_RECENT`).
pub fn push_front(list: &mut Vec<String>, code: &str) {
    list.retain(|saved| saved != code);
    list.insert(0, code.to_string());
    list.truncate(MAX_RECENT);
}

pub fn save(list: &[String]) {
    if let Ok(mut store) = keys::open_store() {
        let _ = store.put(RECENT_PEERS, list);
    }
}
