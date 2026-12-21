# Ghost

Ghost (`ghost-tui`) is a peer-to-peer terminal chat application written in Rust with
[Ratatui](https://ratatui.rs). Connect using a five-word code, save familiar peers
under local aliases, and chat over [Yggdrasil](https://yggdrasil-network.github.io/)
with an optional direct QUIC connection.

The project is under active development. The interface and networking protocol
are experimental, and the security design has not been independently audited.

## Features

- Keyboard-driven, neon-styled terminal interface.
- Five-word peer codes and case-insensitive local aliases.
- Automatic saving of successfully connected peers, including incoming connections.
- Direct reconnection through a saved Yggdrasil IPv6 address.
- Encrypted message frames and signed identity handshakes.
- Direct QUIC upgrade using STUN and UDP hole punching, with Yggdrasil fallback.
- Yggdrasil status checks, installation prompts, and public-peer configuration.

## Requirements

- A current stable [Rust toolchain](https://rustup.rs) and Cargo only when building
  from source.
- macOS, Windows, or Linux, with a terminal that supports colors and keyboard input.
  An 80 x 24 terminal or larger is recommended.
- A running, configured Yggdrasil service on **both peers**.
- Internet access for initial peer discovery and network setup. UDP connectivity
  also affects DHT discovery and direct QUIC upgrades.

Ghost checks Yggdrasil at startup and offers installation or peer configuration
when needed. Those operations can request administrator permission; run the chat
application as your normal user.

On Linux, automatic installation currently targets Debian-based systems and
expects `/usr/bin/ghost-tui-helper` and its polkit policy from the packaged app.
When running from source or installing with Homebrew, install and configure
Yggdrasil separately if that helper is unavailable. Other Linux distributions
require manual Yggdrasil installation.

## Getting started

### Install with Homebrew

With [Homebrew](https://brew.sh) installed, run:

```sh
brew install see-sharpp/tap/ghost
ghost
```

The [Ghost tap](https://github.com/See-Sharpp/homebrew-tap) installs a prebuilt
binary for Apple Silicon Macs, Intel Macs, or x86_64 Linux. Rust is not required
for this installation method.

### Build from source

```sh
git clone https://github.com/See-Sharpp/Ghost.git
cd Ghost
cargo run --release
```

For development, run `cargo run`. To build without launching the application:

```sh
cargo build --release
```

The executable is `target/release/ghost` on macOS/Linux and
`target/release/ghost.exe` on Windows.

Follow the startup network prompts, then press `Enter` to open the main menu.
Your five-word code is generated locally, remembered between runs, and published
in the background for other peers to discover.

## Using Ghost

### Main menu

| Option | Purpose |
| --- | --- |
| NIGHTFALL | Listen for a peer or start a chat. |
| PAST CONNECTIONS | Browse saved peers and add or change their aliases. |
| BLOCK LIST | Reserved menu entry; blocking and its page are not implemented yet. |
| EXIT NODE | Exit the application. |

### Start a chat

1. Both people open **NIGHTFALL**.
2. The receiving person switches to **Listen** with `Tab`, shares their five-word
   code, and presses `Enter` to start listening.
3. The connecting person stays in **Connect**, enters that code or a saved alias,
   and presses `Enter`.
4. Once connected, type a message and press `Enter` to send it.

Codes accept uppercase or lowercase letters, extra spaces, and commas. Word order
matters. An alias is local to your installation; sharing it does not let another
person discover the same peer. If an alias also looks like a code, the alias takes precedence.

The Nightfall side panel shows recent successful connections. Use `Up` or `Down`
in Connect mode to select a recent code and fill the input.

### Manage aliases

Open **PAST CONNECTIONS** to view saved peers in alias and five-word-code columns,
with the most recently added peer first. Select a row, press `Enter`, enter an
alias, and press `Enter` again to save. `Esc` cancels editing; outside the editor,
it returns to the main menu.

Aliases must be nonempty and unique across different peers, ignoring case. Words
and aliases are stored in lowercase. Reconnecting updates the saved address
without overwriting an existing alias.

### Controls

| Screen | Key | Action |
| --- | --- | --- |
| Main menu | `Up` / `Down`, `k` / `j` | Select an option. |
| Main menu | `1` - `4` | Select the corresponding option. |
| Main menu | `Enter` | Open the selected option. |
| Landing / main menu | `q` | Quit. |
| Nightfall setup | `Tab`, `Left` / `Right` | Switch Connect/Listen mode. |
| Nightfall setup | `Enter` | Connect or start listening. |
| Nightfall Connect | `Up` / `Down` | Select a recent peer. |
| Nightfall chat | `Enter` | Send the current message. |
| Nightfall chat | `PageUp` / `PageDown` | Scroll chat history. |
| Nightfall | `Esc` | Cancel or close the session and return to the menu. |
| Past Connections | `Up` / `Down`, `k` / `j` | Select a peer. |
| Past Connections | `Enter` | Edit an alias, or save while editing. |
| Past Connections | `Esc` | Cancel editing, or return to the menu. |

## How connections work

1. **Resolve the peer.** An unknown five-word code is resolved through signed
   notes on the BitTorrent DHT. A saved alias or code with a cached IPv6 address
   connects directly, without a DHT lookup. Older records without IPv6 use DHT
   until a successful connection saves their address.
2. **Connect and identify.** Ghost opens a TCP connection over Yggdrasil on port
   `62600`, performs an X25519 key exchange, and verifies an Ed25519 identity
   handshake. Five-word codes are derived from code public keys using Argon2id
   and the EFF word list. Cached reconnections also verify the saved peer's code.
3. **Chat and upgrade.** Message frames use ChaCha20-Poly1305 encryption. The
   session attempts an authenticated direct QUIC path over UDP using STUN and
   hole punching. If that path is unavailable or fails, chat can continue over
   Yggdrasil while that connection remains available.

The other person must be listening. Cached-address failures currently return an
error rather than automatically retrying discovery through DHT. Ghost still
publishes and refreshes its own discovery notes while running, even when a peer
reconnection does not need a lookup.

Public discovery and direct networking expose network metadata; Ghost is not an
anonymity service.

## Local storage

Ghost uses the operating system's application data directory:

| Platform | Default directory |
| --- | --- |
| macOS | `~/Library/Application Support/com.ghost.ghost-tui/` |
| Linux | `~/.local/share/ghost-tui/` or `$XDG_DATA_HOME/ghost-tui/` |
| Windows | `%APPDATA%\ghost\ghost-tui\data\` |

### `peers.json`

Successful incoming and outgoing connections save the authenticated peer's words
and IPv6 address. New peers initially have no alias:

```json
[
  {
    "words": ["abacus", "abdomen", "abdominal", "abide", "abiding"],
    "alias": null,
    "ipv6": "200:abcd::1"
  }
]
```

The address above is illustrative. Records are identified by their ordered
words, not their alias. Up to 100 peers are retained; adding a new peer beyond
that limit removes the oldest record. Older JSON records without an `ipv6` field
remain readable and acquire an address after a successful connection.

On macOS, press `Cmd + Shift + G` in Finder and paste
`~/Library/Application Support/com.ghost.ghost-tui/` to open the directory.

### `store.json`

This separate file stores local identity/code private keys, cached code words,
and recent connection history. It is not encrypted at rest. **Do not share or
commit it.** Deleting it loses your persisted identity and code keys.

Chat messages are held in memory rather than saved in these JSON files. The
in-session history is limited to 100 messages and is cleared when you leave
Nightfall or start another session.

## Project structure

```text
src/
  main.rs                     Startup, event loop, and screen navigation
  ui/                         Landing, home, Nightfall, and Past Connections
  identity/                   Keys, five-word codes, DHT notes, and handshakes
  peers/                      Peer JSON storage and the unfinished blocking module
  encryption/                 X25519, HKDF, and message encryption helpers
  connectivity/
    yggdrasil-connection/      Network checks, installers, and peer configuration
    hybrid-connection/        TCP chat, STUN, QUIC, and transport switching
  utils/                      Local JSON store and the EFF word list
debian/                       Linux installer helper and polkit policy
.github/workflows/            Continuous integration
```

The main libraries include Ratatui/Crossterm for the UI, Tokio for asynchronous
I/O, Mainline for DHT discovery, Quinn/Rustls for QUIC, and Serde for local data.
Debian packaging metadata is defined in `Cargo.toml`.

## Development

```sh
cargo fmt --all -- --check
cargo clippy --all-targets --all-features --no-deps
cargo test --locked --all-features --all-targets
cargo doc --no-deps --all-features
```

Tests cover terminal rendering and input, peer storage, identity/code handling,
encrypted frames, and local networking/transport behavior. Networking tests need
permission to bind local sockets. CI checks formatting, linting, documentation
generation, and tests on macOS and Windows.

## License

Copyright (c) Yash Solanki <yashvsolanki81@gmail.com>

This project is licensed under the MIT license ([LICENSE] or <http://opensource.org/licenses/MIT>)

[LICENSE]: ./LICENSE
