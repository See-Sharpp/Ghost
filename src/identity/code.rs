//! Turning a code key into 5 words, and reading 5 words that someone typed.
//!
//! code key (public, 32 bytes)
//!   -> Argon2id (slow and memory-heavy on purpose, so fake codes are too expensive to search for)
//!   -> first 16 bytes read as one big number
//!   -> written in "base 7776": each digit picks one word from the EFF list
//!
//! EVERY constant in this file must stay the same in every copy of Ghost.
//! If any of them changes, everyone's code changes. That's why the labels end in "-v1".

use std::sync::{Mutex, OnceLock};

use anyhow::{anyhow, bail, Result};
use argon2::{Algorithm, Argon2, Params, Version};
use ed25519_dalek::SigningKey;
use sha2::{Digest, Sha256};

use super::keys;

pub const WORD_COUNT: usize = 5;
const EXPECTED_LIST_LEN: usize = 7776;

const CODE_LABEL: &[u8] = b"ghost-code-v1";
const ARGON2_MEMORY_KIB: u32 = 64 * 1024; // 64 MB
const ARGON2_PASSES: u32 = 3;
const ARGON2_LANES: u32 = 1;

const WORD_KEY_LABEL: &[u8] = b"ghost-word-key-v1";

const SAVED_WORDS: &str = "code_words_v1";
const SAVED_WORDS_FOR: &str = "code_words_v1_for";
const WORD_LIST_SOURCE: &str = include_str!("../utils/eff_large_wordlist.txt");
const SCRAMBLED_BYTES: usize = 32;
const FINGERPRINT_BYTES: usize = 16;

/// The EFF long word list (7776 words), built into the program.
/// Each line of the file looks like "11111<tab>abacus"; we keep the word.
pub fn word_list() -> &'static [&'static str] {
    static LIST: OnceLock<Vec<&'static str>> = OnceLock::new();
    LIST.get_or_init(|| {
        WORD_LIST_SOURCE
            .lines()
            .filter_map(|line| line.split_whitespace().last())
            .collect()
    })
}

/// The 5 words for a code key. Takes about a second (that's deliberate).
pub fn code_words(code_public: &[u8; 32]) -> Result<Vec<String>> {
    let list = word_list();
    if list.len() != EXPECTED_LIST_LEN {
        bail!(
            "word list has {} words, expected {EXPECTED_LIST_LEN}",
            list.len()
        );
    }

    // 1. The slow scramble.
    let params = Params::new(
        ARGON2_MEMORY_KIB,
        ARGON2_PASSES,
        ARGON2_LANES,
        Some(SCRAMBLED_BYTES),
    )
    .map_err(|error| anyhow!("argon2 settings: {error}"))?;
    let argon2 = Argon2::new(Algorithm::Argon2id, Version::V0x13, params);
    let mut scrambled = [0u8; SCRAMBLED_BYTES];
    argon2
        .hash_password_into(code_public, CODE_LABEL, &mut scrambled)
        .map_err(|error| anyhow!("argon2: {error}"))?;

    // 2. First 16 bytes -> one big number.
    let mut first_16 = [0u8; FINGERPRINT_BYTES];
    first_16.copy_from_slice(&scrambled[..FINGERPRINT_BYTES]);
    let mut number = u128::from_be_bytes(first_16);

    // 3. Divide by 7776 five times; each remainder picks a word.
    let base = list.len() as u128;
    let mut words = Vec::with_capacity(WORD_COUNT);
    for _ in 0..WORD_COUNT {
        words.push(list[(number % base) as usize].to_string());
        number /= base;
    }
    Ok(words)
}

/// This computer's own 5 words. Calculated once, then remembered (in memory and on disk)
/// so Ghost doesn't redo the slow scramble on every start.
pub fn my_words() -> Result<Vec<String>> {
    static CACHE: Mutex<Option<Vec<String>>> = Mutex::new(None);

    let mut cache = CACHE
        .lock()
        .map_err(|_| anyhow!("code cache lock poisoned"))?;
    if let Some(words) = cache.as_ref() {
        return Ok(words.clone());
    }

    let identity = keys::current()?;
    let code_public = identity.code_public();
    let code_hex = keys::to_hex(&code_public);
    let mut store = keys::open_store()?;

    // Saved words are only trusted if they were made from THIS code key.
    let saved_for = store.get_as::<String>(SAVED_WORDS_FOR);
    let saved = store.get_as::<Vec<String>>(SAVED_WORDS);
    let words = match (saved_for, saved) {
        (Some(for_key), Some(words)) if for_key == code_hex && words.len() == WORD_COUNT => words,
        _ => {
            let words = code_words(&code_public)?;
            store.put(SAVED_WORDS, &words)?;
            store.put(SAVED_WORDS_FOR, &code_hex)?;
            words
        }
    };

    *cache = Some(words.clone());
    Ok(words)
}

/// Reads what someone typed. Accepts any capitals and extra spaces or commas,
/// e.g. "Velvet  ORBIT, candle mango river". Returns None unless it's exactly
/// 5 words that are all in the list. Word order matters.
pub fn parse_code(input: &str) -> Option<Vec<String>> {
    let words: Vec<String> = input
        .split(|c: char| c.is_whitespace() || c == ',')
        .filter(|word| !word.is_empty())
        .map(|word| word.to_lowercase())
        .collect();
    if words.len() != WORD_COUNT {
        return None;
    }
    let list = word_list();
    if words.iter().all(|word| list.contains(&word.as_str())) {
        Some(words)
    } else {
        None
    }
}

/// The "word key": a signing key anyone can calculate from the 5 words.
/// It decides WHERE note 1 lives on the DHT. It is never saved anywhere.
pub fn word_key(words: &[String]) -> SigningKey {
    let mut hasher = Sha256::new();
    hasher.update(WORD_KEY_LABEL);
    hasher.update(words.join(" ").as_bytes());
    let digest = hasher.finalize();
    let mut seed = [0u8; 32];
    seed.copy_from_slice(digest.as_slice());
    SigningKey::from_bytes(&seed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn word_list_is_the_eff_long_list() {
        let list = word_list();
        assert_eq!(list.len(), EXPECTED_LIST_LEN);
        assert_eq!(list[0], "abacus");
        assert_eq!(list[list.len() - 1], "zoom");
    }

    #[test]
    fn same_key_always_gives_same_five_words() {
        let key = [42u8; 32];
        let first = code_words(&key).unwrap();
        let second = code_words(&key).unwrap();
        assert_eq!(first, second);
        assert_eq!(first.len(), WORD_COUNT);
        assert!(first
            .iter()
            .all(|word| word_list().contains(&word.as_str())));
        assert_ne!(first, code_words(&[43u8; 32]).unwrap());
    }

    #[test]
    fn parse_code_tidies_input_and_rejects_bad_codes() {
        assert_eq!(
            parse_code("  Abacus, ZOOM abacus  zoom abacus "),
            Some(
                vec!["abacus", "zoom", "abacus", "zoom", "abacus"]
                    .into_iter()
                    .map(String::from)
                    .collect()
            )
        );
        assert_eq!(parse_code("abacus zoom abacus zoom"), None); // only 4 words
        assert_eq!(parse_code("abacus zoom abacus zoom notaword"), None);
        assert_eq!(parse_code("::1"), None);
    }

    #[test]
    fn word_key_depends_only_on_the_words() {
        let a = parse_code("abacus zoom abacus zoom abacus").unwrap();
        let b = parse_code("ABACUS zoom abacus zoom abacus").unwrap();
        let c = parse_code("zoom abacus abacus zoom abacus").unwrap();
        assert_eq!(word_key(&a).to_bytes(), word_key(&b).to_bytes());
        assert_ne!(word_key(&a).to_bytes(), word_key(&c).to_bytes());
    }
}
