// LONG test: how long does a note survive on the DHT, and does refreshing keep it alive?
//
// Run it from the Ghost folder with:
//     cargo run --example dht_lifetime
// or choose how long it runs, in minutes (default 180 = 3 hours):
//     cargo run --example dht_lifetime -- 240
//
// It writes TWO notes into two different slots:
//   "refreshed"       -> re-sent (exact same note) every 20 minutes
//   "never refreshed" -> written once, then left alone
// Every 10 minutes, a brand-new reader counts how many nodes still hold each one.
//
// Keep the laptop awake and online while it runs (plugged in, sleep turned off).

// mainline's simple "blocking" functions are marked deprecated in favour of async.
// They work fine and are easier to read, so we silence that warning.
#![allow(deprecated)]

use mainline::{Dht, MutableItem, SigningKey};
use std::thread::sleep;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

fn main() -> anyhow::Result<()> {
    // How long to run, in minutes (first argument), default 3 hours.
    let total_minutes: u64 = std::env::args()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or(180);
    let check_every = Duration::from_secs(10 * 60);
    let refresh_every = Duration::from_secs(20 * 60);

    // Two separate slots: one we refresh, one we never touch again.
    let salt: Option<&[u8]> = Some(b"ghost-lifetime");
    let key_refreshed = fresh_key(1)?;
    let key_untouched = fresh_key(2)?;
    let note_refreshed = MutableItem::new(key_refreshed.clone(), b"refreshed note", i64::MAX, salt);
    let note_untouched = MutableItem::new(
        key_untouched.clone(),
        b"never refreshed note",
        i64::MAX,
        salt,
    );
    let pub_refreshed = key_refreshed.verifying_key().to_bytes();
    let pub_untouched = key_untouched.verifying_key().to_bytes();

    println!(
        "Running for {total_minutes} minutes. Checking every 10 min, refreshing every 20 min."
    );
    println!("Connecting the writer to the DHT...");
    let writer = Dht::client()?;
    println!("Writer connected: {}", writer.bootstrapped());

    println!("\nWriting both notes...");
    print!("  refreshed note:       ");
    report(writer.put_mutable(note_refreshed.clone(), None));
    print!("  never refreshed note: ");
    report(writer.put_mutable(note_untouched, None));

    let start = Instant::now();
    let mut last_refresh = Instant::now();

    println!("\n time    | refreshed note | never refreshed");
    println!("---------+----------------+----------------");
    loop {
        let minutes = start.elapsed().as_secs() / 60;

        // A brand-new reader each time, like a friend looking it up for the first time.
        let (refreshed, untouched) = count_both(&pub_refreshed, &pub_untouched, salt)?;
        println!(
            " {:>4} min | {:>4} copies    | {:>4} copies",
            minutes, refreshed, untouched
        );

        if minutes >= total_minutes {
            break;
        }

        // Re-send the exact same note every 20 minutes.
        if last_refresh.elapsed() >= refresh_every {
            print!("          refreshed it again: ");
            report(writer.put_mutable(note_refreshed.clone(), None));
            last_refresh = Instant::now();
        }

        sleep(check_every);
    }

    println!("\nDone. Paste this whole output into the chat.");
    Ok(())
}

// Count copies of both notes with a fresh reader.
// If the reader finds nothing at all for EITHER note, that's usually a failed lookup,
// so we try once more with another fresh reader before trusting the zeros.
fn count_both(
    pub_a: &[u8; 32],
    pub_b: &[u8; 32],
    salt: Option<&[u8]>,
) -> anyhow::Result<(usize, usize)> {
    for _attempt in 0..2 {
        let reader = Dht::client()?;
        reader.bootstrapped();
        let a = reader.get_mutable(pub_a, salt, None).count();
        let b = reader.get_mutable(pub_b, salt, None).count();
        if a > 0 || b > 0 {
            return Ok((a, b));
        }
    }
    Ok((0, 0))
}

// A different key every run (based on the current time), so old runs can't interfere.
fn fresh_key(tag: u8) -> anyhow::Result<SigningKey> {
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
    let mut seed = [7u8; 32];
    seed[..16].copy_from_slice(&nanos.to_le_bytes());
    seed[31] = tag;
    Ok(SigningKey::from_bytes(&seed))
}

// Prints whether a write was accepted or refused, and why.
fn report<T, E: std::fmt::Debug>(result: Result<T, E>) {
    match result {
        Ok(_) => println!("accepted"),
        Err(e) => println!("refused: {e:?}"),
    }
}
