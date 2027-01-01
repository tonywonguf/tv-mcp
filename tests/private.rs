//! End to end: what the server keeps on disk, and how it starts.

mod common;
use common::*;
use serde_json::json;
use std::os::unix::fs::PermissionsExt;

#[test]
fn typed_text_does_not_go_into_the_action_log() {
    let mut tv = Tv::new("secret", TUBE);
    tv.call("text", json!({"text": "hunter2"})).unwrap();
    tv.call("shell", json!({"cmd": "input text hunter3"}))
        .unwrap();
    tv.call("shell", json!({"cmd": "cmd input text hunter4"}))
        .unwrap();
    let log = tv.dir.join("state/tv-mcp/actions.log");
    let text = std::fs::read_to_string(&log).unwrap();
    assert!(!text.contains("hunter"), "{text}");
    assert_eq!(text.lines().count(), 3, "{text}");
    let mode = std::fs::metadata(&log).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600);
}

#[test]
fn an_address_cannot_make_a_second_line_in_the_action_log() {
    let mut tv = Tv::new("forge", TUBE);
    tv.call("launch", json!({"uri": "https://x.y/\n1 key HOME"}))
        .unwrap();
    let text = std::fs::read_to_string(tv.dir.join("state/tv-mcp/actions.log")).unwrap();
    assert_eq!(text.lines().count(), 1, "{text}");
}

#[test]
fn the_server_does_not_start_without_a_target() {
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_tv-mcp"))
        .env_remove("TV_ADB_SERIAL")
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stderr).contains("TV_ADB_SERIAL"));
}
