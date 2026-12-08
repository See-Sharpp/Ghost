use aead::{AeadCore, OsRng};
use chacha20poly1305::aead::Aead;
use chacha20poly1305::{ChaCha20Poly1305, KeyInit};
use hkdf::Hkdf;
use rand::{rng, RngExt};
use sha2::Sha256;
use x25519_dalek::{EphemeralSecret, PublicKey};

pub(crate) const NONCE_BYTES: usize = 12;
pub(crate) const TAG_BYTES: usize = 16;
const KEY_DERIVATION_LABEL: &[u8] = b"ghost-dek-encryption";

pub fn generate_secret() -> (EphemeralSecret, PublicKey) {
    let mut random = rng();
    let secret_key = EphemeralSecret::random_from_rng(&mut random);
    let public_key = PublicKey::from(&secret_key);

    (secret_key, public_key)
}

pub fn generate_shared_secret(my_secret: EphemeralSecret, public_key: &PublicKey) -> [u8; 32] {
    let shared_secret = my_secret.diffie_hellman(public_key);
    shared_secret.to_bytes()
}

pub fn generate_symmetric_key() -> [u8; 32] {
    let mut symmetric_key = [0u8; 32];
    rng().fill(&mut symmetric_key);
    symmetric_key
}

pub fn derive_encryption_key(shared_secret: [u8; 32]) -> [u8; 32] {
    let hk = Hkdf::<Sha256>::new(None, &shared_secret);

    let mut key = [0u8; 32];
    hk.expand(KEY_DERIVATION_LABEL, &mut key)
        .expect("32 byte is a valid HKDF output length");
    key
}

// Vec<u8> -> resultant encrypted key and [u8; 12] is for nonce
pub fn encrypt_symmetric_key(
    shared_secret: [u8; 32],
    symmetric_key: [u8; 32],
) -> Result<(Vec<u8>, [u8; NONCE_BYTES]), chacha20poly1305::aead::Error> {
    let hkdf = derive_encryption_key(shared_secret);

    let cipher = ChaCha20Poly1305::new_from_slice(&hkdf).unwrap();

    let nonce = ChaCha20Poly1305::generate_nonce(&mut OsRng);

    let encrypted_key = cipher.encrypt(&nonce, symmetric_key.as_ref())?;

    Ok((encrypted_key, nonce.into()))
}

pub fn encrypt_message(
    symmetric_key: &[u8; 32],
    message: &[u8],
) -> Result<(Vec<u8>, [u8; NONCE_BYTES]), chacha20poly1305::aead::Error> {
    let cipher = ChaCha20Poly1305::new_from_slice(symmetric_key).unwrap();
    let nonce = ChaCha20Poly1305::generate_nonce(&mut OsRng);

    let ciphertext = cipher.encrypt(&nonce, message)?;
    Ok((ciphertext, nonce.into()))
}

pub fn decrypt_message(
    symmetric_key: &[u8; 32],
    ciphertext: &[u8],
    nonce: [u8; NONCE_BYTES],
) -> Result<Vec<u8>, chacha20poly1305::aead::Error> {
    let cipher = ChaCha20Poly1305::new_from_slice(symmetric_key).unwrap();

    cipher.decrypt(&nonce.into(), ciphertext)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_shared_secret_for_both_peer() {
        let (alice_secret, alice_public_key) = generate_secret();
        let (bob_secret, bob_public_key) = generate_secret();

        let bob_shared_secret = generate_shared_secret(bob_secret, &alice_public_key);
        let alice_shared_secret = generate_shared_secret(alice_secret, &bob_public_key);

        assert_eq!(alice_shared_secret, bob_shared_secret);
    }

    #[test]
    fn test_symmetric_key_generation() {
        let key = generate_symmetric_key();
        assert_eq!(key.len(), 32);
    }

    #[test]
    fn test_encrypt_and_decrypt_symmetric_key() {
        let (alice_secret, alice_public_key) = generate_secret();
        let (bob_secret, bob_public_key) = generate_secret();

        let alice_shared_secret = generate_shared_secret(alice_secret, &bob_public_key);
        let bob_shared_secret = generate_shared_secret(bob_secret, &alice_public_key);

        assert_eq!(alice_shared_secret, bob_shared_secret);

        let symmetric_key = generate_symmetric_key();

        let (encrypted_key, nonce) =
            encrypt_symmetric_key(alice_shared_secret, symmetric_key).unwrap();

        let bob_encryption_key = derive_encryption_key(bob_shared_secret); // get same hkdf

        let cipher = ChaCha20Poly1305::new_from_slice(&bob_encryption_key).unwrap();

        let decrypted_key = cipher
            .decrypt(&nonce.into(), encrypted_key.as_ref())
            .unwrap();

        assert_eq!(decrypted_key, symmetric_key.to_vec());
    }
}
