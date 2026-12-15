use super::*;
use crate::peers::store_peers::tests::Fixture;
use ratatui::{backend::TestBackend, Terminal};

fn words() -> Vec<String> {
    ["abacus", "abdomen", "abdominal", "abide", "abiding"]
        .map(String::from)
        .to_vec()
}

fn text(screen: &mut PastConnectionsScreen, width: u16, height: u16) -> String {
    let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
    terminal.draw(|frame| render(frame, screen)).unwrap();
    terminal
        .backend()
        .buffer()
        .content
        .chunks(width as usize)
        .map(|row| row.iter().map(|cell| cell.symbol()).collect::<String>())
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn selected_peer_can_be_named_and_renamed_in_the_saved_json() {
    let fixture = Fixture::new();
    fixture.add(words(), None).unwrap();
    let mut screen = PastConnectionsScreen::new();
    screen.load(fixture.list());

    for alias in ["ALIce-1", "New Name"] {
        screen.handle_key(KeyCode::Enter);
        assert!(screen.editing);
        screen.alias_input.clear();
        for character in alias.chars() {
            screen.handle_key(KeyCode::Char(character));
        }
        screen.handle_key_with_save(KeyCode::Enter, |words, alias| fixture.modify(words, alias));
        assert!(!screen.editing);
        assert!(!screen.invalid);
        let saved = fixture.load(alias.into()).unwrap().unwrap();
        assert_eq!(saved.words, words());
        assert_eq!(saved.alias, Some(alias.to_lowercase()));
        screen.load(fixture.list());
        assert_eq!(screen.peers[0].alias, Some(alias.to_lowercase()));
    }
}

#[test]
fn duplicate_alias_can_be_corrected_without_changing_the_other_peer() {
    let fixture = Fixture::new();
    let mut other = words();
    other.reverse();
    fixture.add(other.clone(), Some("Taken".into())).unwrap();
    fixture.add(words(), None).unwrap();
    let mut screen = PastConnectionsScreen::new();
    screen.load(fixture.list());
    screen.handle_key(KeyCode::Enter);
    screen.alias_input = "TAKEN".into();
    screen.handle_key_with_save(KeyCode::Enter, |words, alias| fixture.modify(words, alias));
    assert!(screen.editing);
    assert!(screen.invalid);
    assert!(text(&mut screen, 120, 36).contains("already in use"));
    assert_eq!(fixture.load("taken".into()).unwrap().unwrap().words, other);
    assert!(fixture.list().unwrap()[1].alias.is_none());

    screen.alias_input = "available".into();
    screen.handle_key_with_save(KeyCode::Enter, |words, alias| fixture.modify(words, alias));
    assert!(!screen.editing);
    assert_eq!(
        fixture.load("available".into()).unwrap().unwrap().words,
        words()
    );
}

#[test]
fn blank_alias_is_not_saved_and_escape_cancels_before_leaving_the_page() {
    let mut screen = PastConnectionsScreen::new();
    screen.load(Ok(vec![StoredPeer {
        words: words(),
        alias: None,
        ipv6: None,
    }]));
    screen.handle_key(KeyCode::Enter);
    screen.alias_input = "  ".into();
    screen.handle_key_with_save(KeyCode::Enter, |_, _| panic!("must not save a blank alias"));
    assert!(screen.invalid);
    assert!(screen.editing);
    assert!(!screen.handle_key(KeyCode::Esc));
    assert!(!screen.editing);
    assert!(screen.peers[0].alias.is_none());
    assert!(screen.handle_key(KeyCode::Esc));
}

#[test]
fn table_shows_alias_and_code_columns_and_scrolls_to_all_stored_peers() {
    let peers = (0..100)
        .map(|id| StoredPeer {
            words: words(),
            alias: Some(format!("peer-{id:03}")),
            ipv6: None,
        })
        .collect();
    let mut screen = PastConnectionsScreen::new();
    screen.load(Ok(peers));
    let rendered = text(&mut screen, 80, 24);
    assert!(rendered.contains("PAST CONNECTIONS"));
    let header = rendered
        .lines()
        .find(|line| line.contains("5-WORD CODE"))
        .unwrap();
    assert!(header.find("ALIAS").unwrap() < header.find("5-WORD CODE").unwrap());
    assert!(rendered.contains("peer-099"));
    assert!(rendered.contains("ABACUS"));
    assert!(rendered.contains("ABIDING"));

    for _ in 0..99 {
        screen.handle_key(KeyCode::Down);
    }
    let rendered = text(&mut screen, 80, 24);
    assert!(rendered.contains("peer-000"));
    assert!(!rendered.contains("peer-099"));
}

#[test]
fn empty_error_and_editing_states_render_without_overlapping_small_terminals() {
    let mut screen = PastConnectionsScreen::new();
    assert!(text(&mut screen, 80, 24).contains("No past connections"));
    screen.load(Err(anyhow::anyhow!("bad JSON")));
    assert!(text(&mut screen, 120, 36).contains("bad JSON"));
    screen.load(Ok(vec![StoredPeer {
        words: words(),
        alias: Some("a".repeat(90)),
        ipv6: None,
    }]));
    for (width, height) in [(160, 48), (120, 36), (80, 24), (62, 14), (30, 8), (1, 1)] {
        for editing in [false, true] {
            screen.editing = editing;
            screen.alias_input = "a".repeat(ALIAS_LIMIT);
            let rendered = text(&mut screen, width, height);
            if width >= 80 {
                assert!(rendered.contains("PAST CONNECTIONS"));
                assert!(rendered.contains(if editing { " Save " } else { " Alias " }));
            }
        }
    }
}
