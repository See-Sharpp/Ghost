//! Ghost's two long-lived keys, created the first time Ghost runs and saved on this computer.
//!
//! - identity key: who you are. Friends remember you by it. Never changes.
//! - code key:     only exists to produce your 5-word code. Replaced if you change your code.
//!
//! Each key is 32 random bytes (the private half). The public half is calculated from it.

use std::sync::{Arc, Mutex};

use anyhow::{anyhow, Result};
use ed25519_dalek::SigningKey;
use rand::{rng, RngExt};

use crate::utils::five_words::Store;

const IDENTITY_SECRET: &str = "identity_secret";
const CODE_SECRET: &str = "code_secret";
const STORE_QUALIFIER: &str = "com";
const STORE_ORGANIZATION: &str = "ghost";
const STORE_APPLICATION: &str = "ghost-tui";

pub struct Identity {
    pub identity: SigningKey,
    pub code: SigningKey,
}

impl Identity {
    pub fn identity_public(&self) -> [u8; 32] {
        self.identity.verifying_key().to_bytes()
    }

    pub fn code_public(&self) -> [u8; 32] {
        self.code.verifying_key().to_bytes()
    }
}

/// The same small JSON file Ghost already uses (store.json in the app's data folder).
pub fn open_store() -> Result<Store> {
    Store::open(STORE_QUALIFIER, STORE_ORGANIZATION, STORE_APPLICATION)
}

/// Loads this computer's identity, creating both keys the very first time.
/// The result is kept in memory, so every part of the app uses the same keys.
pub fn current() -> Result<Arc<Identity>> {
    static CURRENT: Mutex<Option<Arc<Identity>>> = Mutex::new(None);

    let mut slot = CURRENT
        .lock()
        .map_err(|_| anyhow!("identity lock poisoned"))?;
    if let Some(identity) = slot.as_ref() {
        return Ok(Arc::clone(identity));
    }

    let mut store = open_store()?;
    let identity = Arc::new(Identity {
        identity: load_or_create_key(&mut store, IDENTITY_SECRET)?,
        code: load_or_create_key(&mut store, CODE_SECRET)?,
    });
    *slot = Some(Arc::clone(&identity));
    Ok(identity)
}

fn load_or_create_key(store: &mut Store, name: &str) -> Result<SigningKey> {
    if let Some(text) = store.get_as::<String>(name) {
        let secret = from_hex_32(&text).ok_or_else(|| anyhow!("saved key '{name}' is damaged"))?;
        return Ok(SigningKey::from_bytes(&secret));
    }

    // First run: 32 random bytes become the private key.
    let mut secret = [0u8; 32];
    rng().fill(&mut secret);
    store.put(name, to_hex(&secret))?;
    Ok(SigningKey::from_bytes(&secret))
}

/// Bytes -> text like "0a1b2c..." (two characters per byte), for saving in the JSON file.
pub fn to_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// The reverse of `to_hex`, for exactly 32 bytes. Returns None if the text is damaged.
pub fn from_hex_32(text: &str) -> Option<[u8; 32]> {
    let text = text.trim();
    if text.len() != 64 {
        return None;
    }
    let mut out = [0u8; 32];
    for (index, byte) in out.iter_mut().enumerate() {
        *byte = u8::from_str_radix(text.get(index * 2..index * 2 + 2)?, 16).ok()?;
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_round_trip() {
        let bytes: [u8; 32] = core::array::from_fn(|i| (i * 7) as u8);
        assert_eq!(from_hex_32(&to_hex(&bytes)), Some(bytes));
        assert_eq!(from_hex_32("not hex"), None);
    }
}
