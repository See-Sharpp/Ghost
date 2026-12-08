use crate::connectivity::hybrid_connection::init_connection::perform_handshake;
use anyhow::{Context, Result};
use directories::ProjectDirs;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Serialize, Deserialize)]
struct StoredPeer {
    words: Vec<String>,
    alias: Option<String>,
}
impl StoredPeer {
    fn new(words: Vec<String>, alias: Option<String>) -> Self {
        Self { words, alias }
    }

    fn peers_file_path() -> Result<PathBuf> {
        let dirs = ProjectDirs::from("com", "ghost", "ghost-tui")
            .context("Couldn't create project dirs")?;
        fs::create_dir_all(dirs.data_dir())?;
        Ok(dirs.data_dir().join("peers.json"))
    }
    fn get_peers(path: &Path) -> Result<Vec<StoredPeer>> {
        let peers: Vec<StoredPeer> = match fs::read_to_string(path) {
            Ok(content) => serde_json::from_str(&content)?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Err(e) => return Err(e.into()),
        };
        Ok(peers)
    }

    fn duplicate_peer(peers: &[StoredPeer], peer: &[String]) -> bool {
        let duplicate = peers.iter().any(|existing| existing.words == peer);
        duplicate
    }
    fn store_peer(peer: StoredPeer) -> Result<()> {
        let path = Self::peers_file_path()?;
        Self::store_peer_at(&path, peer)
    }

    fn store_peer_at(path: &Path, peer: StoredPeer) -> Result<()> {
        let mut peers = Self::get_peers(path)?;
        if Self::duplicate_peer(&peers, &peer.words) {
            return Ok(());
        }
        peers.push(peer);
        if peers.len() > 100 {
            peers.remove(0);
        }

        let json = serde_json::to_string_pretty(&peers)?;
        fs::write(path, json)?;
        Ok(())
    }
}
pub fn add_peer(peer_words: Vec<String>, alias: Option<String>) -> Result<()> {
    let peer: StoredPeer = StoredPeer::new(peer_words, alias);
    StoredPeer::store_peer(peer).expect("Unable to store peer");
    Ok(())
}

pub fn modify_peer_alias(alias: String) {
    todo!()
}

#[cfg(test)]
#[path = "tests/store_peers_tests.rs"]
mod tests;
