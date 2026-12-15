use super::*;
use std::cell::Cell;

const PEER: &str = "tls://example.org:443";
const EMPTY_CONFIG: &str = r#"{
    # Keep the identity, even when adding public peers.
    PrivateKey: "test-private-key"
    Peers: []
    InterfacePeers: {}
    IfName: "auto"
    IfMTU: 65535
    UnknownSetting: { Enabled: true }
}"#;

struct Fixture {
    directory: PathBuf,
    path: PathBuf,
}

impl Fixture {
    fn new(contents: &str) -> Self {
        let directory =
            std::env::temp_dir().join(format!("ghost-config-{:016x}", rand::random::<u64>()));
        fs::create_dir(&directory).unwrap();
        let path = directory.join("yggdrasil.conf");
        fs::write(&path, contents).unwrap();
        Self { directory, path }
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.directory);
    }
}

#[test]
fn adds_deduplicated_peers_without_changing_identity_or_other_settings() {
    let updated = with_peers(EMPTY_CONFIG, &[PEER.into(), PEER.into()])
        .unwrap()
        .unwrap();
    let original = parse_config(EMPTY_CONFIG).unwrap();
    let mut parsed = parse_config(&updated).unwrap();
    assert_eq!(parsed["Peers"], serde_json::json!([PEER]));
    parsed["Peers"] = original["Peers"].clone();
    assert_eq!(parsed, original);
    assert!(with_peers(&updated, &[PEER.into()]).unwrap().is_none());
}

#[test]
fn leaves_existing_global_or_interface_peers_untouched() {
    for contents in [
        r#"{"Peers":["tcp://existing.example:1234"],"PrivateKey":"keep"}"#,
        r#"{"Peers":[],"InterfacePeers":{"eth0":["tls://existing.example:443"]}}"#,
    ] {
        let fixture = Fixture::new(contents);
        assert!(
            !configure_file(&fixture.path, &[PEER.into()], || panic!("must not restart")).unwrap()
        );
        assert_eq!(fs::read_to_string(&fixture.path).unwrap(), contents);
        assert!(!backup_path(&fixture.path).exists());
    }
}

#[test]
fn missing_peers_are_added_but_malformed_config_and_bad_input_are_rejected() {
    assert!(with_peers(r#"{"PrivateKey":"keep"}"#, &[PEER.into()])
        .unwrap()
        .is_some());
    for contents in [
        "not a config",
        "[]",
        r#"{"Peers":"not an array"}"#,
        r#"{"Peers":[7]}"#,
        r#"{"InterfacePeers":{"eth0":"bad"}}"#,
    ] {
        let fixture = Fixture::new(contents);
        assert!(
            configure_file(&fixture.path, &[PEER.into()], || panic!("must not restart")).is_err()
        );
        assert_eq!(fs::read_to_string(&fixture.path).unwrap(), contents);
        assert!(!backup_path(&fixture.path).exists());
    }
    assert!(with_peers(EMPTY_CONFIG, &[]).is_err());
    assert!(with_peers(EMPTY_CONFIG, &["file:///etc/passwd".into()]).is_err());
}

#[test]
fn writes_backup_before_restarting_and_preserves_original_backup_on_retry() {
    let fixture = Fixture::new(EMPTY_CONFIG);
    let restarts = Cell::new(0);
    assert!(configure_file(&fixture.path, &[PEER.into()], || {
        assert_eq!(
            fs::read_to_string(backup_path(&fixture.path))?,
            EMPTY_CONFIG
        );
        assert!(has_peers(&parse_config(&fs::read_to_string(
            &fixture.path
        )?)?)?);
        restarts.set(restarts.get() + 1);
        Ok(())
    })
    .unwrap());
    assert_eq!(restarts.get(), 1);
    assert!(!configure_file(&fixture.path, &[PEER.into()], || panic!("must not restart")).unwrap());
    fs::write(&fixture.path, r#"{"Peers":[]}"#).unwrap();
    configure_file(&fixture.path, &[PEER.into()], || Ok(())).unwrap();
    assert_eq!(
        fs::read_to_string(backup_path(&fixture.path)).unwrap(),
        EMPTY_CONFIG
    );
}

#[test]
fn failed_restart_restores_original_config_and_attempts_service_recovery() {
    let fixture = Fixture::new(EMPTY_CONFIG);
    let restarts = Cell::new(0);
    let error = configure_file(&fixture.path, &[PEER.into()], || {
        restarts.set(restarts.get() + 1);
        if restarts.get() == 1 {
            bail!("simulated restart failure");
        }
        assert_eq!(fs::read_to_string(&fixture.path)?, EMPTY_CONFIG);
        Ok(())
    })
    .unwrap_err();
    assert!(error.to_string().contains("original config restored"));
    assert_eq!(restarts.get(), 2);
    assert_eq!(fs::read_to_string(&fixture.path).unwrap(), EMPTY_CONFIG);
}

#[test]
fn round_trips_safe_elevation_payload_and_rejects_malformed_input() {
    let peers = vec![PEER.into(), "tls://[2001:db8::1]:1234".into()];
    let encoded = encode_peers(&peers).unwrap();
    assert!(encoded.chars().all(|c| c.is_ascii_hexdigit()));
    assert_eq!(decode_peers(&encoded).unwrap(), peers);
    for payload in ["a", "zz", "5b315d", "2428746f756368202f746d702f7829"] {
        assert!(decode_peers(payload).is_err());
    }
    assert!(decode_peers(&"00".repeat(MAX_PAYLOAD_BYTES + 1)).is_err());
}

#[cfg(unix)]
#[test]
fn preserves_config_permissions_and_keeps_backup_private() {
    use std::os::unix::fs::PermissionsExt;
    let fixture = Fixture::new(EMPTY_CONFIG);
    fs::set_permissions(&fixture.path, fs::Permissions::from_mode(0o640)).unwrap();
    let original = fs::metadata(&fixture.path).unwrap();
    configure_file(&fixture.path, &[PEER.into()], || Ok(())).unwrap();
    let updated = fs::metadata(&fixture.path).unwrap();
    assert_eq!(updated.permissions().mode(), original.permissions().mode());
    assert_eq!(
        fs::metadata(backup_path(&fixture.path))
            .unwrap()
            .permissions()
            .mode()
            & 0o777,
        0o600
    );
    assert_eq!(fs::read_dir(&fixture.directory).unwrap().count(), 2);
}

#[cfg(unix)]
#[test]
fn refuses_to_replace_symlinked_config() {
    use std::os::unix::fs::symlink;
    let fixture = Fixture::new(EMPTY_CONFIG);
    let link = fixture.directory.join("linked.conf");
    symlink(&fixture.path, &link).unwrap();
    assert!(replace_config(&link, b"changed").is_err());
    assert_eq!(fs::read_to_string(&fixture.path).unwrap(), EMPTY_CONFIG);
}

#[tokio::test]
#[ignore = "requires internet and Yggdrasil; never reads system config or starts a service"]
async fn generated_config_with_added_peers_is_accepted_by_yggdrasil() {
    use std::process::{Command, Stdio};
    let peers = super::super::peer_list::get_peer_list().await.unwrap();
    assert!(!peers.is_empty());
    let peers = decode_peers(&encode_peers(&peers).unwrap()).unwrap();
    let generated = Command::new("yggdrasil")
        .args(["-genconf", "-json"])
        .output()
        .unwrap();
    assert!(generated.status.success());
    let contents = String::from_utf8(generated.stdout).unwrap();
    let original = parse_config(&contents).unwrap();
    let updated = with_peers(&contents, &peers).unwrap().unwrap();
    let mut child = Command::new("yggdrasil")
        .args(["-useconf", "-normaliseconf", "-json"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(updated.as_bytes())
        .unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(
        output.status.success(),
        "Yggdrasil rejected the updated config"
    );
    let parsed = parse_config(std::str::from_utf8(&output.stdout).unwrap()).unwrap();
    assert_eq!(parsed["PrivateKey"], original["PrivateKey"]);
    assert_eq!(parsed["Peers"], serde_json::json!(peers));
}
