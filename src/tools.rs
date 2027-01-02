//! Tool definitions and implementations.

use crate::adb::{log_action, own_input, save_own_input, Adb};
use crate::guard::{self, Pass};
use crate::policy::{self, quote, Checked, Effect};
use crate::ui;
use base64::Engine;
use serde_json::{json, Value};
use std::time::{Duration, Instant};

/// In a longer call, look again if a person watches after this time.
const RECHECK: Duration = Duration::from_secs(5);

pub enum Content {
    Text(String),
    Image(Vec<u8>),
}

pub type ToolResult = Result<Vec<Content>, String>;

const OBSERVE: &str = "After the action: none (default), state, ui or screen.";
const FORCE: &str = "Act while a person may be watching. Only when the user asked for this action.";

pub fn definitions() -> Value {
    let obs = json!({"type": "string", "enum": ["none", "state", "ui", "screen"], "description": OBSERVE});
    let force = json!({"type": "boolean", "description": FORCE});
    json!([
        {"name": "state", "description": "One-call TV status: foreground app, screen on/off, playing media, volume.",
         "inputSchema": {"type": "object", "properties": {}}},
        {"name": "screen", "description": "Screenshot as a small JPEG. Video with DRM, HDMI input and live TV show black.",
         "inputSchema": {"type": "object", "properties": {
            "width": {"type": "integer", "description": "Width in px, 320-1920. Default 960."},
            "quality": {"type": "integer", "description": "JPEG quality 20-95. Default 60."},
            "exact": {"type": "boolean", "description": "Lossless capture on the TV (slow on Wi-Fi). The answer is still a JPEG of `width`. Default false: fast 720p video frame."}}}},
        {"name": "ui", "description": "UI elements of the screen, one line each: [index] \"label\" #resource-id Class @x,y flags. Flags: F focused, f focusable, c clickable, s selected, * inside the focused element.",
         "inputSchema": {"type": "object", "properties": {
            "filter": {"type": "string", "description": "Only lines that contain this text."},
            "all": {"type": "boolean", "description": "Also list unlabeled layout nodes."},
            "max": {"type": "integer", "description": "Max lines, default 80."}}}},
        {"name": "key", "description": "Press remote keys in order. Names: up down left right ok back home menu play_pause play pause stop next prev ff rew vol_up vol_down mute search settings guide info ch_up ch_down enter del tab input sleep wakeup 0-9, or KEYCODE_* or a number.",
         "inputSchema": {"type": "object", "required": ["keys"], "properties": {
            "keys": {"type": "string", "description": "Space-separated, e.g. \"down down right ok\". name*N repeats, e.g. \"down*3\"."},
            "long": {"type": "boolean", "description": "Long press (single key only)."},
            "delay_ms": {"type": "integer", "description": "Pause between keys, default 120."},
            "force": force, "observe": obs}}},
        {"name": "text", "description": "Type text into the focused field (ASCII).",
         "inputSchema": {"type": "object", "required": ["text"], "properties": {
            "text": {"type": "string"},
            "clear": {"type": "boolean", "description": "Delete the current field content first."},
            "submit": {"type": "boolean", "description": "Press Enter after typing."},
            "force": force, "observe": obs}}},
        {"name": "tap", "description": "Touch-tap an element by its label or resource id, or at x,y (1920x1080). Many TV apps accept taps; if one does not, use select.",
         "inputSchema": {"type": "object", "properties": {
            "text": {"type": "string"}, "x": {"type": "integer"}, "y": {"type": "integer"}, "force": force, "observe": obs}}},
        {"name": "select", "description": "Move the D-pad focus to the element with this label, then press OK. Works in apps that ignore taps.",
         "inputSchema": {"type": "object", "required": ["text"], "properties": {
            "text": {"type": "string"},
            "click": {"type": "boolean", "description": "Press OK at the end. Default true."},
            "max_steps": {"type": "integer", "description": "Default 12."},
            "force": force}}},
        {"name": "apps", "description": "List launchable TV apps (package names). all=true lists every package; disabled=true only disabled ones.",
         "inputSchema": {"type": "object", "properties": {
            "filter": {"type": "string"}, "all": {"type": "boolean"}, "disabled": {"type": "boolean"}}}},
        {"name": "launch", "description": "Open an app (package or name such as youtube, netflix, spotify, settings), a deep link (uri, e.g. a YouTube URL), or an intent. Factory, test and reset targets are refused.",
         "inputSchema": {"type": "object", "properties": {
            "app": {"type": "string"}, "uri": {"type": "string"},
            "action": {"type": "string", "description": "Intent action; default VIEW when uri is set."},
            "component": {"type": "string", "description": "pkg/.Activity"},
            "force": force, "observe": obs}}},
        {"name": "media", "description": "Media control for the active session: status, play, pause, play-pause, stop, next, previous, fast-forward, rewind; volume get/set (0-100), vol_up, vol_down, mute.",
         "inputSchema": {"type": "object", "required": ["action"], "properties": {
            "action": {"type": "string", "enum": ["status", "play", "pause", "play-pause", "stop", "next", "previous", "fast-forward", "rewind", "volume", "vol_up", "vol_down", "mute"]},
            "level": {"type": "integer", "description": "For volume: set to this level. Omit to read."},
            "force": force}}},
        {"name": "settings", "description": "Android settings: get, put, delete, list in system, secure or global. put returns the old value for undo. Only display, sound, screensaver, animation and clock keys can change.",
         "inputSchema": {"type": "object", "required": ["op", "ns"], "properties": {
            "op": {"type": "string", "enum": ["get", "put", "delete", "list"]},
            "ns": {"type": "string", "enum": ["system", "secure", "global"]},
            "key": {"type": "string"}, "value": {"type": "string"},
            "filter": {"type": "string", "description": "For list: only keys that contain this text."},
            "force": force}}},
        {"name": "logcat", "description": "Recent log lines from the TV.",
         "inputSchema": {"type": "object", "properties": {
            "lines": {"type": "integer", "description": "Default 60, max 500."},
            "grep": {"type": "string", "description": "Regex filter (case-insensitive)."},
            "tag": {"type": "string"},
            "level": {"type": "string", "enum": ["V", "D", "I", "W", "E", "F"]},
            "clear": {"type": "boolean", "description": "Clear the log buffer instead."}, "force": force}}},
        {"name": "shell", "description": "Run one adb shell command from the allow list: reads (dumpsys, getprop, logcat -d, pm list, settings get, cat, ls, ps, ip addr ...), am start and force-stop for known apps, input. Pipes only into grep, head, tail, wc, sort, cut. A refusal names the reason and what is allowed.",
         "inputSchema": {"type": "object", "required": ["cmd"], "properties": {
            "cmd": {"type": "string"},
            "max_chars": {"type": "integer", "description": "Truncate output, default 6000."},
            "force": force}}}
    ])
}

fn s<'a>(a: &'a Value, k: &str) -> Option<&'a str> {
    a.get(k).and_then(|v| v.as_str()).filter(|v| !v.is_empty())
}
fn i(a: &Value, k: &str) -> Option<i64> {
    a.get(k).and_then(|v| {
        v.as_i64()
            .or_else(|| v.as_str().and_then(|s| s.parse().ok()))
    })
}
fn b(a: &Value, k: &str) -> Option<bool> {
    a.get(k).and_then(|v| v.as_bool())
}

pub fn call(adb: &Adb, name: &str, a: &Value) -> ToolResult {
    match name {
        "state" => state(adb).map(|t| vec![Content::Text(t)]),
        "screen" => screen(
            adb,
            i(a, "width").unwrap_or(960),
            i(a, "quality").unwrap_or(60),
            b(a, "exact").unwrap_or(false),
        ),
        "ui" => ui_tool(
            adb,
            s(a, "filter"),
            b(a, "all").unwrap_or(false),
            i(a, "max").unwrap_or(80) as usize,
        ),
        "key" => with_observe(adb, a, key(adb, a)),
        "text" => with_observe(adb, a, text(adb, a)),
        "tap" => with_observe(adb, a, tap(adb, a)),
        "select" => select(adb, a).map(|t| vec![Content::Text(t)]),
        "apps" => apps(adb, a).map(|t| vec![Content::Text(t)]),
        "launch" => with_observe(adb, a, launch(adb, a)),
        "media" => media(adb, a).map(|t| vec![Content::Text(t)]),
        "settings" => settings(adb, a).map(|t| vec![Content::Text(t)]),
        "logcat" => logcat(adb, a).map(|t| vec![Content::Text(t)]),
        "shell" => shell(adb, a).map(|t| vec![Content::Text(t)]),
        _ => Err(format!("unknown tool {name}")),
    }
}

// ---------- guards ----------

/// Stop when a person may be watching. Each tool that changes something calls this, because
/// `Adb::act` needs the pass.
fn check_nobody_watches(adb: &Adb, a: &Value) -> Result<Pass, String> {
    let (fg, sess, last) = std::thread::scope(|sc| {
        let f = sc.spawn(|| foreground(adb));
        let m = sc.spawn(|| adb.shell("dumpsys media_session"));
        (f.join().unwrap(), m.join().unwrap(), last_input(adb))
    });
    let sess = sess?;
    let force = b(a, "force").unwrap_or(false);
    if !sess.contains("MEDIA SESSION SERVICE") {
        if force {
            let who = Some("an app that the server cannot see");
            return guard::allow(&fg, who, None, None, true);
        }
        return Err("REFUSED by tv-mcp policy: the server cannot read the media sessions, so it cannot see if a person watches. Nothing was sent. Send it again with force: true only when the user asked for this action.".into());
    }
    let sessions = parse_sessions(&sess);
    let playing = sessions.iter().find(|s| {
        matches!(
            s.state.as_str(),
            "playing" | "buffering" | "fast-forwarding" | "rewinding" | "other"
        )
    });
    let mut playing = playing.map(|s| s.pkg.as_str());
    if playing.is_none() && guard::is_testapp_player(&fg) && testapp_plays(adb) {
        playing = Some("TestApp");
    }
    guard::allow(&fg, playing, last, own_input(), force)
}

/// TestApp has no media session: ask the audio service about its process. When the server
/// cannot tell, TestApp plays.
fn testapp_plays(adb: &Adb) -> bool {
    let pid = adb
        .shell(&format!("pidof {}", guard::TESTAPP))
        .unwrap_or_default();
    let dump = adb.shell("dumpsys audio").unwrap_or_default();
    !guard::at_rest(&dump, pid.trim())
}

/// Check a command of this file and send it.
fn act(adb: &Adb, pass: &Pass, cmd: &str) -> Result<String, String> {
    adb.act(pass, &policy::check(cmd)?)
}

/// The time of the last user activity on the TV, in ms since start.
fn last_input(adb: &Adb) -> Option<i64> {
    let o = adb
        .shell("dumpsys power | grep -i -m1 lastUserActivityTime=")
        .ok()?;
    let p = o.to_lowercase().find("lastuseractivitytime=")? + "lastuseractivitytime=".len();
    let n: String = o[p..].chars().take_while(|c| c.is_ascii_digit()).collect();
    n.parse().ok()
}

/// Record that the last input is ours. When a person watches, the input was for that person.
fn stamp(adb: &Adb, pass: &Pass) {
    if !pass.forced() {
        if let Some(t) = last_input(adb) {
            save_own_input(t);
        }
    }
}

/// Before input: read the app on top, and turn on the test-run guard when it is TestApp.
fn before_input(adb: &Adb, pass: &Pass) -> Result<String, String> {
    let fg = foreground(adb);
    if guard::is_testapp(&fg) {
        adb.testapp_dry(pass)?;
    }
    Ok(fg)
}

/// Before a push of the element that has the focus.
fn check_push(adb: &Adb, fg: &str) -> Result<(), String> {
    if !guard::needs_screen_check(fg) {
        return Ok(());
    }
    let nodes = dump(adb).map_err(|e| {
        format!("REFUSED by tv-mcp policy: the server cannot read this Settings screen, so it does not push OK. {e}")
    })?;
    on_screen(adb, fg, &nodes).check_focus()
}

/// The screen for the guard, with the language of the TV.
fn on_screen<'a>(adb: &Adb, component: &'a str, nodes: &'a [ui::Node]) -> guard::Screen<'a> {
    let props = adb.shell("getprop | grep -F .locale]");
    guard::Screen {
        component,
        nodes,
        english: guard::is_english(&props.unwrap_or_default()),
    }
}

fn with_observe(adb: &Adb, a: &Value, r: Result<String, String>) -> ToolResult {
    let mut out = vec![Content::Text(r?)];
    let o = s(a, "observe").unwrap_or("none");
    if o == "none" {
        return Ok(out);
    }
    std::thread::sleep(Duration::from_millis(700));
    let seen = match o {
        "state" => state(adb).map(|t| vec![Content::Text(t)]),
        "ui" => ui_tool(adb, None, false, 80),
        "screen" => screen(adb, 960, 60, false),
        x => Err(format!("unknown observe value {x}")),
    };
    // An error here would say that the action failed, and the agent would do it again.
    out.extend(seen.unwrap_or_else(|e| {
        vec![Content::Text(format!(
            "The action was done, but observe failed: {e}"
        ))]
    }));
    Ok(out)
}

// ---------- state ----------

fn grab(text: &str, key: &str) -> Option<String> {
    let p = text.find(key)? + key.len();
    Some(
        text[p..]
            .split(|c: char| c == ',' || c == '}' || c == '\n')
            .next()?
            .trim()
            .to_string(),
    )
}

pub struct Session {
    pub pkg: String,
    pub active: bool,
    pub state: String,
    pub pos_s: Option<i64>,
    pub title: String,
}

pub fn parse_sessions(d: &str) -> Vec<Session> {
    let mut v: Vec<Session> = vec![];
    for line in d.lines() {
        let t = line.trim();
        if let Some(p) = t.strip_prefix("package=") {
            v.push(Session {
                pkg: p.to_string(),
                active: false,
                state: "none".into(),
                pos_s: None,
                title: String::new(),
            });
        } else if let Some(last) = v.last_mut() {
            if let Some(x) = t.strip_prefix("active=") {
                last.active = x == "true";
            } else if t.starts_with("state=PlaybackState") {
                let n = grab(t, "{state=").unwrap_or_default();
                // Android 14 writes the name too: `PLAYING(3)`.
                let n = n.rsplit('(').next().unwrap_or("").trim_end_matches(')');
                last.state = match n {
                    "0" => "none",
                    "1" => "stopped",
                    "2" => "paused",
                    "3" => "playing",
                    "4" => "fast-forwarding",
                    "5" => "rewinding",
                    "6" => "buffering",
                    "7" => "error",
                    "8" => "connecting",
                    _ => "other",
                }
                .into();
                last.pos_s = grab(t, "position=")
                    .and_then(|p| p.parse::<i64>().ok())
                    .map(|p| p / 1000);
            } else if let Some(m) = t.strip_prefix("metadata: ") {
                if let Some(d) = grab(m, "description=") {
                    let full = &m[m.find("description=").unwrap() + 12..];
                    let full = full.trim_end_matches(", null");
                    last.title = if full.len() > d.len() {
                        full.to_string()
                    } else {
                        d
                    };
                }
            }
        }
    }
    v
}

fn fmt_time(s: i64) -> String {
    format!("{}:{:02}", s / 60, s % 60)
}

fn volume(adb: &Adb) -> Result<(i64, i64), String> {
    let o = adb.shell("cmd media_session volume --stream 3 --get")?;
    let re = regex::Regex::new(r"volume is (\d+) in range \[(\d+)\.\.(\d+)\]").unwrap();
    let c = re
        .captures(&o)
        .ok_or_else(|| format!("cannot read volume: {}", o.trim()))?;
    Ok((c[1].parse().unwrap_or(0), c[3].parse().unwrap_or(100)))
}

fn foreground(adb: &Adb) -> String {
    adb.shell("dumpsys activity activities | grep -E 'topResumedActivity|mResumedActivity'")
        .ok()
        .and_then(|o| {
            o.lines().next().and_then(|l| {
                l.split_whitespace()
                    .find(|w| w.contains('/'))
                    .map(|w| w.to_string())
            })
        })
        .unwrap_or_else(|| "unknown".into())
}

pub fn state(adb: &Adb) -> Result<String, String> {
    let (fg, power, sess, vol) = std::thread::scope(|sc| {
        let a = sc.spawn(|| foreground(adb));
        let p = sc.spawn(|| adb.shell("dumpsys display | grep -m1 mScreenState="));
        let m = sc.spawn(|| adb.shell("dumpsys media_session"));
        let v = sc.spawn(|| volume(adb));
        (
            a.join().unwrap(),
            p.join().unwrap(),
            m.join().unwrap(),
            v.join().unwrap(),
        )
    });
    let power = power?;

    let disp = grab(&power, "mScreenState=").unwrap_or_else(|| "?".into());
    let mut out = format!("foreground: {fg}\nscreen: {disp}\n");
    match vol {
        Ok((v, max)) => out.push_str(&format!("volume: {v}/{max}\n")),
        Err(e) => out.push_str(&format!("volume: {e}\n")),
    }
    let sessions = parse_sessions(&sess?);
    let interesting: Vec<&Session> = sessions
        .iter()
        .filter(|s| s.active || s.state == "playing" || s.state == "paused")
        .collect();
    if interesting.is_empty() {
        out.push_str("media: no active session\n");
    }
    for s in interesting {
        out.push_str(&format!(
            "media: {} {}{}{}{}\n",
            s.pkg,
            s.state,
            s.pos_s
                .map(|p| format!(" at {}", fmt_time(p)))
                .unwrap_or_default(),
            if s.active { " (active)" } else { "" },
            if s.title.is_empty() {
                String::new()
            } else {
                format!(": {}", s.title)
            }
        ));
    }
    Ok(out.trim_end().to_string())
}

// ---------- screen ----------

/// Fast capture: one second of 720p H.264 from screenrecord (a few KB over Wi-Fi),
/// decoded to the last frame with ffmpeg on this computer.
fn capture_fast(adb: &Adb) -> Result<image::DynamicImage, String> {
    use std::io::Write as _;
    let h264 = adb.exec_out(
        "screenrecord --size 1280x720 --bit-rate 6000000 --time-limit 1 --output-format=h264 -",
        Duration::from_secs(20),
    )?;
    if h264.len() < 200 {
        return Err("screenrecord gave no video".into());
    }
    let mut ff = std::process::Command::new("ffmpeg")
        .args([
            "-loglevel",
            "quiet",
            "-f",
            "h264",
            "-i",
            "pipe:0",
            "-update",
            "1",
            "-f",
            "image2pipe",
            "-vcodec",
            "png",
            "-frames:v",
            "1000",
            "pipe:1",
        ])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map_err(|e| format!("ffmpeg: {e}"))?;
    let mut stdin = ff.stdin.take().unwrap();
    let writer = std::thread::spawn(move || {
        let _ = stdin.write_all(&h264);
    });
    let out = ff.wait_with_output().map_err(|e| format!("ffmpeg: {e}"))?;
    let _ = writer.join();
    // image2pipe writes all frames back to back; take the last PNG.
    let sig = b"\x89PNG\r\n\x1a\n";
    let last = out
        .stdout
        .windows(8)
        .rposition(|w| w == sig)
        .ok_or("ffmpeg decoded no frame")?;
    image::load_from_memory_with_format(&out.stdout[last..], image::ImageFormat::Png)
        .map_err(|e| format!("frame decode: {e}"))
}

pub fn screen(adb: &Adb, width: i64, quality: i64, exact: bool) -> ToolResult {
    let w = width.clamp(320, 1920) as u32;
    let q = quality.clamp(20, 95) as u8;
    let fast = if exact || w > 1280 {
        None
    } else {
        capture_fast(adb).ok()
    };
    let img = match fast {
        Some(i) => i,
        None => {
            let png = adb.exec_out("screencap -p", Duration::from_secs(45))?;
            image::load_from_memory_with_format(&png, image::ImageFormat::Png)
                .map_err(|e| format!("bad screenshot from the TV ({} bytes): {e}", png.len()))?
        }
    };
    let (ow, oh) = (img.width(), img.height());
    let h = (w as u64 * oh as u64 / ow.max(1) as u64) as u32;
    let small = if w < ow {
        img.resize_exact(w, h, image::imageops::FilterType::Triangle)
    } else {
        img
    };
    let rgb = small.to_rgb8();
    let sum: u64 = rgb
        .pixels()
        .step_by(7)
        .map(|p| p.0.iter().map(|&c| c as u64).sum::<u64>())
        .sum();
    let n = (rgb.pixels().len() / 7).max(1) as u64;
    let mean = sum / (n * 3);
    let mut jpg = vec![];
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpg, q)
        .encode_image(&rgb)
        .map_err(|e| format!("jpeg: {e}"))?;
    let mut note = format!(
        "{}x{} jpeg {} KB (tap and ui coordinates use 1920x1080)",
        rgb.width(),
        rgb.height(),
        jpg.len() / 1024
    );
    if mean < 3 {
        note.push_str(". The image is black: protected video (DRM), HDMI input, live TV or screen off. Use state or ui.");
    }
    Ok(vec![Content::Text(note), Content::Image(jpg)])
}

pub fn b64(data: &[u8]) -> String {
    base64::engine::general_purpose::STANDARD.encode(data)
}

// ---------- ui ----------

pub fn dump(adb: &Adb) -> Result<Vec<ui::Node>, String> {
    let mut last = String::new();
    for cmd in [
        "uiautomator dump --compressed /dev/tty",
        "uiautomator dump /dev/tty",
    ] {
        let raw = adb.exec_out(cmd, Duration::from_secs(25))?;
        let xml = String::from_utf8_lossy(&raw);
        match ui::parse(&xml) {
            Ok(n) => return Ok(n),
            Err(e) => last = format!("{e}: {}", xml.chars().take(200).collect::<String>()),
        }
    }
    Err(format!(
        "UI dump failed ({last}). Video playback or animation can block it; try screen or state."
    ))
}

fn ui_tool(adb: &Adb, filter: Option<&str>, all: bool, max: usize) -> ToolResult {
    let (nodes, fg) = std::thread::scope(|sc| {
        let f = sc.spawn(|| foreground(adb));
        (dump(adb), f.join().unwrap())
    });
    let nodes = nodes?;
    let body = ui::compact(&nodes, filter, all, max.max(5));
    Ok(vec![Content::Text(format!("app: {fg}\n{body}"))])
}

// ---------- keys ----------

pub fn keycode(name: &str) -> Option<String> {
    let n = name.to_lowercase();
    let code = match n.as_str() {
        "up" => "KEYCODE_DPAD_UP",
        "down" => "KEYCODE_DPAD_DOWN",
        "left" => "KEYCODE_DPAD_LEFT",
        "right" => "KEYCODE_DPAD_RIGHT",
        "ok" | "center" | "select" => "KEYCODE_DPAD_CENTER",
        "back" => "KEYCODE_BACK",
        "home" => "KEYCODE_HOME",
        "menu" => "KEYCODE_MENU",
        "play_pause" | "playpause" => "KEYCODE_MEDIA_PLAY_PAUSE",
        "play" => "KEYCODE_MEDIA_PLAY",
        "pause" => "KEYCODE_MEDIA_PAUSE",
        "stop" => "KEYCODE_MEDIA_STOP",
        "next" => "KEYCODE_MEDIA_NEXT",
        "prev" | "previous" => "KEYCODE_MEDIA_PREVIOUS",
        "ff" => "KEYCODE_MEDIA_FAST_FORWARD",
        "rew" => "KEYCODE_MEDIA_REWIND",
        "vol_up" => "KEYCODE_VOLUME_UP",
        "vol_down" => "KEYCODE_VOLUME_DOWN",
        "mute" => "KEYCODE_VOLUME_MUTE",
        "search" => "KEYCODE_SEARCH",
        "settings" => "KEYCODE_SETTINGS",
        "guide" => "KEYCODE_GUIDE",
        "info" => "KEYCODE_INFO",
        "ch_up" => "KEYCODE_CHANNEL_UP",
        "ch_down" => "KEYCODE_CHANNEL_DOWN",
        "enter" => "KEYCODE_ENTER",
        "del" | "backspace" => "KEYCODE_DEL",
        "tab" => "KEYCODE_TAB",
        "input" | "tv_input" => "KEYCODE_TV_INPUT",
        "sleep" => "KEYCODE_SLEEP",
        "wakeup" | "wake" => "KEYCODE_WAKEUP",
        "captions" => "KEYCODE_CAPTIONS",
        "space" => "KEYCODE_SPACE",
        "page_up" => "KEYCODE_PAGE_UP",
        "page_down" => "KEYCODE_PAGE_DOWN",
        "move_end" => "KEYCODE_MOVE_END",
        d if d.len() == 1 && d.chars().all(|c| c.is_ascii_digit()) => {
            return Some(format!("KEYCODE_{d}"))
        }
        k if k.starts_with("keycode_")
            && k[8..]
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_') =>
        {
            return Some(name.to_uppercase())
        }
        k if !k.is_empty() && k.chars().all(|c| c.is_ascii_digit()) => return Some(k.to_string()),
        _ => return None,
    };
    Some(code.to_string())
}

pub fn expand_keys(spec: &str) -> Result<Vec<String>, String> {
    let mut v = vec![];
    for tok in spec.split_whitespace() {
        let (name, n) = match tok.split_once('*') {
            Some((k, n)) => (
                k,
                n.parse::<usize>()
                    .map_err(|_| format!("bad repeat in `{tok}`"))?,
            ),
            None => (tok, 1),
        };
        if n > 50 {
            return Err(format!("repeat {n} is too large (max 50)"));
        }
        let code = keycode(name).ok_or_else(|| format!("unknown key `{name}`"))?;
        for _ in 0..n {
            v.push(code.clone());
        }
    }
    if v.is_empty() {
        return Err("no keys".into());
    }
    if v.len() > 60 {
        return Err("too many keys in one call (max 60)".into());
    }
    Ok(v)
}

fn key(adb: &Adb, a: &Value) -> Result<String, String> {
    let keys = expand_keys(s(a, "keys").ok_or("keys is required")?)?;
    let delay = i(a, "delay_ms").unwrap_or(120).clamp(0, 5000) as u64;
    let long = b(a, "long").unwrap_or(false);
    if long && keys.len() != 1 {
        return Err("long press takes one key".into());
    }
    let mut pass = check_nobody_watches(adb, a)?;
    let mut checked = Instant::now();
    let mut fg = before_input(adb, &pass)?;
    if long {
        if guard::activates(&keys[0]) {
            check_push(adb, &fg)?;
        }
        act(
            adb,
            &pass,
            &format!("input keyevent --longpress {}", keys[0]),
        )?;
        log_action(&format!("key long {}", keys[0]));
        stamp(adb, &pass);
        return Ok(format!("long-pressed {}", keys[0]));
    }
    // One part for each key. With no delay, keys that keep the screen go together.
    let same =
        |x: &String, y: &String| delay == 0 && guard::keeps_screen(x) && guard::keeps_screen(y);
    let mut sent = 0;
    let mut ours = true;
    let mut result = Ok(());
    for part in keys.chunk_by(same) {
        if sent > 0 {
            let opened = !guard::keeps_screen(&keys[sent - 1]);
            // A key such as OK can open another app. Wait for it, then look again. A slow app can
            // come later, so look again before each push too.
            let wait = Duration::from_millis(if opened { delay.max(400) } else { delay });
            let again = checked.elapsed() + wait >= RECHECK;
            if again {
                stamp(adb, &pass);
            }
            std::thread::sleep(wait);
            if again {
                match check_nobody_watches(adb, a) {
                    // The call stays forced: a person watched when it started.
                    Ok(_) if pass.forced() => {}
                    Ok(p) => pass = p,
                    Err(e) => {
                        ours = false;
                        result = Err(e.replace("Nothing was sent", "The rest was not sent"));
                        break;
                    }
                }
                checked = Instant::now();
            }
            if opened || guard::activates(&part[0]) {
                match before_input(adb, &pass) {
                    Ok(f) => fg = f,
                    Err(e) => {
                        result = Err(e);
                        break;
                    }
                }
            }
        }
        let step = if guard::activates(&part[0]) {
            check_push(adb, &fg)
        } else {
            Ok(())
        };
        result = step.and_then(|_| {
            act(adb, &pass, &format!("input keyevent {}", part.join(" "))).map(|_| ())
        });
        if result.is_err() {
            break;
        }
        sent += part.len();
    }
    if sent > 0 && ours {
        stamp(adb, &pass);
    }
    if let Err(e) = result {
        log_action(&format!("key {} (stopped)", keys[..sent].join(" ")));
        return Err(format!("{e} ({sent} of {} keys were sent)", keys.len()));
    }
    log_action(&format!("key {}", keys.join(" ")));
    Ok(format!(
        "pressed {}",
        keys.iter()
            .map(|k| k.trim_start_matches("KEYCODE_"))
            .collect::<Vec<_>>()
            .join(" ")
    ))
}

// ---------- text, tap, select ----------

fn text(adb: &Adb, a: &Value) -> Result<String, String> {
    let t = a
        .get("text")
        .and_then(|v| v.as_str())
        .ok_or("text is required")?;
    if !t.chars().all(|c| c.is_ascii() && !c.is_ascii_control()) {
        return Err("only printable ASCII can be typed with adb input text (no app install allowed for other text)".into());
    }
    let pass = check_nobody_watches(adb, a)?;
    let fg = before_input(adb, &pass)?;
    let submit = b(a, "submit").unwrap_or(false);
    // A space or Enter pushes a button when the focus is not in a text field.
    if submit || t.contains(' ') {
        check_push(adb, &fg)?;
    }
    if b(a, "clear").unwrap_or(false) {
        act(adb, &pass, "input keyevent KEYCODE_MOVE_END")?;
        act(
            adb,
            &pass,
            &format!("input keyevent {}", vec!["KEYCODE_DEL"; 60].join(" ")),
        )?;
    }
    // One part for each space, because the screen can change after a space.
    // `%s` is a space for `input text` and has no escape, so a `%s` in the text goes in two parts.
    let parts = t.replace(' ', "\0 ").replace("%s", "%\0s");
    let mut sent = 0;
    let mut result = Ok(());
    for part in parts.split('\0').filter(|p| !p.is_empty()) {
        let arg = part.replace(' ', "%s");
        result = before_space(adb, &pass, sent > 0 && part.starts_with(' '))
            .and_then(|_| act(adb, &pass, &format!("input text {}", quote(&arg))).map(|_| ()));
        if result.is_err() {
            break;
        }
        sent += part.len();
    }
    if submit && result.is_ok() {
        result = before_space(adb, &pass, sent > 0)
            .and_then(|_| act(adb, &pass, "input keyevent KEYCODE_ENTER").map(|_| ()));
    }
    let clear = b(a, "clear").unwrap_or(false);
    // An empty text with no clear and no Enter gives the TV no input.
    if clear || sent > 0 || (submit && result.is_ok()) {
        stamp(adb, &pass);
    }
    log_action(&format!("text ({sent} chars)"));
    result.map_err(|e| format!("{e} ({sent} of {} characters were sent)", t.len()))?;
    Ok(format!(
        "typed {} chars{}",
        t.chars().count(),
        if submit { " and Enter" } else { "" }
    ))
}

/// Before a space or Enter that is not the first input of the call.
fn before_space(adb: &Adb, pass: &Pass, look: bool) -> Result<(), String> {
    if look {
        check_push(adb, &before_input(adb, pass)?)?;
    }
    Ok(())
}

fn tap(adb: &Adb, a: &Value) -> Result<String, String> {
    let pass = check_nobody_watches(adb, a)?;
    let mut seen = None;
    let (x, y, what) = if let Some(t) = s(a, "text") {
        let nodes = seen.insert(dump(adb)?);
        let n = ui::find(nodes, t).ok_or_else(|| format!("no element matches `{t}`"))?;
        let (x, y) = n.center();
        (x as i64, y as i64, format!("[{}] \"{}\"", n.idx, n.label()))
    } else {
        let x = i(a, "x").ok_or("text or x,y is required")?;
        let y = i(a, "y").ok_or("y is required")?;
        (x, y, String::new())
    };
    if !(0..=3840).contains(&x) || !(0..=2160).contains(&y) {
        return Err("coordinates out of range".into());
    }
    let fg = before_input(adb, &pass)?;
    if guard::needs_screen_check(&fg) {
        let nodes = match seen {
            Some(n) => n,
            None => dump(adb).map_err(|e| {
                format!("REFUSED by tv-mcp policy: the server cannot read this Settings screen, so it does not tap. {e}")
            })?,
        };
        on_screen(adb, &fg, &nodes).check_point((x as i32, y as i32))?;
    }
    act(adb, &pass, &format!("input tap {x} {y}"))?;
    stamp(adb, &pass);
    log_action(&format!("tap {x},{y} {what}"));
    Ok(format!("tapped {what} at {x},{y}"))
}

fn select(adb: &Adb, a: &Value) -> Result<String, String> {
    let q = s(a, "text").ok_or("text is required")?;
    let click = b(a, "click").unwrap_or(true);
    let max = i(a, "max_steps").unwrap_or(12).clamp(1, 40);
    let mut pass = check_nobody_watches(adb, a)?;
    let mut checked = Instant::now();
    before_input(adb, &pass)?;
    let mut path = vec![];
    let mut last_focus: Option<(i32, i32, i32, i32)> = None;
    let mut stuck = 0;
    for _ in 0..=max {
        if checked.elapsed() >= RECHECK {
            let p = check_nobody_watches(adb, a).map_err(|e| {
                if path.is_empty() {
                    e
                } else {
                    e.replace("Nothing was sent", "The rest was not sent")
                }
            })?;
            if !pass.forced() {
                pass = p;
            }
            checked = Instant::now();
        }
        let nodes = dump(adb)?;
        let t = ui::find(&nodes, q).ok_or_else(|| format!("no element matches `{q}`"))?;
        let target = t.focus_owner.map(|o| &nodes[o]).unwrap_or(t);
        let focused = nodes.iter().filter(|n| n.focused).last();
        let Some(f) = focused else {
            return Err("no element has focus; press a D-pad key first or use tap".into());
        };
        if target.focused || f.contains(target.center()) || target.contains(f.center()) {
            if click {
                check_push(adb, &foreground(adb))?;
                act(adb, &pass, "input keyevent KEYCODE_DPAD_CENTER")?;
                stamp(adb, &pass);
            }
            log_action(&format!(
                "select {q:?} via {} {}",
                path.join(" "),
                if click { "ok" } else { "" }
            ));
            return Ok(format!(
                "focused \"{}\" after {} moves ({}){}",
                target
                    .label()
                    .chars()
                    .take(60)
                    .collect::<String>()
                    .if_empty(&t.label()),
                path.len(),
                path.join(" "),
                if click { ", pressed OK" } else { "" }
            ));
        }
        if last_focus == Some(f.bounds) {
            stuck += 1;
            if stuck >= 2 {
                return Err(format!(
                    "focus does not move toward `{q}` (moves: {}). Try key or tap.",
                    path.join(" ")
                ));
            }
        } else {
            stuck = 0;
        }
        last_focus = Some(f.bounds);
        let (fx, fy) = f.center();
        let (tx, ty) = target.center();
        let (dx, dy) = (tx - fx, ty - fy);
        let fw = (f.bounds.2 - f.bounds.0).max(1);
        let fh = (f.bounds.3 - f.bounds.1).max(1);
        // Prefer the axis on which the target is outside the focused box.
        let vert_out = ty < f.bounds.1 || ty > f.bounds.3;
        let horiz_out = tx < f.bounds.0 || tx > f.bounds.2;
        let use_vert = if stuck > 0 {
            !(dy.abs() * fw >= dx.abs() * fh)
        } else if vert_out && horiz_out {
            dy.abs() * fw >= dx.abs() * fh
        } else {
            vert_out
        };
        let k = if use_vert {
            if dy > 0 {
                "down"
            } else {
                "up"
            }
        } else if dx > 0 {
            "right"
        } else {
            "left"
        };
        act(
            adb,
            &pass,
            &format!("input keyevent {}", keycode(k).unwrap()),
        )?;
        stamp(adb, &pass);
        path.push(k.to_string());
        std::thread::sleep(Duration::from_millis(250));
    }
    Err(format!(
        "did not reach `{q}` in {max} moves ({})",
        path.join(" ")
    ))
}

trait IfEmpty {
    fn if_empty(self, other: &str) -> String;
}
impl IfEmpty for String {
    fn if_empty(self, other: &str) -> String {
        if self.is_empty() {
            other.to_string()
        } else {
            self
        }
    }
}

// ---------- apps and launch ----------

fn launchable(adb: &Adb) -> Result<Vec<String>, String> {
    let mut v = vec![];
    for cat in [
        "android.intent.category.LEANBACK_LAUNCHER",
        "android.intent.category.LAUNCHER",
    ] {
        let o = adb.shell(&format!(
            "cmd package query-activities --brief -a android.intent.action.MAIN -c {cat}"
        ))?;
        for l in o.lines() {
            let l = l.trim();
            if l.contains('/') && !l.contains(' ') && !v.iter().any(|x: &String| x == l) {
                v.push(l.to_string());
            }
        }
    }
    Ok(v)
}

fn apps(adb: &Adb, a: &Value) -> Result<String, String> {
    let f = s(a, "filter").map(|x| x.to_lowercase());
    let lines: Vec<String> = if b(a, "all").unwrap_or(false) || b(a, "disabled").unwrap_or(false) {
        let flag = if b(a, "disabled").unwrap_or(false) {
            " -d"
        } else {
            ""
        };
        adb.shell(&format!("pm list packages{flag}"))?
            .lines()
            .filter_map(|l| l.strip_prefix("package:").map(|x| x.trim().to_string()))
            .collect()
    } else {
        launchable(adb)?
    };
    let mut out: Vec<String> = lines
        .into_iter()
        .filter(|l| {
            f.as_ref()
                .map(|f| l.to_lowercase().contains(f))
                .unwrap_or(true)
        })
        .collect();
    out.sort();
    Ok(format!("{} items\n{}", out.len(), out.join("\n")))
}

pub fn alias(name: &str) -> Option<&'static str> {
    Some(
        match name.to_lowercase().replace([' ', '-', '_'], "").as_str() {
            "youtube" | "smarttube" => "org.smarttube.stable",
            "youtubeofficial" | "youtubetv" => "com.google.android.youtube.tv",
            "netflix" => "com.netflix.ninja",
            "spotify" => "com.spotify.tv.android",
            "settings" => "com.android.tv.settings",
            "playstore" | "store" => "com.android.vending",
            "primevideo" | "prime" | "amazon" => "com.amazon.amazonvideo.livingroom",
            "disney" | "disneyplus" | "disney+" => "com.disney.disneyplus",
            "hulu" => "com.hulu.livingroomplus",
            "max" | "hbomax" => "com.wbd.stream",
            "plex" => "com.plexapp.android",
            "kodi" => "org.xbmc.kodi",
            "vlc" => "org.videolan.vlc",
            "home" | "launcher" => "com.google.android.apps.tv.launcherx",
            _ => return None,
        },
    )
}

fn launch(adb: &Adb, a: &Value) -> Result<String, String> {
    let uri = s(a, "uri");
    let action = s(a, "action");
    let comp = s(a, "component");
    let app = s(a, "app");
    let mut args: Vec<String> = vec![];
    let mut list = None;
    let mut desc = String::new();
    if let Some(c) = comp {
        args.extend(["-n".into(), c.to_string()]);
        desc.push_str(c);
    }
    if uri.is_some() || action.is_some() {
        args.extend([
            "-a".into(),
            action.unwrap_or("android.intent.action.VIEW").to_string(),
        ]);
        if let Some(u) = uri {
            args.extend(["-d".into(), u.to_string()]);
            desc.push_str(&format!(" {u}"));
        }
        if let (Some(p), None) = (app, comp) {
            let pkg = alias(p).unwrap_or(p);
            args.extend(["-p".into(), pkg.to_string()]);
        }
    } else if comp.is_none() {
        let p = app.ok_or("app, uri, action or component is required")?;
        // Refuse a system app before the server asks the TV.
        policy::check_start(&["-p", alias(p).unwrap_or(p)], None)?;
        let list = &*list.insert(launchable(adb)?);
        let pkg = alias(p).map(|x| x.to_string()).or_else(|| {
            let pl = p.to_lowercase();
            list.iter()
                .map(|l| l.split('/').next().unwrap_or(""))
                .find(|pk| *pk == pl || pk.contains(&pl))
                .map(|x| x.to_string())
        });
        let pkg = pkg.ok_or_else(|| format!("no launchable app matches `{p}`; see apps"))?;
        let c = list
            .iter()
            .find(|l| l.split('/').next() == Some(pkg.as_str()))
            .ok_or_else(|| {
                format!("`{pkg}` has no launcher activity (disabled or not installed?)")
            })?;
        args.extend(["-n".into(), c.clone()]);
        desc = c.clone();
    }
    let argv: Vec<&str> = args.iter().map(|s| s.as_str()).collect();
    policy::check_start(&argv, None)?;
    let cmd = match policy::check_start(&argv, Some(&[])) {
        Ok(c) => c,
        // Not an app that the policy names: then it must be on the launcher of the TV.
        Err(_) => {
            let on_tv = list.map_or_else(|| launchable(adb), Ok)?;
            policy::check_start(&argv, Some(&on_tv))?
        }
    };
    let pass = check_nobody_watches(adb, a)?;
    if opens_testapp(&cmd) {
        adb.testapp_dry(&pass)?;
    }
    let o = adb.act(&pass, &cmd)?;
    if failed(&o) {
        return Err(format!("launch failed: {}", o.trim()));
    }
    stamp(adb, &pass);
    log_action(&format!("launch {desc}"));
    Ok(format!("started {}", desc.trim()))
}

/// Did `am start` refuse?
fn failed(out: &str) -> bool {
    out.lines()
        .any(|l| l.starts_with("Error") || l.starts_with("Exception"))
}

/// Can what plays after this shell command be ours? Only input, a start of an activity that
/// Android did not refuse, and a dispatch of play. A stop or a broadcast starts nothing that
/// the server can see, so the last input stays with the person.
fn makes_it_ours(cmd: &Checked, out: &str) -> bool {
    let starts = |with: &str| cmd.line.starts_with(with);
    match cmd.effect {
        Effect::Input(_) => true,
        _ if starts("am start ") || starts("am start-activity ") => !failed(out),
        _ => starts("media dispatch play") || starts("cmd media_session dispatch play"),
    }
}

fn opens_testapp(cmd: &Checked) -> bool {
    let names = |w: &str| {
        w.starts_with("testapp:")
            || w.strip_prefix(guard::TESTAPP)
                .is_some_and(|r| r.is_empty() || r.starts_with('/') || r.starts_with('.'))
    };
    cmd.line.split(' ').any(|w| names(w.trim_matches('\'')))
}

// ---------- media ----------

fn media(adb: &Adb, a: &Value) -> Result<String, String> {
    let action = s(a, "action").ok_or("action is required")?;
    let level = i(a, "level");
    match (action, level) {
        ("status", _) => return state(adb),
        ("volume", None) => return volume(adb).map(|(v, m)| format!("volume {v}/{m}")),
        _ => {}
    }
    let pass = check_nobody_watches(adb, a)?;
    match action {
        "volume" => {
            let (old, max) = volume(adb)?;
            let l = level.unwrap_or(old).clamp(0, max);
            act(
                adb,
                &pass,
                &format!("cmd media_session volume --stream 3 --set {l}"),
            )?;
            log_action(&format!("volume {old} -> {l}"));
            Ok(format!("volume {old} -> {l} (max {max})"))
        }
        "vol_up" | "vol_down" | "mute" => {
            before_input(adb, &pass)?;
            act(
                adb,
                &pass,
                &format!("input keyevent {}", keycode(action).unwrap()),
            )?;
            stamp(adb, &pass);
            log_action(&format!("media {action}"));
            let v = volume(adb)
                .map(|(v, m)| format!("volume {v}/{m}"))
                .unwrap_or_default();
            Ok(format!("{action} sent. {v}"))
        }
        "play" | "pause" | "play-pause" | "stop" | "next" | "previous" | "fast-forward"
        | "rewind" => {
            // Key events reach the focused app first; `cmd media_session dispatch`
            // goes to the last media-button session, which can be another app.
            let k = match action {
                "play" => "KEYCODE_MEDIA_PLAY",
                "pause" => "KEYCODE_MEDIA_PAUSE",
                "play-pause" => "KEYCODE_MEDIA_PLAY_PAUSE",
                "stop" => "KEYCODE_MEDIA_STOP",
                "next" => "KEYCODE_MEDIA_NEXT",
                "previous" => "KEYCODE_MEDIA_PREVIOUS",
                "fast-forward" => "KEYCODE_MEDIA_FAST_FORWARD",
                _ => "KEYCODE_MEDIA_REWIND",
            };
            before_input(adb, &pass)?;
            act(adb, &pass, &format!("input keyevent {k}"))?;
            stamp(adb, &pass);
            log_action(&format!("media {action}"));
            let want = match action {
                "play" => Some("playing"),
                "pause" => Some("paused"),
                "stop" => Some("stopped"),
                _ => None,
            };
            let mut st = String::new();
            for _ in 0..6 {
                std::thread::sleep(Duration::from_millis(400));
                st = state(adb).unwrap_or_default();
                match want {
                    Some(w) if !st.contains(&format!(" {w}")) => continue,
                    _ => break,
                }
            }
            Ok(format!("{action} sent.\n{st}"))
        }
        x => Err(format!("unknown media action {x}")),
    }
}

// ---------- settings ----------

fn settings(adb: &Adb, a: &Value) -> Result<String, String> {
    let op = s(a, "op").ok_or("op is required")?;
    let ns = s(a, "ns").ok_or("ns is required")?;
    if !["system", "secure", "global"].contains(&ns) {
        return Err("ns must be system, secure or global".into());
    }
    let key = s(a, "key");
    let valid_key = |k: &str| {
        k.chars()
            .all(|c| c.is_ascii_alphanumeric() || "_.-:".contains(c))
    };
    match op {
        "list" => {
            let o = adb.shell(&format!("settings list {ns}"))?;
            let f = s(a, "filter").map(|x| x.to_lowercase());
            let v: Vec<&str> = o
                .lines()
                .filter(|l| {
                    f.as_ref()
                        .map(|f| l.to_lowercase().contains(f))
                        .unwrap_or(true)
                })
                .collect();
            Ok(format!("{} keys\n{}", v.len(), v.join("\n")))
        }
        "get" => {
            let k = key.ok_or("key is required")?;
            if !valid_key(k) {
                return Err("bad key".into());
            }
            Ok(format!(
                "{ns}/{k} = {}",
                adb.shell(&format!("settings get {ns} {k}"))?.trim()
            ))
        }
        "put" | "delete" => {
            let k = key.ok_or("key is required")?;
            if !valid_key(k) {
                return Err("bad key".into());
            }
            policy::check_setting(ns, k)?;
            let pass = check_nobody_watches(adb, a)?;
            let old = adb
                .shell(&format!("settings get {ns} {k}"))?
                .trim()
                .to_string();
            // Android shows a setting that is not there as `null`.
            let undo = if old == "null" {
                format!("settings delete {ns} {k}")
            } else {
                format!("settings put {ns} {k} {}", quote(&old))
            };
            if op == "put" {
                let v = a
                    .get("value")
                    .and_then(|v| {
                        v.as_str()
                            .map(|s| s.to_string())
                            .or_else(|| Some(v.to_string()))
                    })
                    .filter(|v| v != "null")
                    .ok_or("value is required")?;
                act(adb, &pass, &format!("settings put {ns} {k} {}", quote(&v)))?;
                let new = adb
                    .shell(&format!("settings get {ns} {k}"))?
                    .trim()
                    .to_string();
                log_action(&format!("settings put {ns} {k} {old:?} -> {new:?}"));
                Ok(format!("{ns}/{k}: {old} -> {new}. Undo: {undo}"))
            } else {
                act(adb, &pass, &format!("settings delete {ns} {k}"))?;
                log_action(&format!("settings delete {ns} {k} (was {old:?})"));
                Ok(format!("{ns}/{k} deleted (was {old}). Undo: {undo}"))
            }
        }
        x => Err(format!("unknown op {x}")),
    }
}

// ---------- logcat ----------

fn logcat(adb: &Adb, a: &Value) -> Result<String, String> {
    if b(a, "clear").unwrap_or(false) {
        let pass = check_nobody_watches(adb, a)?;
        act(adb, &pass, "logcat -c")?;
        log_action("logcat -c");
        return Ok("log buffer cleared".into());
    }
    let n = i(a, "lines").unwrap_or(60).clamp(1, 500) as usize;
    let level = s(a, "level").unwrap_or("V");
    if !["V", "D", "I", "W", "E", "F"].contains(&level) {
        return Err("bad level".into());
    }
    let spec = match s(a, "tag") {
        Some(t)
            if t.chars()
                .all(|c| c.is_ascii_alphanumeric() || "_.-".contains(c)) =>
        {
            format!("{t}:{level} '*:S'")
        }
        Some(_) => return Err("bad tag".into()),
        None => format!("'*:{level}'"),
    };
    let grep = s(a, "grep")
        .map(|g| regex::Regex::new(&format!("(?i){g}")))
        .transpose()
        .map_err(|e| format!("bad grep regex: {e}"))?;
    let fetch = if grep.is_some() { 5000 } else { n };
    let o = adb.shell_t(
        &format!("logcat -d -v time -t {fetch} {spec}"),
        Duration::from_secs(30),
    )?;
    let lines: Vec<&str> = o
        .lines()
        .filter(|l| !l.starts_with("--------- beginning"))
        .filter(|l| grep.as_ref().map(|g| g.is_match(l)).unwrap_or(true))
        .collect();
    let start = lines.len().saturating_sub(n);
    Ok(lines[start..]
        .iter()
        .map(|l| {
            if l.len() > 300 {
                &l[..l.char_indices().nth(300).map(|x| x.0).unwrap_or(l.len())]
            } else {
                l
            }
        })
        .collect::<Vec<_>>()
        .join("\n"))
}

// ---------- shell ----------

fn shell(adb: &Adb, a: &Value) -> Result<String, String> {
    let cmd = s(a, "cmd").ok_or("cmd is required")?;
    let max = i(a, "max_chars").unwrap_or(6000).clamp(200, 100_000) as usize;
    let cmd = policy::check(cmd)?;
    let o = if cmd.effect == Effect::Read {
        adb.shell_t(&cmd.line, Duration::from_secs(60))?
    } else {
        let pass = check_nobody_watches(adb, a)?;
        if cmd.effect == Effect::Change {
            adb.act(&pass, &cmd)?
        } else {
            before_shell(adb, &pass, &cmd)?;
            let o = adb.act(&pass, &cmd)?;
            if makes_it_ours(&cmd, &o) {
                stamp(adb, &pass);
            }
            o
        }
    };
    match &cmd.effect {
        Effect::Input(args) if args[0] == "text" => log_action("shell input text (not logged)"),
        _ => log_action(&format!("shell {}", cmd.line)),
    }
    if o.len() > max {
        let cut = o
            .char_indices()
            .take_while(|(i, _)| *i < max)
            .last()
            .map(|x| x.0)
            .unwrap_or(0);
        Ok(format!(
            "{}\n… truncated, {} of {} chars shown",
            &o[..cut],
            cut,
            o.len()
        ))
    } else if o.trim().is_empty() {
        Ok("(no output)".into())
    } else {
        Ok(o)
    }
}

/// The guards of the key and launch tools, for `input`, `am` and `media` in the shell.
fn before_shell(adb: &Adb, pass: &Pass, cmd: &Checked) -> Result<(), String> {
    let mut fg = String::new();
    if let Effect::Input(args) = &cmd.effect {
        let keys: &[String] = if args[0] == "keyevent" {
            &args[1..]
        } else {
            &[]
        };
        if keys
            .iter()
            .rev()
            .skip(1)
            .any(|k| k != "--longpress" && !guard::keeps_screen(k))
        {
            return Err("REFUSED by tv-mcp policy: a key in this command can open another screen before the next key. Use the key tool, it looks at the screen between the keys.".into());
        }
        fg = foreground(adb);
        if guard::needs_screen_check(&fg) {
            return Err("REFUSED by tv-mcp policy: no raw input on a Settings screen. Use key, select or tap: they refuse the reset and erase buttons.".into());
        }
    } else if !opens_testapp(cmd) {
        fg = foreground(adb);
    }
    if opens_testapp(cmd) || guard::is_testapp(&fg) {
        adb.testapp_dry(pass)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_expand() {
        assert_eq!(
            expand_keys("down*3 ok").unwrap(),
            vec!["KEYCODE_DPAD_DOWN"; 3]
                .into_iter()
                .chain(["KEYCODE_DPAD_CENTER"])
                .map(String::from)
                .collect::<Vec<_>>()
        );
        assert!(expand_keys("foo").is_err());
        assert!(expand_keys("KEYCODE_HOME; reboot").is_err());
        assert_eq!(keycode("7").unwrap(), "KEYCODE_7");
        assert_eq!(keycode("1593").unwrap(), "1593");
    }

    #[test]
    fn sessions_parse() {
        let d = "    org.smarttube.stable org.smarttube.stable/org.smarttube.stable (userId=0)\n      package=org.smarttube.stable\n      active=true\n      state=PlaybackState {state=2, position=356577, buffered position=392183, speed=0.0}\n      metadata: size=7, description=Big Buck Bunny, Part 1, null\n      package=com.netflix.ninja\n      active=false\n";
        let s = parse_sessions(d);
        assert_eq!(s.len(), 2);
        assert_eq!(s[0].state, "paused");
        assert_eq!(s[0].pos_s, Some(356));
        assert!(s[0].title.starts_with("Big Buck Bunny, Part 1"));
        assert!(s[0].active);
    }

    #[test]
    fn each_tool_that_changes_something_offers_force() {
        let d = definitions();
        let with: Vec<&str> = d
            .as_array()
            .unwrap()
            .iter()
            .filter(|t| t["inputSchema"]["properties"]["force"].is_object())
            .map(|t| t["name"].as_str().unwrap())
            .collect();
        assert_eq!(
            with,
            ["key", "text", "tap", "select", "launch", "media", "settings", "logcat", "shell"]
        );
        assert_eq!(d.as_array().unwrap().len(), 13);
    }

    #[test]
    fn launch_refuses_factory_before_adb() {
        let adb = Adb {
            serial: "none".into(),
            bin: "/bin/false".into(),
        };
        let r = launch(&adb, &json!({"component": "mediatek.factorymenu.ui/.Main"}));
        assert!(r.unwrap_err().contains("REFUSED"));
        let r = launch(
            &adb,
            &json!({"action": "android.intent.action.FACTORY_RESET"}),
        );
        assert!(r.unwrap_err().contains("REFUSED"));
        let r = settings(
            &adb,
            &json!({"op": "put", "ns": "global", "key": "adb_enabled", "value": "0"}),
        );
        assert!(r.unwrap_err().contains("REFUSED"));
        let r = shell(&adb, &json!({"cmd": "pm uninstall com.netflix.ninja"}));
        assert!(r.unwrap_err().contains("REFUSED"));
    }
}
