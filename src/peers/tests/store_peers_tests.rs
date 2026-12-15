use super::*;

pub(crate) struct Fixture {
    directory: PathBuf,
    path: PathBuf,
}

impl Fixture {
    pub(crate) fn new() -> Self {
        let directory =
            std::env::temp_dir().join(format!("ghost-peer-tests-{:016x}", rand::random::<u64>()));
        fs::create_dir(&directory).unwrap();
        let path = directory.join("peers.json");
        Self { directory, path }
    }

    pub(crate) fn add(&self, words: Vec<String>, alias: Option<String>) -> Result<()> {
        StoredPeer::store_peer_at(&self.path, StoredPeer::new(words, alias, None))
    }

    pub(crate) fn add_with_ipv6(
        &self,
        words: Vec<String>,
        alias: Option<String>,
        ipv6: Ipv6Addr,
    ) -> Result<()> {
        StoredPeer::store_peer_at(&self.path, StoredPeer::new(words, alias, Some(ipv6)))
    }

    pub(crate) fn modify(&self, words: Vec<String>, alias: String) -> Result<String> {
        StoredPeer::replace_peer_at(&self.path, StoredPeer::new(words, Some(alias), None))
    }

    pub(crate) fn list(&self) -> Result<Vec<StoredPeer>> {
        StoredPeer::get_peers(&self.path)
    }

    pub(crate) fn load(&self, alias: String) -> Result<Option<StoredPeer>> {
        let alias = alias.to_lowercase();
        Ok(self
            .list()?
            .into_iter()
            .find(|peer| peer.alias.as_deref() == Some(alias.as_str())))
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
        None,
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
                "alias": "alice",
                "ipv6": null
            },
            {
                "words": ["peer-1", "two", "three", "four", "five"],
                "alias": null,
                "ipv6": null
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
fn aliases_cannot_be_reused_by_another_peer_on_add_or_rename() {
    let fixture = Fixture::new();
    StoredPeer::store_peer_at(&fixture.path, peer(0, Some("Alice"))).unwrap();
    StoredPeer::store_peer_at(&fixture.path, peer(1, Some("Bob"))).unwrap();
    StoredPeer::store_peer_at(&fixture.path, peer(2, None)).unwrap();
    StoredPeer::store_peer_at(&fixture.path, peer(3, None)).unwrap();
    let before = fs::read(&fixture.path).unwrap();

    let error = StoredPeer::store_peer_at(&fixture.path, peer(4, Some("Alice"))).unwrap_err();
    assert!(error.to_string().contains("already in use"));
    for (id, alias) in [(1, "ALICE"), (2, "aLiCe")] {
        let error = StoredPeer::replace_peer_at(&fixture.path, peer(id, Some(alias))).unwrap_err();
        assert!(error.to_string().contains("already in use"));
    }
    assert_eq!(fs::read(&fixture.path).unwrap(), before);
}

#[test]
fn alias_changes_persist_allow_the_same_owner_and_release_the_old_name() {
    let fixture = Fixture::new();
    StoredPeer::store_peer_at(&fixture.path, peer(0, None)).unwrap();
    StoredPeer::store_peer_at(&fixture.path, peer(1, None)).unwrap();

    for alias in ["Alice", "Alice", "Alicia"] {
        StoredPeer::replace_peer_at(&fixture.path, peer(0, Some(alias))).unwrap();
        let peers = StoredPeer::get_peers(&fixture.path).unwrap();
        assert_eq!(peers[0].words, peer(0, None).words);
        assert_eq!(peers[0].alias, Some(alias.to_lowercase()));
    }
    StoredPeer::store_peer_at(&fixture.path, peer(2, Some("Alice"))).unwrap();
    let peers = StoredPeer::get_peers(&fixture.path).unwrap();
    assert_eq!(peers.len(), 3);
    assert!(peers[1].alias.is_none());
    assert_eq!(peers[2].words, peer(2, None).words);
    assert_eq!(peers[2].alias.as_deref(), Some("alice"));
}

#[test]
fn renaming_a_missing_peer_returns_an_error_without_changing_storage() {
    let fixture = Fixture::new();
    StoredPeer::store_peer_at(&fixture.path, peer(0, Some("Alice"))).unwrap();
    let before = fs::read(&fixture.path).unwrap();

    let error = StoredPeer::replace_peer_at(&fixture.path, peer(1, Some("Bob"))).unwrap_err();
    assert!(error.to_string().contains("Peer not found"));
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
    assert_eq!(peers.last().unwrap().alias.as_deref(), Some("newest"));
}

#[test]
fn duplicate_at_capacity_does_not_evict_any_peer() {
    let fixture = Fixture::new();
    fixture.seed(100);
    let before = fs::read(&fixture.path).unwrap();

    StoredPeer::store_peer_at(&fixture.path, peer(50, Some("Duplicate"))).unwrap();

    assert_eq!(fs::read(&fixture.path).unwrap(), before);

    let ipv6 = "200:abcd::50".parse().unwrap();
    fixture
        .add_with_ipv6(peer(50, None).words, None, ipv6)
        .unwrap();
    let peers = fixture.list().unwrap();
    assert_eq!(peers.len(), 100);
    for (saved, id) in peers.iter().zip(0..100) {
        assert_eq!(saved.words, peer(id, None).words);
    }
    assert_eq!(peers[50].ipv6, Some(ipv6));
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

#[test]
fn saves_lowercase_and_reconnects_without_losing_the_alias() {
    let fixture = Fixture::new();
    let words = vec!["ABACUS", "ABDOMEN", "ABDOMINAL", "ABIDE", "ABIDING"]
        .into_iter()
        .map(String::from)
        .collect::<Vec<_>>();
    fixture.add(words.clone(), Some("MiXeD".into())).unwrap();
    fixture.add(words, None).unwrap();

    let saved: serde_json::Value =
        serde_json::from_slice(&fs::read(&fixture.path).unwrap()).unwrap();
    assert_eq!(saved.as_array().unwrap().len(), 1);
    assert_eq!(saved[0]["alias"], "mixed");
    assert_eq!(
        saved[0]["words"],
        serde_json::json!(["abacus", "abdomen", "abdominal", "abide", "abiding"])
    );
    assert!(fixture.load("MIXED".into()).unwrap().is_some());
}

#[test]
fn existing_mixed_case_records_are_normalized_on_read_and_next_write() {
    let fixture = Fixture::new();
    fs::write(
        &fixture.path,
        r#"[{"words":["ABACUS","ABDOMEN","ABDOMINAL","ABIDE","ABIDING"],"alias":"Alice"}]"#,
    )
    .unwrap();
    assert!(fixture.load("ALICE".into()).unwrap().is_some());
    fixture.add(peer(1, None).words, None).unwrap();
    let saved = fs::read_to_string(&fixture.path).unwrap();
    assert_eq!(saved, saved.to_lowercase());
}

#[test]
fn ipv6_is_saved_refreshed_on_reconnect_and_preserved_when_renaming() {
    let fixture = Fixture::new();
    let words = peer(0, None).words;
    let ipv6 = "200:ABCD::1".parse().unwrap();
    fixture
        .add_with_ipv6(words.clone(), Some("Friend".into()), ipv6)
        .unwrap();
    let saved: serde_json::Value =
        serde_json::from_slice(&fs::read(&fixture.path).unwrap()).unwrap();
    assert_eq!(saved[0]["ipv6"], "200:abcd::1");

    let updated = "200:abcd::2".parse().unwrap();
    fixture.add_with_ipv6(words.clone(), None, updated).unwrap();
    let peers = fixture.list().unwrap();
    assert_eq!(peers.len(), 1);
    assert_eq!(peers[0].alias.as_deref(), Some("friend"));
    assert_eq!(peers[0].ipv6, Some(updated));

    fixture.modify(words, "Renamed".into()).unwrap();
    assert_eq!(
        fixture.load("RENAMED".into()).unwrap().unwrap().ipv6,
        Some(updated)
    );
}

#[test]
fn old_records_without_ipv6_are_enriched_after_connecting() {
    let fixture = Fixture::new();
    fs::write(
        &fixture.path,
        r#"[{"words":["ABACUS","ABDOMEN","ABDOMINAL","ABIDE","ABIDING"],"alias":"Alice"}]"#,
    )
    .unwrap();
    let peer = fixture.load("ALICE".into()).unwrap().unwrap();
    assert!(peer.ipv6.is_none());
    let ipv6 = "200:abcd::1".parse().unwrap();
    fixture.add_with_ipv6(peer.words, None, ipv6).unwrap();
    let peer = fixture.load("alice".into()).unwrap().unwrap();
    assert_eq!(peer.ipv6, Some(ipv6));
    assert_eq!(fixture.list().unwrap().len(), 1);
}
