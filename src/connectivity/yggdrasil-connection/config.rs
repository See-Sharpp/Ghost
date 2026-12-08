use anyhow::{bail, Context, Result};
use serde_json::Value;
use std::{
    fs::{self, OpenOptions},
    io::{ErrorKind, Write},
    path::{Path, PathBuf},
};

use super::{peer_list::validate_peer, setup_platform};

pub(super) const SETUP_FLAG: &str = "--configure-yggdrasil-peers";
const MAX_PAYLOAD_BYTES: usize = 8 * 1024;
const BACKUP_SUFFIX: &str = ".ghost.bak";
#[cfg(unix)]
const CONFIG_PATHS: &[&str] = &["/etc/yggdrasil.conf", "/etc/yggdrasil/yggdrasil.conf"];
#[cfg(windows)]
const CONFIG_PATHS: &[&str] = &[r"C:\ProgramData\Yggdrasil\yggdrasil.conf"];

pub(super) fn config_path() -> Result<PathBuf> {
    for path in CONFIG_PATHS {
        match fs::symlink_metadata(path) {
            Ok(metadata) if metadata.is_file() => return Ok(PathBuf::from(path)),
            Ok(_) => bail!("Yggdrasil config must be a regular file: {path}"),
            Err(error) if error.kind() == ErrorKind::NotFound => continue,
            Err(error) => return Err(error).context("Cannot locate Yggdrasil config"),
        }
    }
    bail!(
        "Yggdrasil config not found; expected {}",
        CONFIG_PATHS.join(" or ")
    )
}

fn parse_config(contents: &str) -> Result<Value> {
    let value: Value = serde_hjson::from_str(contents)
        .context("Cannot parse Yggdrasil config; leaving it unchanged")?;
    if !value.is_object() {
        bail!("Yggdrasil config must be an object");
    }
    Ok(value)
}

fn has_peers(config: &Value) -> Result<bool> {
    let mut configured = false;
    if let Some(peers) = config.get("Peers") {
        let peers = peers
            .as_array()
            .context("Yggdrasil Peers must be an array")?;
        if peers.iter().any(|peer| !peer.is_string()) {
            bail!("Yggdrasil Peers must contain strings");
        }
        configured |= peers
            .iter()
            .any(|peer| !peer.as_str().unwrap().trim().is_empty());
    }
    if let Some(interfaces) = config.get("InterfacePeers") {
        for peers in interfaces
            .as_object()
            .context("Yggdrasil InterfacePeers must be an object")?
            .values()
        {
            let peers = peers.as_array().context("Interface peers must be arrays")?;
            if peers.iter().any(|peer| !peer.is_string()) {
                bail!("Interface peers must contain strings");
            }
            configured |= peers
                .iter()
                .any(|peer| !peer.as_str().unwrap().trim().is_empty());
        }
    }
    Ok(configured)
}

pub(super) fn needs_setup() -> Result<bool> {
    let path = config_path()?;
    match fs::read_to_string(path) {
        Ok(contents) => Ok(!has_peers(&parse_config(&contents)?)?),
        // The elevated helper checks again before making any change.
        Err(error) if error.kind() == ErrorKind::PermissionDenied => Ok(true),
        Err(error) => Err(error).context("Cannot read Yggdrasil config"),
    }
}

fn with_peers(contents: &str, peers: &[String]) -> Result<Option<String>> {
    let mut config = parse_config(contents)?;
    if has_peers(&config)? {
        return Ok(None);
    }
    let mut unique = Vec::new();
    for peer in peers {
        validate_peer(peer)?;
        let value = Value::String(peer.clone());
        if !unique.contains(&value) {
            unique.push(value);
        }
    }
    if unique.is_empty() {
        bail!("No usable public peers were found");
    }
    config["Peers"] = Value::Array(unique);
    Ok(Some(serde_json::to_string_pretty(&config)? + "\n"))
}

fn backup_path(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_os_string();
    name.push(BACKUP_SUFFIX);
    PathBuf::from(name)
}

fn create_private_file(path: &Path) -> Result<std::fs::File> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    Ok(options.open(path)?)
}

fn replace_config(path: &Path, contents: &[u8]) -> Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let metadata = fs::symlink_metadata(path)?;
        if !metadata.is_file() {
            bail!("Refusing to replace a non-regular config file");
        }
        let temp = path.with_extension(format!("ghost-{:016x}.tmp", rand::random::<u64>()));
        let mut file = create_private_file(&temp)?;
        let result = (|| -> Result<()> {
            file.write_all(contents)?;
            std::os::unix::fs::chown(&temp, Some(metadata.uid()), Some(metadata.gid()))?;
            file.set_permissions(metadata.permissions())?;
            file.sync_all()?;
            fs::rename(&temp, path)?;
            Ok(())
        })();
        let _ = fs::remove_file(temp);
        result
    }
    #[cfg(windows)]
    {
        // Keep the existing file's Windows ACL rather than replacing it with a new file.
        let mut file = OpenOptions::new().write(true).truncate(true).open(path)?;
        file.write_all(contents)?;
        file.sync_all()?;
        Ok(())
    }
}

fn configure_file(
    path: &Path,
    peers: &[String],
    mut restart: impl FnMut() -> Result<()>,
) -> Result<bool> {
    let original = fs::read_to_string(path).context("Cannot read Yggdrasil config")?;
    let Some(updated) = with_peers(&original, peers)? else {
        return Ok(false);
    };
    // Keep the first pre-Ghost config, including its comments and private identity.
    match create_private_file(&backup_path(path)) {
        Ok(mut backup) => {
            if let Err(error) = backup
                .write_all(original.as_bytes())
                .and_then(|_| backup.sync_all())
            {
                drop(backup);
                let _ = fs::remove_file(backup_path(path));
                return Err(error).context("Cannot write config backup");
            }
        }
        Err(error)
            if error
                .downcast_ref::<std::io::Error>()
                .is_some_and(|e| e.kind() == ErrorKind::AlreadyExists) => {}
        Err(error) => return Err(error).context("Cannot back up Yggdrasil config"),
    }
    if let Err(error) = replace_config(path, updated.as_bytes()).and_then(|_| restart()) {
        replace_config(path, original.as_bytes())
            .context("Setup failed and config rollback failed")?;
        let recovery = restart();
        bail!(
            "Peer setup failed ({error}); original config restored{}",
            if recovery.is_err() {
                ", but restarting the original service also failed"
            } else {
                ""
            }
        );
    }
    Ok(true)
}

pub(super) fn encode_peers(peers: &[String]) -> Result<String> {
    let bytes = serde_json::to_vec(peers)?;
    if bytes.len() > MAX_PAYLOAD_BYTES {
        bail!("Public peer list is too large");
    }
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

fn decode_peers(payload: &str) -> Result<Vec<String>> {
    if payload.len() > MAX_PAYLOAD_BYTES * 2 || !payload.len().is_multiple_of(2) {
        bail!("Invalid peer setup payload");
    }
    let bytes = payload
        .as_bytes()
        .chunks_exact(2)
        .map(|pair| {
            let text = std::str::from_utf8(pair)?;
            Ok(u8::from_str_radix(text, 16)?)
        })
        .collect::<Result<Vec<u8>>>()?;
    let peers: Vec<String> = serde_json::from_slice(&bytes)?;
    for peer in &peers {
        validate_peer(peer)?;
    }
    Ok(peers)
}

/// Run before initializing the terminal; the OS invokes this mode with elevated permissions.
pub(crate) fn handle_setup_command() -> Result<bool> {
    let mut args = std::env::args_os().skip(1);
    if args.next().as_deref() != Some(std::ffi::OsStr::new(SETUP_FLAG)) {
        return Ok(false);
    }
    let payload = args.next().context("Missing peer setup payload")?;
    if args.next().is_some() {
        bail!("Unexpected peer setup arguments");
    }
    let peers = decode_peers(payload.to_str().context("Invalid peer setup payload")?)?;
    configure_file(&config_path()?, &peers, setup_platform::restart_service)?;
    Ok(true)
}

#[cfg(test)]
#[path = "tests/config_tests.rs"]
mod tests;
