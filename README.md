# tv-mcp

tv-mcp is an MCP server that lets an AI agent control an Android TV over wireless adb, behind an allow list and guards that examine the screen.

## Why

An adb shell can erase a TV or interrupt the person who watches it. A list of forbidden words cannot stop this: there is always another spelling. tv-mcp runs only commands that it can read completely.

## How it works

- The policy (`src/policy.rs`) permits only known programs, subcommands and options, then sends the parsed words, quoted again.
- On system screens and in the Play Store it reads the UI before each OK, tap, space or Enter, and refuses buttons that reset, erase, uninstall or remove an account.
- When a media session or live TV plays that the agent did not start, actions are refused. The compiler enforces this: a change needs a `Pass` that only the check creates.
- 13 tools give the agent state, screenshots, UI text with focus, keys, apps, settings and logs.
- One Rust binary, nothing installed on the TV.

## Quick start

Needs Rust 1.88+, plus `adb` and `ffmpeg` to use a TV. A refusal needs no TV:

```sh
cargo build --release
export TV_ADB_SERIAL=192.0.2.10:5555   # your TV address
./target/release/tv-mcp --call shell '{"cmd":"reboot"}'
```

An MCP client starts the binary over stdio:

```json
{"mcpServers": {"tv": {"command": "/path/to/tv-mcp", "env": {"TV_ADB_SERIAL": "192.0.2.10:5555"}}}}
```

## Tests

```sh
cargo test
python3 tests/e2e.py policy
```

Both run without a TV and adb. `python3 tests/e2e.py tv` acts on a real TV.

## Limits

- Built for one Google TV with Android 12. Other makers need other package names in the policy.
- The agent can read logs, settings and readable files, open web addresses, and turn off Wi-Fi in Settings, which cuts adb.
- The check for a person who watches can miss a film that starts between two keys of one call, and live TV when the app on top cannot be read.
- `force: true` skips the check for a person who watches, never the policy or the reset guard.
- `src/policy.rs` trusts the apps `org.example.*`. Put your apps there.
- The screen guard adds a few seconds to each OK on a system screen. The TV can change between a check and the key.
