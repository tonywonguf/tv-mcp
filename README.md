# tv-mcp

tv-mcp is an MCP server that lets an AI agent control an Android TV over wireless adb, behind an allow list and guards that examine the screen.

## Why

An adb shell can erase a TV or interrupt the person who watches it. A list of forbidden words cannot stop this, because there is always another spelling. tv-mcp starts from the other side: it runs only commands that it can read completely.

## How it works

- The policy (`src/policy.rs`) permits only known programs, subcommands and options, then sends the words that it parsed, quoted again.
- On system screens the server reads the UI before each OK or tap, and refuses reset, erase and uninstall buttons.
- When something plays that the agent did not start, actions are refused. The compiler enforces the check: a change needs a `Pass` value that only the check creates.
- 13 tools give the agent state, screenshots, UI text with focus, keys, apps, settings and logs.
- One Rust binary. Nothing is installed on the TV.

## Quick start

Needs Rust, plus `adb` and `ffmpeg` to use a TV. A refusal needs no TV:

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

Both run without a TV: they use a fake adb, or requests that are refused before adb. `python3 tests/e2e.py tv` acts on a real TV.

## Limits

- Built for one Google TV with Android 12. Other makers need other package names in the policy.
- The agent can read much: logs, settings, readable files. It can also open web addresses.
- `force: true` skips the check for a person who watches. It never skips the policy or the reset guard.
- The example apps `org.example.*` are trusted by a constant in `src/policy.rs`. Change it for your apps.
- The screen guard adds a few seconds to each OK on a system screen.
