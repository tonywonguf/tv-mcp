//! The real server binary over the MCP protocol, with a fake adb. No TV is necessary.
#![allow(dead_code)]

use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};

pub const TESTAPP: &str = "org.example.testapp/.MainActivity";
pub const TUBE: &str = "org.smarttube.stable/.Main";
pub const SETTINGS: &str = "com.android.tv.settings/.MainSettings";
pub const PLAYS: &str = "package=org.smarttube.stable\n active=true\n state=PlaybackState {state=3, position=5000, speed=1.0}\n";

pub struct Tv {
    pub dir: PathBuf,
    server: Child,
    out: BufReader<std::process::ChildStdout>,
}

impl Tv {
    pub fn new(name: &str, app: &str) -> Tv {
        let dir = std::env::temp_dir().join(format!("tv-mcp-{}-{name}", std::process::id()));
        std::fs::create_dir_all(dir.join("after")).unwrap();
        let mut server = Command::new(env!("CARGO_BIN_EXE_tv-mcp"))
            .env(
                "TV_ADB_BIN",
                concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fake-adb.sh"),
            )
            .env("TV_ADB_SERIAL", "fake")
            .env("FAKE_TV", &dir)
            .env("XDG_STATE_HOME", dir.join("state"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let out = BufReader::new(server.stdout.take().unwrap());
        let tv = Tv { dir, server, out };
        tv.set("fg", app);
        tv.set("sessions", "");
        tv.set("last", "5000");
        tv.set("log", "");
        tv
    }
    pub fn set(&self, file: &str, text: &str) {
        let p = self.dir.join(file);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }
    /// A screen with one button for each label; button `f` has the focus.
    pub fn screen(labels: &[&str], f: usize) -> String {
        let mut x = String::from("<?xml version='1.0'?><hierarchy rotation=\"0\">");
        for (i, l) in labels.iter().enumerate() {
            let (a, b) = (i * 200, i * 200 + 100);
            x += &format!("<node text=\"\" focusable=\"true\" clickable=\"true\" focused=\"{}\" bounds=\"[{a},0][{b},100]\"><node text=\"{l}\" bounds=\"[{a},0][{b},100]\"/></node>", i == f);
        }
        x + "</hierarchy>"
    }
    /// Send one line to the server and read one line.
    pub fn line(&mut self, line: &[u8]) -> Value {
        let to = self.server.stdin.as_mut().unwrap();
        to.write_all(&[line, b"\n"].concat()).unwrap();
        let mut line = String::new();
        self.out.read_line(&mut line).unwrap();
        serde_json::from_str(&line).unwrap()
    }
    /// One tool call. Ok or Err with the text of the answer.
    pub fn call(&mut self, tool: &str, args: Value) -> Result<String, String> {
        let m = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": tool, "arguments": args}});
        let r = self.line(m.to_string().as_bytes());
        let t = r["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .to_string();
        if r["result"]["isError"] == true {
            Err(t)
        } else {
            Ok(t)
        }
    }
    /// What reached the TV since the last call of this function.
    pub fn sent(&self) -> Vec<String> {
        let t = std::fs::read_to_string(self.dir.join("log")).unwrap();
        self.set("log", "");
        t.lines()
            .map(|l| l.replace("input keyevent KEYCODE_", ""))
            .collect()
    }
}

impl Drop for Tv {
    fn drop(&mut self) {
        let _ = self.server.kill();
        let _ = self.server.wait();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

pub fn refused(r: Result<String, String>, why: &str) {
    let e = r.expect_err("must be refused");
    assert!(e.contains("REFUSED") && e.contains(why), "{e}");
}
