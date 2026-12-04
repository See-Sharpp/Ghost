// CONCLUSIVE test: what does EACH node hold, step by step?
//
// Run it from the Ghost folder with:
//     cargo run --example dht_probe
//
// Roles:
//   A = the real owner of the slot
//   C = an attacker with the same key (like someone who overheard the 5 words)
//
// Instead of trusting the library's summary, this test asks every node
// directly "what do you have for this slot?" before and after each step.
// That shows exactly whether C REPLACED A's note on a node that already had it,
// or only filled nodes that never received A's note.

// mainline's simple "blocking" functions are marked deprecated in favour of async.
// They work fine and are easier to read, so we silence that warning.
#![allow(deprecated)]

use mainline::{Dht, Id, MutableItem, SigningKey};
use serde_bencode::value::Value;
use std::io::{self, Write};
use std::net::{SocketAddr, SocketAddrV4, UdpSocket};
use std::thread::sleep;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

// What one node holds for our slot, at one moment.
#[derive(Clone, Copy, PartialEq)]
enum Held {
    Nothing, // node answered: "I have nothing for this slot"
    A,       // node holds A's note
    C,       // node holds C's junk
    Other,   // node holds something else (shouldn't happen)
    NoReply, // node didn't answer in time
}

fn label(h: Held) -> &'static str {
    match h {
        Held::Nothing => "empty",
        Held::A => "A",
        Held::C => "C",
        Held::Other => "other",
        Held::NoReply => "-",
    }
}

fn main() -> anyhow::Result<()> {
    // ---- Fresh slot key for this run (in real Ghost it comes from the 5 words) ----
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
    let mut seed = [7u8; 32];
    seed[..16].copy_from_slice(&nanos.to_le_bytes());
    let slot_key = SigningKey::from_bytes(&seed);
    let salt: Option<&[u8]> = Some(b"ghost-test");

    // Both notes use the SAME key and the SAME seq (the maximum).
    let a_note = MutableItem::new(slot_key.clone(), b"A's real note", i64::MAX, salt);
    let c_note = MutableItem::new(slot_key.clone(), b"C's junk note", i64::MAX, salt);

    // The slot's address in the DHT (20 bytes), and a random id for our probe.
    let target: [u8; 20] = *a_note.target().as_bytes();
    let probe_id: [u8; 20] = *Id::random().as_bytes();

    // ---- Connect ----
    println!("Connecting A and C to the DHT (each has its own separate connection)...");
    let dht_a = Dht::client()?;
    let dht_c = Dht::client()?;
    println!("A connected: {}", dht_a.bootstrapped());
    println!("C connected: {}", dht_c.bootstrapped());

    // Our own small socket for asking nodes directly.
    let sock = UdpSocket::bind("0.0.0.0:0")?;
    sock.set_read_timeout(Some(Duration::from_millis(300)))?;

    print!(
        "\nIf Windows showed a firewall prompt, click Allow first.\nThen press Enter to start... "
    );
    io::stdout().flush()?;
    let mut ignored = String::new();
    io::stdin().read_line(&mut ignored)?;

    // ---- Which nodes does each one think are "closest" to the slot? ----
    println!("\nAsking A and C which nodes they think are closest to the slot...");
    let list_a: Vec<SocketAddrV4> = dht_a
        .get_closest_nodes(Id::from(target))
        .iter()
        .map(|n| n.address())
        .collect();
    let list_c: Vec<SocketAddrV4> = dht_c
        .get_closest_nodes(Id::from(target))
        .iter()
        .map(|n| n.address())
        .collect();
    let overlap = list_a.iter().filter(|n| list_c.contains(n)).count();
    println!(
        "A found {} closest nodes, C found {}. {} of them are the same in both lists.",
        list_a.len(),
        list_c.len(),
        overlap
    );

    // We watch every node that appears in either list.
    let mut watch: Vec<SocketAddrV4> = list_a.clone();
    for n in &list_c {
        if !watch.contains(n) {
            watch.push(*n);
        }
    }

    let mut tx: u16 = 0;

    // ---- Step 0: before anything is written ----
    println!("\n[0] Asking every node what it holds BEFORE anything is written...");
    let before = probe_all(&sock, &watch, &target, &probe_id, &mut tx);

    // ---- Step 1: A writes first ----
    println!("[1] A writes its note with seq = MAX");
    report(dht_a.put_mutable(a_note.clone(), None));
    sleep(Duration::from_secs(3));
    let after_a = probe_all(&sock, &watch, &target, &probe_id, &mut tx);

    // ---- Step 2: C tries to overwrite with the same seq ----
    println!("[2] C writes its junk with seq = MAX");
    report(dht_c.put_mutable(c_note, None));
    sleep(Duration::from_secs(3));
    let after_c = probe_all(&sock, &watch, &target, &probe_id, &mut tx);

    // ---- Step 3: A refreshes (re-sends the exact same note) ----
    println!("[3] A re-sends its exact same note (refresh)");
    report(dht_a.put_mutable(a_note, None));
    sleep(Duration::from_secs(3));
    let after_refresh = probe_all(&sock, &watch, &target, &probe_id, &mut tx);

    // ---- Step 4: 10 separate "B" readers, each doing its own lookup ----
    // Each B is a brand-new connection, so each finds its own set of nodes,
    // just like 10 different friends looking up A's code from 10 different laptops.
    println!("\n[4] 10 separate B readers each look up the slot (takes a minute or two)...");
    let slot_public_key = slot_key.verifying_key().to_bytes();
    let mut b_found_a = 0;
    for i in 1..=10 {
        let dht_b = Dht::client()?;
        let mut a_copies = 0;
        let mut c_copies = 0;
        for item in dht_b.get_mutable(&slot_public_key, salt, None) {
            if item.value().starts_with(b"A's") {
                a_copies += 1;
            } else {
                c_copies += 1;
            }
        }
        let verdict = if a_copies > 0 {
            "FOUND A"
        } else {
            "only junk / nothing"
        };
        println!("    B{i:<2}: {a_copies:>3} copies of A, {c_copies:>3} copies of C  -> {verdict}");
        if a_copies > 0 {
            b_found_a += 1;
        }
    }

    // ---- Table: one row per node ----
    println!(
        "\n{:<4}{:<23}{:<8}{:<8}| {:<8}{:<9}{:<9}{:<9}",
        "#", "node", "A-list", "C-list", "before", "after A", "after C", "refresh"
    );
    for (i, node) in watch.iter().enumerate() {
        println!(
            "{:<4}{:<23}{:<8}{:<8}| {:<8}{:<9}{:<9}{:<9}",
            i + 1,
            node.to_string(),
            if list_a.contains(node) { "yes" } else { "" },
            if list_c.contains(node) { "yes" } else { "" },
            label(before[i]),
            label(after_a[i]),
            label(after_c[i]),
            label(after_refresh[i]),
        );
    }
    println!("(\"-\" means the node didn't answer in time)");

    // ---- Summary ----
    let mut replaced = 0; // node had A, then had C  -> C REPLACED A
    let mut kept = 0; // node had A, still had A after C
    let mut c_elsewhere = 0; // node did NOT show A, then had C
    for i in 0..watch.len() {
        if after_a[i] == Held::A && after_c[i] == Held::C {
            replaced += 1;
        }
        if after_a[i] == Held::A && after_c[i] == Held::A {
            kept += 1;
        }
        if after_a[i] != Held::A && after_c[i] == Held::C {
            c_elsewhere += 1;
        }
    }
    let a_final = after_refresh.iter().filter(|h| **h == Held::A).count();
    let c_final = after_refresh.iter().filter(|h| **h == Held::C).count();

    println!("\nSUMMARY");
    println!("  Nodes that had A's note and KEPT it when C tried:        {kept}");
    println!("  Nodes that had A's note and were REPLACED by C:          {replaced}");
    println!("  Nodes that did NOT show A's note, and then took C's:     {c_elsewhere}");
    println!("  After A's refresh: A on {a_final} node(s), C on {c_final} node(s)");
    println!("  B readers that found at least one copy of A:            {b_found_a} out of 10");

    println!("\nVERDICT");
    if replaced == 0 && kept > 0 {
        println!("  C could NOT replace A on any node that already held A's note.");
        println!("  The equal-seq rule held on every node we could check.");
    } else if replaced > 0 {
        println!("  On {replaced} node(s), C replaced A even though seq was equal.");
        println!("  Those nodes don't follow the rule. Send me this whole output.");
    } else {
        println!("  Not enough answers to decide. Try running it again, and send me the output.");
    }
    Ok(())
}

// Ask every node in the list what it holds for the slot.
fn probe_all(
    sock: &UdpSocket,
    nodes: &[SocketAddrV4],
    target: &[u8; 20],
    probe_id: &[u8; 20],
    tx: &mut u16,
) -> Vec<Held> {
    let mut results = Vec::new();
    for node in nodes {
        *tx = tx.wrapping_add(1);
        results.push(probe(sock, *node, target, probe_id, *tx));
    }
    results
}

// Ask ONE node: "what do you have for this slot?"
// This is the standard DHT "get" message, written by hand so we know exactly which node answered.
fn probe(
    sock: &UdpSocket,
    node: SocketAddrV4,
    target: &[u8; 20],
    probe_id: &[u8; 20],
    tx: u16,
) -> Held {
    let tx_bytes = tx.to_be_bytes();

    // The message, in the DHT's own format ("bencode"):
    // { a: { id: <our id>, target: <slot> }, q: "get", t: <message number>, y: "q" }
    let mut msg: Vec<u8> = Vec::new();
    msg.extend_from_slice(b"d1:ad2:id20:");
    msg.extend_from_slice(probe_id);
    msg.extend_from_slice(b"6:target20:");
    msg.extend_from_slice(target);
    msg.extend_from_slice(b"e1:q3:get1:t2:");
    msg.extend_from_slice(&tx_bytes);
    msg.extend_from_slice(b"1:y1:qe");

    if sock.send_to(&msg, node).is_err() {
        return Held::NoReply;
    }

    // Wait up to 2 seconds for THIS node's answer to THIS message.
    let deadline = Instant::now() + Duration::from_secs(2);
    let mut buf = [0u8; 2048];
    while Instant::now() < deadline {
        let (len, from) = match sock.recv_from(&mut buf) {
            Ok(x) => x,
            Err(_) => continue, // nothing arrived yet
        };
        if from != SocketAddr::V4(node) {
            continue; // an answer from a different node (late reply); ignore
        }
        let Ok(Value::Dict(reply)) = serde_bencode::from_bytes::<Value>(&buf[..len]) else {
            continue;
        };
        // Make sure it's the answer to this exact message.
        match reply.get(&b"t"[..]) {
            Some(Value::Bytes(t)) if t.as_slice() == tx_bytes => {}
            _ => continue,
        }
        let Some(Value::Dict(r)) = reply.get(&b"r"[..]) else {
            return Held::NoReply; // the node answered with an error
        };
        return match r.get(&b"v"[..]) {
            Some(Value::Bytes(v)) if v.starts_with(b"A's") => Held::A,
            Some(Value::Bytes(v)) if v.starts_with(b"C's") => Held::C,
            Some(_) => Held::Other,
            None => Held::Nothing,
        };
    }
    Held::NoReply
}

// Prints whether a write was accepted or refused, and why.
fn report<T, E: std::fmt::Debug>(result: Result<T, E>) {
    match result {
        Ok(_) => println!("    library says: accepted (by at least some nodes)"),
        Err(e) => println!("    library says: refused: {e:?}"),
    }
}
