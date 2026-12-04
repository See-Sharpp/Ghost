//! The first thing both sides do once a connection is open: prove who they are.
//!
//! 1. Both send a "hello": "GHOSTv01" + their note-1 claim (code key, identity key, binding)
//!    + 32 random bytes (a "nonce", a one-time challenge for the other side).
//! 2. Both check the other's binding signature.
//! 3. Both sign the OTHER side's nonce with their identity key and send that signature.
//! 4. Both check it. Only the real owner of an identity key can sign a fresh random nonce,
//!    so an old recording or a copied claim is useless to an impostor.
//!
//! Afterwards each side knows the other's identity key and code key
//! (and can show the other's 5 words).

use ed25519_dalek::{Signature, Signer, Verifier, VerifyingKey};
use rand::{rng, RngExt};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

use super::keys::Identity;
use super::notes::{CodeClaim, CLAIM_LEN};

const MAGIC: &[u8; 8] = b"GHOSTv01";
const MAGIC_LEN: usize = 8;
const NONCE_LEN: usize = 32;
const HELLO_LEN: usize = MAGIC_LEN + CLAIM_LEN + NONCE_LEN;
const PROOF_LABEL: &[u8] = b"ghost-handshake-v1";

/// Who is on the other end, proven.
pub struct Peer {
    pub identity_public: [u8; 32],
    pub code_public: [u8; 32],
}

pub async fn exchange(stream: &mut TcpStream, me: &Identity) -> Result<Peer, String> {
    let my_claim = CodeClaim::create(me);
    let my_nonce = random_nonce();

    // 1. Send our hello, read theirs.
    let mut hello = Vec::with_capacity(HELLO_LEN);
    hello.extend_from_slice(MAGIC);
    hello.extend_from_slice(&my_claim.to_bytes());
    hello.extend_from_slice(&my_nonce);
    stream.write_all(&hello).await.map_err(io_error)?;

    let mut theirs = [0u8; HELLO_LEN];
    stream.read_exact(&mut theirs).await.map_err(io_error)?;
    if theirs[..MAGIC_LEN] != MAGIC[..] {
        return Err("The other side isn't running a compatible version of Ghost".into());
    }

    // 2. Check their binding.
    let their_claim = CodeClaim::from_bytes(&theirs[MAGIC_LEN..MAGIC_LEN + CLAIM_LEN])
        .ok_or("The other side sent a malformed hello")?;
    if !their_claim.binding_is_valid() {
        return Err("The other side's code signature is invalid".into());
    }
    let mut their_nonce = [0u8; NONCE_LEN];
    their_nonce.copy_from_slice(&theirs[MAGIC_LEN + CLAIM_LEN..]);

    // 3. Prove our identity by signing THEIR nonce.
    let my_proof = me
        .identity
        .sign(&proof_message(&their_nonce, &my_claim.identity_public))
        .to_bytes();
    stream.write_all(&my_proof).await.map_err(io_error)?;

    // 4. Check they signed OUR nonce with the identity key they claimed.
    let mut their_proof = [0u8; 64];
    stream
        .read_exact(&mut their_proof)
        .await
        .map_err(io_error)?;
    let their_identity = VerifyingKey::from_bytes(&their_claim.identity_public)
        .map_err(|_| "The other side sent an invalid identity key")?;
    let signature = Signature::try_from(&their_proof[..])
        .map_err(|_| "The other side sent an invalid proof")?;
    their_identity
        .verify(
            &proof_message(&my_nonce, &their_claim.identity_public),
            &signature,
        )
        .map_err(|_| "The other side couldn't prove who they are")?;

    Ok(Peer {
        identity_public: their_claim.identity_public,
        code_public: their_claim.code_public,
    })
}

/// What gets signed: label + the challenge + the signer's own identity key.
fn proof_message(nonce: &[u8; NONCE_LEN], signer_identity: &[u8; 32]) -> Vec<u8> {
    [PROOF_LABEL, &nonce[..], &signer_identity[..]].concat()
}

fn random_nonce() -> [u8; NONCE_LEN] {
    let mut nonce = [0u8; NONCE_LEN];
    rng().fill(&mut nonce);
    nonce
}

fn io_error(error: std::io::Error) -> String {
    format!("Connection error during handshake: {error}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::SigningKey;
    use tokio::net::TcpListener;

    fn identity(seed: u8) -> Identity {
        Identity {
            identity: SigningKey::from_bytes(&[seed; 32]),
            code: SigningKey::from_bytes(&[seed.wrapping_add(100); 32]),
        }
    }

    #[tokio::test]
    async fn both_sides_learn_who_the_other_is() {
        let listener = TcpListener::bind("[::1]:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let alice = identity(1);
        let bob = identity(2);

        let (accepted, dialed) = tokio::join!(listener.accept(), TcpStream::connect(address));
        let mut alice_side = accepted.unwrap().0;
        let mut bob_side = dialed.unwrap();

        let (alice_sees, bob_sees) = tokio::join!(
            exchange(&mut alice_side, &alice),
            exchange(&mut bob_side, &bob)
        );
        let alice_sees = alice_sees.unwrap();
        let bob_sees = bob_sees.unwrap();
        assert_eq!(alice_sees.identity_public, bob.identity_public());
        assert_eq!(alice_sees.code_public, bob.code_public());
        assert_eq!(bob_sees.identity_public, alice.identity_public());
    }

    #[tokio::test]
    async fn rejects_something_that_is_not_ghost() {
        let listener = TcpListener::bind("[::1]:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let alice = identity(1);

        let (accepted, dialed) = tokio::join!(listener.accept(), TcpStream::connect(address));
        let mut alice_side = accepted.unwrap().0;
        let mut stranger = dialed.unwrap();

        let garbage = vec![b'x'; HELLO_LEN];
        let (result, _) = tokio::join!(exchange(&mut alice_side, &alice), async {
            stranger.write_all(&garbage).await.unwrap();
        });
        assert!(result.is_err());
    }
}
