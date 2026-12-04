//! Everything about "who you are" in Ghost and how strangers find you.
//!
//! - keys:      your identity key and code key (created once, saved on disk)
//! - code:      turning the code key into your 5 words (and parsing typed words)
//! - notes:     what goes inside note 1 and note 2 on the DHT
//! - discovery: publishing your notes, refreshing them, and looking up a code
//! - handshake: proving who you are once a connection is open

pub mod code;
pub mod discovery;
pub mod handshake;
pub mod keys;
pub mod notes;
