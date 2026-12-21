//! Publishing your notes on the BitTorrent DHT, keeping them alive, and looking up a code.
//!
//! Note 1 lives at the spot calculated from the 5 words (the "word key").
//!   It is written with the maximum seq, so the first copy on each node can never be replaced.
//! Note 2 lives at the spot calculated from your identity key, signed by it, so only you can write it.

// mainline's simple blocking functions are marked deprecated in favour of its async version.
// They work fine; we always call them from background threads, never the UI thread.
#![allow(deprecated)]

use std::net::Ipv6Addr;
use std::sync::{mpsc, Mutex};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{anyhow, bail, Result};
use mainline::{Dht, MutableItem};

use super::code;
use super::keys::{self, Identity};
use super::notes::{self, CodeClaim, NOTE1_SALT, NOTE2_SALT};
use crate::connectivity::hybrid_connection::init_connection;

/// How often our notes are re-sent (the DHT spec asks for at least once an hour).
pub const REFRESH_EVERY: Duration = Duration::from_secs(30 * 60);
/// How soon to try again after publishing failed (e.g. Yggdrasil not ready yet).
const RETRY_AFTER_FAILURE: Duration = Duration::from_secs(60);
/// A lookup that finds nothing is usually a network hiccup, so try a few times.
const LOOKUP_ATTEMPTS: usize = 3;
/// Each fingerprint check costs ~1 second, so don't let junk notes waste too many.
const MAX_CANDIDATES: usize = 8;
const LOOKUP_RETRY_DELAY: Duration = Duration::from_secs(2);

/// One DHT connection shared by the whole app.
pub fn shared_dht() -> Result<Dht> {
    static SHARED: Mutex<Option<Dht>> = Mutex::new(None);

    let mut slot = SHARED.lock().map_err(|_| anyhow!("dht lock poisoned"))?;
    if let Some(dht) = slot.as_ref() {
        return Ok(dht.clone());
    }
    let dht = Dht::client()?;
    if !dht.bootstrapped() {
        bail!("couldn't reach the DHT (is the internet connection working?)");
    }
    *slot = Some(dht.clone());
    Ok(dht)
}

/// Build both notes. Note 1 never changes for a given code; note 2 changes if our address does.
fn build_notes(me: &Identity, words: &[String], address: Ipv6Addr) -> (MutableItem, MutableItem) {
    let claim = CodeClaim::create(me);
    let note1 = MutableItem::new(
        code::word_key(words),
        &claim.to_bytes(),
        i64::MAX,
        Some(NOTE1_SALT),
    );
    let note2 = MutableItem::new(
        me.identity.clone(),
        &notes::address_to_note(address),
        now_seq(),
        Some(NOTE2_SALT),
    );
    (note1, note2)
}

fn now_seq() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs() as i64)
        .unwrap_or(1)
}

fn local_address() -> Result<Ipv6Addr> {
    let text = init_connection::get_ipv6().map_err(|error| anyhow!("{error}"))?;
    Ok(text.trim().parse::<Ipv6Addr>()?)
}

/// Starts a background thread that publishes our notes now and re-sends them every 30 minutes.
/// Short status messages ("code online", errors) are sent back for the home screen.
pub fn start_publisher(status: mpsc::Sender<String>) {
    thread::spawn(move || {
        if let Err(error) = publish_forever(&status) {
            let _ = status.send(format!("code offline: {error}"));
        }
    });
}

fn publish_forever(status: &mpsc::Sender<String>) -> Result<()> {
    let me = keys::current()?;
    let words = code::my_words()?;
    let _ = status.send("putting your code online...".into());
    let dht = shared_dht()?;

    // What we last published, so refreshes re-send the exact same notes.
    let mut published: Option<(Ipv6Addr, MutableItem, MutableItem)> = None;

    loop {
        let wait = match local_address() {
            Ok(address) => {
                let (note1, note2) = match &published {
                    Some((last, note1, note2)) if *last == address => {
                        (note1.clone(), note2.clone())
                    }
                    _ => build_notes(&me, &words, address),
                };
                let note1_result = dht.put_mutable(note1.clone(), None);
                let note2_result = dht.put_mutable(note2.clone(), None);
                published = Some((address, note1, note2));

                match (note1_result, note2_result) {
                    (Ok(_), Ok(_)) => {
                        let _ = status.send("code online".into());
                        REFRESH_EVERY
                    }
                    (Err(error), Ok(_)) => {
                        // Usually fine (e.g. nodes already hold this exact note), but show it.
                        let _ = status.send(format!("code online (note 1: {error:?})"));
                        REFRESH_EVERY
                    }
                    (_, Err(error)) => {
                        let _ = status.send(format!("couldn't publish your address: {error:?}"));
                        RETRY_AFTER_FAILURE
                    }
                }
            }
            Err(error) => {
                let _ = status.send(format!("code offline: {error}"));
                RETRY_AFTER_FAILURE
            }
        };
        thread::sleep(wait);
    }
}

/// What a successful lookup gives you.
pub struct Found {
    pub identity_public: [u8; 32],
    pub address: Ipv6Addr,
}

/// Turns 5 words into the owner's identity and current address.
/// Blocking (can take several seconds): call it from a background thread.
pub fn lookup_code(words: &[String]) -> Result<Found> {
    let dht = shared_dht()?;
    let word_public = code::word_key(words).verifying_key().to_bytes();

    let mut checked: Vec<[u8; 32]> = Vec::new();
    let mut owner: Option<[u8; 32]> = None;

    for attempt in 0..LOOKUP_ATTEMPTS {
        if attempt > 0 {
            thread::sleep(LOOKUP_RETRY_DELAY);
        }

        // Step 1: note 1 -> which identity owns this code.
        if owner.is_none() {
            owner = find_owner(&dht, &word_public, words, &mut checked)?;
        }

        // Step 2: note 2 -> that identity's current address.
        if let Some(identity_public) = owner {
            if let Some(note2) = dht.get_mutable_most_recent(&identity_public, Some(NOTE2_SALT)) {
                if let Some(address) = notes::address_from_note(note2.value()) {
                    return Ok(Found {
                        identity_public,
                        address,
                    });
                }
            }
        }
    }

    match owner {
        Some(_) => {
            bail!("found who owns that code, but not their current address (are they online?)")
        }
        None => bail!("nobody found with that code (check the words, or they may be offline)"),
    }
}

/// Reads every copy of note 1 and finds the one that passes BOTH checks:
///   1. binding:     the code key really says "I belong to this identity"   (cheap)
///   2. fingerprint: that code key really produces the words that were typed (slow, ~1 second)
///
/// Copies are checked MOST COMMON FIRST. The real owner wrote first, so their note sits on most
/// nodes (in our tests A held 2-3x as many nodes as C). That way a flood of junk can't make us
/// give up before we reach the real one: usually the very first candidate is the real owner.
fn find_owner(
    dht: &Dht,
    word_public: &[u8; 32],
    words: &[String],
    checked: &mut Vec<[u8; 32]>,
) -> Result<Option<[u8; 32]>> {
    // 1. Collect every copy, counting how many nodes hold each distinct claim.
    let mut candidates: Vec<(CodeClaim, usize)> = Vec::new();
    for item in dht.get_mutable(word_public, Some(NOTE1_SALT), None) {
        let Some(claim) = CodeClaim::from_bytes(item.value()) else {
            continue; // not even the right shape: junk
        };
        match candidates.iter_mut().find(|(known, _)| *known == claim) {
            Some((_, copies)) => *copies += 1,
            None => candidates.push((claim, 1)),
        }
    }

    // 2. Most widely held first.
    candidates.sort_by_key(|c| std::cmp::Reverse(c.1));

    // 3. Cheap check first; only claims that pass it get the slow fingerprint check.
    let mut slow_checks = 0;
    for (claim, _copies) in candidates {
        if checked.contains(&claim.code_public) || !claim.binding_is_valid() {
            continue; // already ruled out, or a fake binding
        }
        if slow_checks >= MAX_CANDIDATES {
            break;
        }
        slow_checks += 1;
        checked.push(claim.code_public);
        if code::code_words(&claim.code_public)?.as_slice() == words {
            return Ok(Some(claim.identity_public));
        }
    }
    Ok(None)
}
