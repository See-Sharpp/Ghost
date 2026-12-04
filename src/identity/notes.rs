//! What is stored inside the two DHT notes.
//!
//! Note 1 ("this code belongs to identity X"), 128 bytes:
//!     code key public (32) | identity key public (32) | code key's signature (64)
//!   The signature is made with the CODE key's private half over "ghost-bind-v1" + identity key.
//!   Only the owner of the code key can make it, so nobody can point someone else's
//!   code at their own identity.
//!
//! Note 2 ("identity X lives at this address"), 16 bytes:
//!     Yggdrasil IPv6 address
//!   Signed (by the DHT note itself) with the IDENTITY key, so only the owner can write it.

use std::net::Ipv6Addr;

use ed25519_dalek::{Signature, Signer, Verifier, VerifyingKey};

use super::keys::Identity;

/// Labels that make our notes' DHT locations unique to Ghost (v1).
pub const NOTE1_SALT: &[u8] = b"ghost-note1-v1";
pub const NOTE2_SALT: &[u8] = b"ghost-note2-v1";

const BIND_LABEL: &[u8] = b"ghost-bind-v1";
pub const CLAIM_LEN: usize = 32 + 32 + 64;

/// The content of note 1.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct CodeClaim {
    pub code_public: [u8; 32],
    pub identity_public: [u8; 32],
    pub binding: [u8; 64],
}

impl CodeClaim {
    /// "My code key belongs to my identity key", signed with my code key.
    pub fn create(me: &Identity) -> Self {
        let identity_public = me.identity_public();
        let binding = me.code.sign(&binding_message(&identity_public)).to_bytes();
        Self {
            code_public: me.code_public(),
            identity_public,
            binding,
        }
    }

    pub fn to_bytes(&self) -> [u8; CLAIM_LEN] {
        let mut out = [0u8; CLAIM_LEN];
        out[..32].copy_from_slice(&self.code_public);
        out[32..64].copy_from_slice(&self.identity_public);
        out[64..].copy_from_slice(&self.binding);
        out
    }

    pub fn from_bytes(bytes: &[u8]) -> Option<Self> {
        if bytes.len() != CLAIM_LEN {
            return None;
        }
        let mut claim = CodeClaim {
            code_public: [0u8; 32],
            identity_public: [0u8; 32],
            binding: [0u8; 64],
        };
        claim.code_public.copy_from_slice(&bytes[..32]);
        claim.identity_public.copy_from_slice(&bytes[32..64]);
        claim.binding.copy_from_slice(&bytes[64..]);
        Some(claim)
    }

    /// True only if the code key really signed "I belong to this identity".
    pub fn binding_is_valid(&self) -> bool {
        let Ok(code_key) = VerifyingKey::from_bytes(&self.code_public) else {
            return false;
        };
        let Ok(signature) = Signature::try_from(&self.binding[..]) else {
            return false;
        };
        code_key
            .verify(&binding_message(&self.identity_public), &signature)
            .is_ok()
    }
}

fn binding_message(identity_public: &[u8; 32]) -> Vec<u8> {
    [BIND_LABEL, &identity_public[..]].concat()
}

/// The content of note 2.
pub fn address_to_note(address: Ipv6Addr) -> [u8; 16] {
    address.octets()
}

pub fn address_from_note(bytes: &[u8]) -> Option<Ipv6Addr> {
    let octets: [u8; 16] = bytes.try_into().ok()?;
    Some(Ipv6Addr::from(octets))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::SigningKey;

    fn identity(seed: u8) -> Identity {
        Identity {
            identity: SigningKey::from_bytes(&[seed; 32]),
            code: SigningKey::from_bytes(&[seed.wrapping_add(100); 32]),
        }
    }

    #[test]
    fn claim_survives_round_trip_and_verifies() {
        let claim = CodeClaim::create(&identity(1));
        let back = CodeClaim::from_bytes(&claim.to_bytes()).unwrap();
        assert_eq!(back, claim);
        assert!(back.binding_is_valid());
        assert!(CodeClaim::from_bytes(&[0u8; 10]).is_none());
    }

    #[test]
    fn someone_else_cannot_point_my_code_at_their_identity() {
        // C copies A's code key into a claim, but points it at C's identity.
        let a = CodeClaim::create(&identity(1));
        let c = CodeClaim::create(&identity(2));
        let forged = CodeClaim {
            code_public: a.code_public,
            identity_public: c.identity_public,
            binding: c.binding, // C can only sign with C's own code key
        };
        assert!(!forged.binding_is_valid());
    }

    #[test]
    fn address_round_trip() {
        let address: Ipv6Addr = "200:1234::abcd".parse().unwrap();
        assert_eq!(address_from_note(&address_to_note(address)), Some(address));
        assert_eq!(address_from_note(&[1, 2, 3]), None);
    }
}
