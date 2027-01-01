//! tv-mcp: an MCP server (stdio, JSON-RPC 2.0) that controls an Android TV over adb.

mod adb;
mod guard;
mod policy;
mod tools;
mod ui;

use serde_json::{json, Value};
use std::io::{BufRead, Write};

const INSTRUCTIONS: &str = "Controls an Android TV over adb. Start with `state` (cheap). Use `ui` to read the screen as text and `screen` only when you need pixels. Navigate with `key` (D-pad) or `select`; many apps also accept `tap`. Someone may be watching: do not pause or change playback unless the task asks for it. While something plays that you did not start, actions are refused; send `force: true` only when the user asked for this action. The server never pushes a reset or erase button. `shell` runs only commands from an allow list (mostly reads); a refusal names the reason, and another spelling does not help. Input to TestApp turns on its test-run guard for 15 minutes, so test plays do not change the watch state of the user.";

/// The protocol versions that this server knows, the newest last.
const VERSIONS: &[&str] = &["2024-11-05", "2025-03-26", "2025-06-18", "2025-11-25"];

fn main() {
    let adb = match adb::Adb::from_env() {
        Ok(adb) => adb,
        Err(e) => {
            eprintln!("tv-mcp: {e}");
            std::process::exit(2);
        }
    };
    if std::env::args().nth(1).as_deref() == Some("--call") {
        // Debug: tv-mcp --call TOOL 'JSON'
        let name = std::env::args().nth(2).unwrap_or_default();
        let args: Value =
            serde_json::from_str(&std::env::args().nth(3).unwrap_or_else(|| "{}".into()))
                .unwrap_or(json!({}));
        match tools::call(&adb, &name, &args) {
            Ok(c) => {
                for x in c {
                    match x {
                        tools::Content::Text(t) => println!("{t}"),
                        tools::Content::Image(i) => {
                            if let Ok(p) = std::env::var("TV_MCP_SAVE") {
                                let _ = std::fs::write(&p, &i);
                            }
                            println!("<image {} bytes>", i.len())
                        }
                    }
                }
            }
            Err(e) => {
                eprintln!("error: {e}");
                std::process::exit(1);
            }
        }
        return;
    }
    let stdin = std::io::stdin();
    let mut out = std::io::stdout().lock();
    for line in stdin.lock().split(b'\n') {
        let Ok(line) = line else { break };
        if line.trim_ascii().is_empty() {
            continue;
        }
        let msg = match serde_json::from_slice::<Value>(&line) {
            Ok(v) if v.is_object() => Ok(v),
            Ok(_) => Err((-32600, "send one JSON object in each line".to_string())),
            Err(e) => Err((-32700, format!("parse error: {e}"))),
        };
        let msg = match msg {
            Ok(v) => v,
            Err((code, message)) => {
                let r = json!({"jsonrpc": "2.0", "id": null, "error": {"code": code, "message": message}});
                let _ = writeln!(out, "{r}");
                let _ = out.flush();
                continue;
            }
        };
        let id = msg.get("id").cloned();
        let method = msg.get("method").and_then(|m| m.as_str()).unwrap_or("");
        let params = msg.get("params").cloned().unwrap_or(json!({}));
        let Some(id) = id else { continue }; // notification
        let result: Result<Value, (i64, String)> = match method {
            "initialize" => {
                let ver = params.get("protocolVersion").and_then(|v| v.as_str());
                let ver = ver
                    .filter(|v| VERSIONS.contains(v))
                    .or(VERSIONS.last().copied());
                Ok(json!({
                    "protocolVersion": ver,
                    "capabilities": {"tools": {"listChanged": false}},
                    "serverInfo": {"name": "tv-mcp", "version": env!("CARGO_PKG_VERSION")},
                    "instructions": INSTRUCTIONS
                }))
            }
            "ping" => Ok(json!({})),
            "tools/list" => Ok(json!({"tools": tools::definitions()})),
            "tools/call" => {
                let name = params.get("name").and_then(|n| n.as_str()).unwrap_or("");
                let args = params.get("arguments").cloned().unwrap_or(json!({}));
                Ok(match tools::call(&adb, name, &args) {
                    Ok(content) => json!({"content": content.into_iter().map(|c| match c {
                        tools::Content::Text(t) => json!({"type": "text", "text": t}),
                        tools::Content::Image(i) => json!({"type": "image", "data": tools::b64(&i), "mimeType": "image/jpeg"}),
                    }).collect::<Vec<_>>()}),
                    Err(e) => json!({"content": [{"type": "text", "text": e}], "isError": true}),
                })
            }
            "resources/list" => Ok(json!({"resources": []})),
            "prompts/list" => Ok(json!({"prompts": []})),
            _ => Err((-32601, format!("method not found: {method}"))),
        };
        let r = match result {
            Ok(v) => json!({"jsonrpc": "2.0", "id": id, "result": v}),
            Err((c, m)) => json!({"jsonrpc": "2.0", "id": id, "error": {"code": c, "message": m}}),
        };
        let _ = writeln!(out, "{r}");
        let _ = out.flush();
    }
}
