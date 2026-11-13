// Test: does "first write with the maximum seq wins" really work on the real DHT?
//
// Run it from the Ghost folder with:
//     cargo run --example dht_test
//
// It plays three roles:
//   A = the real owner of the slot
//   C = an attacker who knows the same key (like someone who overheard the 5 words)
//   B = a fresh reader looking up the slot

// mainline's simple "blocking" functions are marked deprecated in favour of its async version.
// They still work fine, and they're much easier to read for a test, so we silence that warning.
#![allow(deprecated)]

use mainline::{Dht, MutableItem, SigningKey};
use std::io::{self, Write};
use std::thread::sleep;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

fn main() -> anyhow::Result<()> {
    // ---- Step 0: make a fresh slot key for this test run ----
    // In real Ghost, this key comes from the 5 words.
    // Here we just make a different one every run, using the current time,
    // so leftovers from earlier test runs can't confuse the result.
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
    let mut seed = [7u8; 32];
    seed[..16].copy_from_slice(&nanos.to_le_bytes());
    let slot_key = SigningKey::from_bytes(&seed);
    let slot_public_key = slot_key.verifying_key().to_bytes();
    let salt: Option<&[u8]> = Some(b"ghost-test");

    // Each role gets its own separate connection to the DHT,
    // just like three different laptops would.
    println!("Connecting A, C and B to the DHT (takes a few seconds)...");
    let dht_a = Dht::client()?;
    let dht_c = Dht::client()?;
    let dht_b = Dht::client()?;

    // Wait until all three are properly connected before starting the test.
    // (On the very first run, Windows may also show a firewall prompt here: click Allow.)
    println!("A connected: {}", dht_a.bootstrapped());
    println!("C connected: {}", dht_c.bootstrapped());
    println!("B connected: {}", dht_b.bootstrapped());
    print!("\nAll set. If Windows showed a firewall prompt, click Allow first.\nThen press Enter to start the test... ");
    io::stdout().flush()?;
    let mut ignored = String::new();
    io::stdin().read_line(&mut ignored)?;

    // ---- Step 1: A writes first, with the biggest possible seq ----
    let a_note = MutableItem::new(slot_key.clone(), b"A's real note", i64::MAX, salt);
    println!("\n[1] A writes its note with seq = MAX");
    report(dht_a.put_mutable(a_note.clone(), None));
    sleep(Duration::from_secs(3));

    // ---- Step 2: C tries to overwrite, also with seq = MAX ----
    // C has the same key (it knows the words), so the signature is valid.
    // The nodes should still refuse, because C's seq is EQUAL to A's.
    let c_note = MutableItem::new(slot_key.clone(), b"C's junk note", i64::MAX, salt);
    println!("\n[2] C tries to overwrite with seq = MAX  (we expect: refused)");
    report(dht_c.put_mutable(c_note, None));
    sleep(Duration::from_secs(3));

    // ---- Step 3: A re-sends the exact same note (the "refresh") ----
    println!("\n[3] A re-sends the exact same note  (the refresh)");
    report(dht_a.put_mutable(a_note, None));
    sleep(Duration::from_secs(3));

    // ---- Step 4: B reads every copy it can find ----
    println!("\n[4] B reads the slot and lists every copy it receives:");
    let mut from_a = 0;
    let mut from_c = 0;
    for item in dht_b.get_mutable(&slot_public_key, salt, None) {
        let text = String::from_utf8_lossy(item.value()).to_string();
        println!("    got: \"{}\"", text);
        if text.starts_with("A's") {
            from_a += 1;
        } else {
            from_c += 1;
        }
    }

    // ---- Result ----
    println!("\nRESULT: {from_a} copy/copies from A, {from_c} copy/copies from C");
    if from_a > 0 && from_c == 0 {
        println!("PASS: A's note survived and C could not replace it.");
    } else if from_c > 0 {
        println!("FAIL: C's junk got stored somewhere. Send me this whole output.");
    } else {
        println!("UNCLEAR: B found nothing. Possibly a network problem. Send me this output.");
    }
    Ok(())
}

// Prints whether a write was accepted or refused, and why.
fn report<T, E: std::fmt::Debug>(result: Result<T, E>) {
    match result {
        Ok(_) => println!("    accepted"),
        Err(e) => println!("    refused: {e:?}"),
    }
}
