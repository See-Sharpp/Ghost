use super::*;

struct Fixture {
    directory: PathBuf,
    path: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        let directory =
            std::env::temp_dir().join(format!("ghost-peer-tests-{:016x}", rand::random::<u64>()));
        fs::create_dir(&directory).unwrap();
        let path = directory.join("peers.json");
        Self { directory, path }
    }

    fn seed(&self, count: usize) {
        let peers: Vec<_> = (0..count).map(|id| peer(id, None)).collect();
        fs::write(&self.path, serde_json::to_vec(&peers).unwrap()).unwrap();
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.directory);
    }
}

fn peer(id: usize, alias: Option<&str>) -> StoredPeer {
    StoredPeer::new(
        vec![
            format!("peer-{id}"),
            "two".into(),
            "three".into(),
            "four".into(),
            "five".into(),
        ],
        alias.map(String::from),
    )
}

#[test]
fn creates_missing_file_and_preserves_existing_peers_and_optional_aliases() {
    let fixture = Fixture::new();
    assert!(!fixture.path.exists());

    StoredPeer::store_peer_at(&fixture.path, peer(0, Some("Alice"))).unwrap();
    StoredPeer::store_peer_at(&fixture.path, peer(1, None)).unwrap();

    let saved: serde_json::Value =
        serde_json::from_slice(&fs::read(&fixture.path).unwrap()).unwrap();
    assert_eq!(
        saved,
        serde_json::json!([
            {
                "words": ["peer-0", "two", "three", "four", "five"],
                "alias": "Alice"
            },
            {
                "words": ["peer-1", "two", "three", "four", "five"],
                "alias": null
            }
        ])
    );
}

#[test]
fn duplicate_words_do_not_add_a_record_or_replace_the_original_alias() {
    let fixture = Fixture::new();
    StoredPeer::store_peer_at(&fixture.path, peer(0, Some("Alice"))).unwrap();
    StoredPeer::store_peer_at(&fixture.path, peer(1, Some("Bob"))).unwrap();
    let before = fs::read(&fixture.path).unwrap();

    StoredPeer::store_peer_at(&fixture.path, peer(0, Some("Another name"))).unwrap();

    assert_eq!(fs::read(&fixture.path).unwrap(), before);
}

#[test]
fn same_words_in_a_different_order_are_not_duplicates() {
    let fixture = Fixture::new();
    StoredPeer::store_peer_at(&fixture.path, peer(0, None)).unwrap();
    let mut reordered = peer(0, None);
    reordered.words.swap(0, 1);

    StoredPeer::store_peer_at(&fixture.path, reordered).unwrap();

    let peers = StoredPeer::get_peers(&fixture.path).unwrap();
    assert_eq!(peers.len(), 2);
    assert_ne!(peers[0].words, peers[1].words);
}

#[test]
fn adding_a_new_peer_at_capacity_removes_only_the_oldest() {
    let fixture = Fixture::new();
    fixture.seed(100);

    StoredPeer::store_peer_at(&fixture.path, peer(100, Some("Newest"))).unwrap();

    let peers = StoredPeer::get_peers(&fixture.path).unwrap();
    assert_eq!(peers.len(), 100);
    for (saved, id) in peers.iter().zip(1..=100) {
        assert_eq!(saved.words, peer(id, None).words);
    }
    assert_eq!(peers.last().unwrap().alias.as_deref(), Some("Newest"));
}

#[test]
fn duplicate_at_capacity_does_not_evict_any_peer() {
    let fixture = Fixture::new();
    fixture.seed(100);
    let before = fs::read(&fixture.path).unwrap();

    StoredPeer::store_peer_at(&fixture.path, peer(50, Some("Duplicate"))).unwrap();

    assert_eq!(fs::read(&fixture.path).unwrap(), before);
}

#[test]
fn malformed_existing_json_returns_an_error_without_overwriting_data() {
    let fixture = Fixture::new();
    for contents in [
        "not json",
        r#"{"words":["not","an","array","of","peers"]}"#,
        r#"[{"alias":"missing words"}]"#,
    ] {
        fs::write(&fixture.path, contents).unwrap();

        assert!(StoredPeer::store_peer_at(&fixture.path, peer(0, None)).is_err());
        assert_eq!(fs::read_to_string(&fixture.path).unwrap(), contents);
    }
}
