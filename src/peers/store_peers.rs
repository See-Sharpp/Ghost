use anyhow::{ensure, Context, Result};
use directories::ProjectDirs;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Serialize, Deserialize)]
pub struct StoredPeer {
    pub words: Vec<String>,
    pub alias: Option<String>,
}
impl StoredPeer {
    fn new(words: Vec<String>, alias: Option<String>) -> Self {
        Self {
            words: words.into_iter().map(|word| word.to_lowercase()).collect(),
            alias: alias.map(|alias| alias.to_lowercase()),
        }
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
        Ok(peers
            .into_iter()
            .map(|peer| Self::new(peer.words, peer.alias))
            .collect())
    }

    fn duplicate_peer(peers: &[StoredPeer], peer: &[String]) -> bool {
        let duplicate = peers.iter().any(|existing| existing.words == peer);
        duplicate
    }

    fn ensure_alias_available(peers: &[StoredPeer], peer: &StoredPeer) -> Result<()> {
        if let Some(alias) = &peer.alias {
            ensure!(
                !peers.iter().any(|existing| {
                    existing.alias.as_ref() == Some(alias) && existing.words != peer.words
                }),
                "Alias '{alias}' is already in use"
            );
        }
        Ok(())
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
        Self::ensure_alias_available(&peers, &peer)?;
        peers.push(peer);
        if peers.len() > 100 {
            peers.remove(0);
        }

        let json = serde_json::to_string_pretty(&peers)?;
        fs::write(path, json)?;
        Ok(())
    }

    fn replace_peer(peer: StoredPeer) -> Result<String> {
        let path = Self::peers_file_path()?;
        Self::replace_peer_at(&path, peer)
    }

    fn replace_peer_at(path: &Path, peer: StoredPeer) -> Result<String> {
        let mut peers = Self::get_peers(path)?;
        Self::ensure_alias_available(&peers, &peer)?;
        let stored = peers
            .iter_mut()
            .find(|existing| existing.words == peer.words)
            .context("Peer not found")?;
        stored.alias = peer.alias;
        fs::write(path, serde_json::to_string_pretty(&peers)?)?;
        Ok("alias added".to_string())
    }
}
pub fn add_peer(peer_words: Vec<String>, alias: Option<String>) -> Result<()> {
    let peer: StoredPeer = StoredPeer::new(peer_words, alias);
    StoredPeer::store_peer(peer)
}

pub fn modify_peer_alias(words: Vec<String>, alias: String) -> Result<String> {
    let peer: StoredPeer = StoredPeer::new(words, Some(alias));
    let result = StoredPeer::replace_peer(peer).context("Failed to replace peer alias")?;
    Ok(result)
}

pub fn load_peer(alias: String) -> Result<Option<StoredPeer>> {
    let path = StoredPeer::peers_file_path()?;
    let peers = StoredPeer::get_peers(&path)?;
    let alias = alias.to_lowercase();
    Ok(peers
        .into_iter()
        .find(|p| p.alias.as_deref() == Some(alias.as_str())))
}

pub fn list_peers() -> Result<Vec<StoredPeer>> {
    let path = StoredPeer::peers_file_path()?;
    StoredPeer::get_peers(&path)
}

#[cfg(test)]
#[path = "tests/store_peers_tests.rs"]
pub(crate) mod tests;
