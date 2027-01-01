//! Safety policy: an allow list. Each command that goes to the TV passes through `check`.
//!
//! `check` reads the command, permits only programs, subcommands and options that this file
//! names, and gives the command back in quotes, so the TV runs exactly what was examined.
//! What the file does not name is refused. To permit a new command, add it here with a test in
//! `tests/shell.rs`.

use regex::Regex;
use std::sync::OnceLock;

type Res<T = ()> = Result<T, String>;

fn is(cell: &'static OnceLock<Regex>, pat: &str, s: &str) -> bool {
    cell.get_or_init(|| Regex::new(pat).expect("valid regex"))
        .is_match(s)
}

/// What a command does.
#[derive(Debug, Clone, PartialEq)]
pub enum Effect {
    /// It changes nothing.
    Read,
    /// It changes a value, for example a setting or the volume.
    Change,
    /// It starts or stops an app, or controls playback.
    Start,
    /// It sends keys, touches or text. The arguments of `input`.
    Input(Vec<String>),
}

/// A command that passed the policy.
#[derive(Debug, Clone, PartialEq)]
pub struct Checked {
    /// The command for the TV: the words that the policy read, quoted again.
    pub line: String,
    pub effect: Effect,
}

/// Check one shell command line.
pub fn check(cmd: &str) -> Res<Checked> {
    checked(cmd).map_err(refusal)
}

/// Check the arguments of `am start`, after `am start`. See `intent` for `launcher`.
pub fn check_start(args: &[&str], launcher: Option<&[String]>) -> Res<Checked> {
    intent(args, false, launcher).map_err(refusal)?;
    let line = ["am", "start"].iter().chain(args).map(|x| quote(x));
    Ok(Checked {
        line: line.collect::<Vec<_>>().join(" "),
        effect: Effect::Start,
    })
}

fn refusal(why: String) -> String {
    format!("REFUSED by tv-mcp policy: {why}")
}

fn checked(cmd: &str) -> Res<Checked> {
    let segs = split_pipeline(cmd)?;
    let mut effect = Effect::Read;
    let mut line = vec![];
    for (i, seg) in segs.iter().enumerate() {
        let argv: Vec<&str> = seg.iter().map(String::as_str).collect();
        if i == 0 {
            effect = program(argv[0], &argv[1..])?;
        } else {
            filter(argv[0], &argv[1..])?;
        }
        line.push(argv.iter().map(|a| quote(a)).collect::<Vec<_>>().join(" "));
    }
    Ok(Checked {
        line: line.join(" | "),
        effect,
    })
}

// ---------- words ----------

/// Split a command line into words like sh does, and into parts at an unquoted `|`.
/// Unquoted `; & < > ` $ ( ) * ? ~ { }` and control characters are refused.
fn split_pipeline(cmd: &str) -> Res<Vec<Vec<String>>> {
    if let Some(c) = cmd.chars().find(|c| c.is_control() && *c != '\t') {
        return Err(format!(
            "the character `{}` is refused: send one line",
            c.escape_debug()
        ));
    }
    let mut segs: Vec<Vec<String>> = vec![vec![]];
    let mut word: Option<String> = None;
    let mut chars = cmd.chars();
    while let Some(c) = chars.next() {
        match c {
            '\'' => {
                let w = word.get_or_insert_with(String::new);
                loop {
                    match chars.next().ok_or("unclosed single quote")? {
                        '\'' => break,
                        x => w.push(x),
                    }
                }
            }
            '"' => {
                let w = word.get_or_insert_with(String::new);
                loop {
                    match chars.next().ok_or("unclosed double quote")? {
                        '"' => break,
                        '\\' => match chars.next().ok_or("unclosed double quote")? {
                            x if "\"\\$`".contains(x) => w.push(x),
                            x => w.extend(['\\', x]),
                        },
                        x if "$`".contains(x) => {
                            return Err("`$` and backticks are refused inside double quotes; use single quotes for plain text".into())
                        }
                        x => w.push(x),
                    }
                }
            }
            '\\' => {
                let x = chars.next().ok_or("a `\\` at the end is refused")?;
                word.get_or_insert_with(String::new).push(x);
            }
            ' ' | '\t' | '|' => {
                let seg = segs.last_mut().expect("never empty");
                seg.extend(word.take());
                if c == '|' {
                    if seg.is_empty() {
                        return Err("an empty part before `|` is refused".into());
                    }
                    segs.push(vec![]);
                }
            }
            c if ";&<>`$()*?~{}".contains(c) => {
                return Err(format!(
                    "the character `{c}` is refused outside quotes: send one plain command (a pipe into {} is allowed)",
                    FILTERS
                ))
            }
            _ => word.get_or_insert_with(String::new).push(c),
        }
    }
    let seg = segs.last_mut().expect("never empty");
    seg.extend(word);
    if seg.is_empty() {
        return Err("an empty command is refused".into());
    }
    Ok(segs)
}

/// Quote one argument for the TV shell.
pub fn quote(s: &str) -> String {
    if !s.is_empty()
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_./:=@%+,".contains(c))
    {
        s.to_string()
    } else {
        format!("'{}'", s.replace('\'', r"'\''"))
    }
}

fn number(s: &str) -> bool {
    static R: OnceLock<Regex> = OnceLock::new();
    is(&R, r"^[+-]?\d{1,12}$", s)
}

/// A name without a special meaning: a package, a service, a property, a verb.
fn plain(s: &str) -> bool {
    static R: OnceLock<Regex> = OnceLock::new();
    is(&R, r"^[A-Za-z0-9_][A-Za-z0-9_.:/$@-]*$", s)
}

/// The options that were found, and the other arguments.
#[derive(Default)]
struct Args<'a> {
    opts: Vec<(String, Option<&'a str>)>,
    pos: Vec<&'a str>,
}

impl<'a> Args<'a> {
    fn has(&self, o: &str) -> bool {
        self.opts.iter().any(|(k, _)| k == o)
    }
    fn get(&self, o: &str) -> Option<&'a str> {
        self.opts.iter().rev().find(|(k, _)| k == o)?.1
    }
}

/// Read the options of a unix program. `short` has one letter for each option: `:` after it means
/// a value, `#` a number. `0` permits the form `-20`. `long` names the long options, with `=` at
/// the end for a value. An option that is not named is refused.
fn unix<'a>(prog: &str, args: &[&'a str], short: &str, long: &[&str]) -> Res<Args<'a>> {
    let no = |o: &str| {
        format!(
            "the option `{o}` of `{prog}` is not in the allow list (allowed: {short} {})",
            long.join(" ")
        )
    };
    let mut out = Args::default();
    let mut it = args.iter().copied();
    while let Some(a) = it.next() {
        if a == "--" {
            out.pos.extend(it);
            break;
        }
        // The next argument is the value of an option. It cannot look like an option.
        let mut next = |o: &str| {
            it.next()
                .filter(|v| !v.starts_with('-'))
                .ok_or(format!("the option `{o}` of `{prog}` needs a value"))
        };
        if a.starts_with("--") {
            let (name, value) = match a.split_once('=') {
                Some((n, v)) => (n, Some(v)),
                None => (a, None),
            };
            if long.contains(&name) && value.is_none() {
                out.opts.push((name.into(), None));
            } else if long.iter().any(|l| l.strip_suffix('=') == Some(name)) {
                // toybox reads the value of `--color` only after `=`.
                let v = match value {
                    None if name == "--color" => return Err(no(a)),
                    None => next(name)?,
                    Some(v) => v,
                };
                out.opts.push((name.into(), Some(v)));
            } else {
                return Err(no(a));
            }
        } else if a.len() > 1 && a.starts_with('-') {
            if short.contains('0') && number(a) {
                out.opts.push(("n".into(), Some(&a[1..])));
                continue;
            }
            let mut rest = &a[1..];
            while let Some(c) = rest.chars().next() {
                rest = &rest[c.len_utf8()..];
                let at = short.find(c).filter(|_| c.is_ascii_alphanumeric());
                let kind = short[at.ok_or_else(|| no(a))? + 1..].chars().next();
                if !matches!(kind, Some(':' | '#')) {
                    out.opts.push((c.into(), None));
                    continue;
                }
                let v = if rest.is_empty() { next(a)? } else { rest };
                if kind == Some('#') && !number(v) {
                    return Err(format!("the option `-{c}` of `{prog}` needs a number"));
                }
                out.opts.push((c.into(), Some(v)));
                break;
            }
        } else {
            out.pos.push(a);
        }
    }
    Ok(out)
}

/// Read the options of an Android command (`am`, `pm`). Each option is one word.
fn words<'a>(prog: &str, args: &[&'a str], flags: &[&str], valued: &[&str]) -> Res<Args<'a>> {
    let mut out = Args::default();
    let mut it = args.iter().copied();
    while let Some(a) = it.next() {
        if flags.contains(&a) {
            out.opts.push((a.into(), None));
        } else if valued.contains(&a) {
            let v = it.next().ok_or(format!("`{a}` needs a value"))?;
            out.opts.push((a.into(), Some(v)));
        } else if a.starts_with('-') {
            return Err(format!(
                "the option `{a}` of `{prog}` is not in the allow list (allowed: {} {})",
                flags.join(" "),
                valued.join(" ")
            ));
        } else {
            out.pos.push(a);
        }
    }
    if out
        .get("--user")
        .is_some_and(|u| u != "0" && u != "current")
    {
        return Err("only `--user 0` and `--user current` are allowed".into());
    }
    Ok(out)
}

/// The command ends here.
fn nothing_more(what: &str, rest: &[&str]) -> Res {
    match rest.first() {
        None => Ok(()),
        Some(x) => Err(format!("`{what}` with `{x}` is not in the allow list")),
    }
}

// ---------- unix programs ----------

const FILTERS: &str = "grep, head, tail, wc, sort, cut";
const GREP: &str = "EFHhiLlnoqvwxcsm#A#B#C#e:";
const GREP_LONG: &[&str] = &["--color="];

/// A program after a pipe. It reads only the pipe, so it gets no file.
fn filter(prog: &str, args: &[&str]) -> Res {
    let (short, long) = match prog {
        "grep" => (GREP, GREP_LONG),
        "head" | "tail" => ("0n#c#q", &[][..]),
        "wc" => ("clmwL", &[][..]),
        "sort" => ("bdfghiMnrsuVk:t:", &[][..]),
        "cut" => ("b:c:f:d:s", &[][..]),
        _ => {
            return Err(format!(
                "`{prog}` after a pipe is refused; only {FILTERS} can follow a pipe"
            ))
        }
    };
    let a = unix(prog, args, short, long)?;
    let pattern = usize::from(prog == "grep" && !a.has("e"));
    if a.pos.len() < pattern {
        return Err("`grep` needs a pattern".into());
    }
    nothing_more(&format!("{prog} after a pipe"), &a.pos[pattern..])
}

/// A file that a program can read. Devices are refused: a read of an input device does not end.
fn file(p: &str) -> Res {
    let mut parts = p.split('/').filter(|x| !x.is_empty() && *x != ".");
    if parts.clone().any(|x| x == "..") {
        return Err(format!("`..` in the path `{p}` is refused"));
    }
    let top = parts.next();
    // In /proc, `root` and `cwd` are links to `/`.
    let link = top == Some("proc") && parts.any(|x| x == "root" || x == "cwd");
    if top == Some("dev") || link {
        return Err(format!("the device `{p}` is refused"));
    }
    Ok(())
}

fn files(prog: &str, paths: &[&str]) -> Res {
    if paths.is_empty() {
        return Err(format!("`{prog}` needs a file"));
    }
    paths.iter().try_for_each(|p| file(p))
}

/// Programs that only read, with the options that are allowed. The arguments can be all words.
const READERS: &[(&str, &str, &[&str])] = &[
    ("df", "HhkPai", &[]),
    ("du", "abcd#hHkKLlmsx", &[]),
    ("echo", "neE", &[]),
    ("free", "hbkmgt", &[]),
    ("getprop", "", &[]),
    ("id", "GgnruZ", &[]),
    ("ls", "1aAcCdfFghHiklLmnopqrRsStuUxXZ", &["--color="]),
    ("netstat", "tulnapWrexw", &[]),
    ("nproc", "", &["--all"]),
    ("pgrep", "flnoxau:P:", &[]),
    ("pidof", "s", &[]),
    ("ps", "AaeflTMZdnwO:o:p:u:U:g:G:k:s:t:P:", &[]),
    ("readlink", "fnemq", &[]),
    ("stat", "c:fLt", &[]),
    ("uname", "asnrvmo", &[]),
    ("uptime", "", &[]),
    ("which", "a", &[]),
    ("whoami", "", &[]),
];

/// Programs that read the content of files.
const FILE_READERS: &[(&str, &str)] = &[
    ("cat", "etuv"),
    ("head", "0n#c#qv"),
    ("md5sum", "b"),
    ("sha256sum", "b"),
    ("tail", "0n#c#qv"),
    ("wc", "clmwL"),
];

/// Why a known program is refused. This list gives only the reason: a program that is in no list
/// is refused too.
const WHY: &[(&str, &str)] = &[
    (
        "sh bash mksh su env xargs nohup timeout time nice ionice command exec eval setsid awk sed busybox run-as app_process linker linker64 taskset watch logwrapper inotifyd nsenter unshare chroot chrt strace flock perl python python3 nc if while until ! . source trap builtin",
        "it can start another program, which the policy cannot see. Send the command itself (each command stops after 60 s)",
    ),
    (
        "rm rmdir mv cp chmod chown ln touch mkdir truncate tee dd tar gzip gunzip unlink",
        "it changes files on the TV",
    ),
    (
        "reboot shutdown recovery wipe uncrypt bu bmgr",
        "it can restart or erase the TV",
    ),
    (
        "svc ifconfig rfkill iptables",
        "it can cut the network, adb or the remote",
    ),
    (
        "setprop start stop setenforce kill killall pkill",
        "it can stop Android or adb. To stop an app, use `am force-stop PACKAGE`",
    ),
    ("sendevent uinput hid", "it sends input past the guards. Use the key tool"),
    ("monkey", "it sends random input. Use the launch tool"),
    ("rg egrep fgrep", "use `grep -E` or `grep -F`"),
];

fn program(prog: &str, args: &[&str]) -> Res<Effect> {
    if let Some((_, short, long)) = READERS.iter().find(|(p, ..)| *p == prog) {
        unix(prog, args, short, long)?;
        return Ok(Effect::Read);
    }
    if let Some((_, short)) = FILE_READERS.iter().find(|(p, _)| *p == prog) {
        files(prog, &unix(prog, args, short, &[])?.pos)?;
        return Ok(Effect::Read);
    }
    let read = |r: Res| r.map(|()| Effect::Read);
    match prog {
        "am" => am(args),
        "cmd" => cmd(args),
        "content" => read(content(args)),
        "date" => read(date(args)),
        "device_config" => read(verbs(prog, args, &["get", "list"])),
        "dumpsys" => read(dumpsys(args)),
        "find" => read(find(args)),
        "grep" => {
            let a = unix(prog, args, &format!("rR{GREP}"), GREP_LONG)?;
            let pattern = usize::from(!a.has("e")).min(a.pos.len());
            read(files(prog, &a.pos[pattern..]))
        }
        "ime" => read(verbs(prog, args, &["list"])),
        "input" => input(args),
        "ip" => read(ip(args)),
        "logcat" => logcat(args),
        "media" => media_session(args),
        "ping" => read(ping(args)),
        "pm" => read(pm(args)),
        "screencap" => {
            let a = unix(prog, args, "pd#", &[])?;
            read(
                nothing_more("screencap", &a.pos)
                    .map_err(|e| format!("{e}: it writes a file. Use the screen tool")),
            )
        }
        "screenrecord" => read(screenrecord(args)),
        "service" => read(verbs(prog, args, &["list", "check"])),
        "settings" => settings(args),
        "sm" => read(verbs(
            prog,
            args,
            &[
                "list-volumes",
                "list-disks",
                "get-primary-storage-uuid",
                "has-adoptable",
            ],
        )),
        "toybox" if args.is_empty() || args == ["--help"] => Ok(Effect::Read),
        "toybox" => Err("`toybox NAME` is refused: send the command without `toybox`".into()),
        "top" => {
            let a = unix(prog, args, "bHqn#m#d#s#o:p:u:k:O:", &[])?;
            if !a.has("n") {
                return Err("`top` needs `-n 1`, because it does not end without it".into());
            }
            read(nothing_more("top", &a.pos))
        }
        "uiautomator" => match args {
            ["dump", "/dev/tty"] | ["dump", "--compressed", "/dev/tty"] => Ok(Effect::Read),
            _ => Err(
                "only `uiautomator dump /dev/tty` is allowed. The ui tool reads the screen".into(),
            ),
        },
        "wm" => read(wm(args)),
        _ => Err(unknown(prog)),
    }
}

fn unknown(prog: &str) -> String {
    let base = prog.rsplit('/').next().unwrap_or(prog);
    if let Some((_, why)) = WHY.iter().find(|(l, _)| l.split(' ').any(|p| p == base)) {
        return format!("`{base}` is refused: {why}");
    }
    if prog.contains('/') {
        return format!("`{prog}` is refused: send the program name without a path");
    }
    let known = READERS.iter().map(|p| p.0);
    let known = known.chain(FILE_READERS.iter().map(|p| p.0));
    format!(
        "`{prog}` is not in the allow list of the shell tool (allowed: am, cmd, content, date, device_config, dumpsys, find, grep, ime, input, ip, logcat, media, ping, pm, screencap, service, settings, sm, top, wm, {})",
        known.collect::<Vec<_>>().join(", ")
    )
}

/// A command with a verb that reads. The other arguments must be plain names.
fn verbs(prog: &str, args: &[&str], allowed: &[&str]) -> Res {
    let verb = args.first().copied().unwrap_or("");
    if !allowed.contains(&verb) {
        return Err(format!(
            "`{prog} {verb}` is not in the allow list (allowed: {})",
            allowed.join(", ")
        ));
    }
    let more = args[1..].iter().find(|a| !plain(a)).copied();
    nothing_more(&format!("{prog} {verb}"), more.as_slice())
}

/// `date` with a number sets the clock.
fn date(args: &[&str]) -> Res {
    let a = unix("date", args, "u", &[])?;
    match a.pos[..] {
        [] => Ok(()),
        [f] if f.starts_with('+') => Ok(()),
        _ => Err("only `date` and `date +FORMAT` are allowed".into()),
    }
}

fn find(args: &[&str]) -> Res {
    let n = args.iter().take_while(|a| !a.starts_with('-')).count();
    files("find", &args[..n])?;
    for t in args[n..].chunks(2) {
        let ok = match t {
            ["-maxdepth" | "-mindepth" | "-mtime" | "-mmin", v] => number(v),
            ["-name" | "-iname" | "-path" | "-size", v] => !v.starts_with('-'),
            ["-type", v] => ["f", "d", "l"].contains(v),
            _ => false,
        };
        if !ok {
            return Err(format!(
                "`find {}` is not in the allow list (allowed: -name, -iname, -path, -type, -size, -mtime, -mmin, -maxdepth, -mindepth). -exec and -delete are refused",
                t.join(" ")
            ));
        }
    }
    Ok(())
}

fn ip(args: &[&str]) -> Res {
    let n = args.iter().take_while(|a| a.starts_with('-')).count();
    let options = ["-4", "-6", "-br", "-o", "-s", "-d"];
    if let Some(o) = args[..n].iter().find(|o| !options.contains(o)) {
        return Err(format!("the option `{o}` of `ip` is not in the allow list"));
    }
    let ok = match &args[n..] {
        ["addr" | "address" | "a" | "link" | "l" | "route" | "r" | "rule" | "neigh" | "n", rest @ ..] => {
            match rest {
                [] | ["show" | "list"] => true,
                ["show" | "list", "dev", d] | ["show" | "list", d] => plain(d),
                ["show" | "list", "table", t] => plain(t),
                _ => false,
            }
        }
        _ => false,
    };
    if ok {
        Ok(())
    } else {
        Err("only the read forms of `ip` are allowed: addr, link, route, rule and neigh, with `show`".into())
    }
}

fn ping(args: &[&str]) -> Res {
    let a = unix("ping", args, "46nqc#W#w#i#s#", &[])?;
    let count = a.get("c").and_then(|c| c.parse::<u32>().ok());
    if !count.is_some_and(|c| (1..=10).contains(&c)) {
        return Err("`ping` needs `-c 1` to `-c 10`".into());
    }
    match a.pos[..] {
        [h] if plain(h) => Ok(()),
        _ => Err("`ping` needs one host".into()),
    }
}

fn logcat(args: &[&str]) -> Res<Effect> {
    let a = unix(
        "logcat",
        args,
        "cdgsSDLv:t:T:b:e:m#",
        &[
            "--pid=",
            "--uid=",
            "--clear",
            "--last",
            "--regex=",
            "--format=",
            "--buffer=",
        ],
    )?;
    static R: OnceLock<Regex> = OnceLock::new();
    let spec = |s: &&&str| !is(&R, r"^[^\s:]+(:[VDIWEFSvdiwefs*])?$", s);
    nothing_more("logcat", a.pos.iter().find(spec).copied().as_slice())?;
    if a.has("c") || a.has("--clear") {
        return Ok(Effect::Change);
    }
    if !["d", "t", "g", "S", "L", "--last"].iter().any(|o| a.has(o)) {
        return Err("`logcat` needs `-d`, because it does not end without it".into());
    }
    Ok(Effect::Read)
}

fn screenrecord(args: &[&str]) -> Res {
    let long = [
        "--size=",
        "--bit-rate=",
        "--time-limit=",
        "--output-format=",
    ];
    let a = unix("screenrecord", args, "", &long)?;
    let time = a.get("--time-limit").and_then(|t| t.parse::<u32>().ok());
    if a.pos == ["-"] && time.is_some_and(|t| t <= 10) {
        Ok(())
    } else {
        Err("`screenrecord` into a file is refused. Use the screen tool".into())
    }
}

// ---------- Android commands ----------

/// `cmd SERVICE ...`. An option before the service (`-w`) is refused.
fn cmd(args: &[&str]) -> Res<Effect> {
    let Some((svc, rest)) = args.split_first() else {
        return Err("`cmd` needs a service".into());
    };
    let reads: &[&str] = match *svc {
        "-l" => return nothing_more("cmd -l", rest).map(|_| Effect::Read),
        "activity" => return am(rest),
        "input" => return input(rest),
        "media_session" => return media_session(rest),
        "package" => return pm(rest).map(|_| Effect::Read),
        "settings" => return settings(rest),
        "window" => return wm(rest).map(|_| Effect::Read),
        "appops" => &["get", "query-op"],
        "device_config" => &["get", "list"],
        "input_method" => &["list"],
        "overlay" => &["list", "dump"],
        "role" => &["get-role-holders"],
        "user" => &["list"],
        "wifi" => &["status", "list-networks", "list-scan-results"],
        s if s.starts_with('-') => {
            return Err(format!("`cmd {s}` is refused: name the service first"))
        }
        s => {
            return Err(format!(
                "`cmd {s}` is not in the allow list (allowed: activity, appops, device_config, input, input_method, media_session, overlay, package, role, settings, user, wifi, window; read other services with `dumpsys {s}`)"
            ))
        }
    };
    verbs(&format!("cmd {svc}"), rest, reads).map(|_| Effect::Read)
}

fn wm(args: &[&str]) -> Res {
    match args {
        ["size" | "density"] => Ok(()),
        _ => Err("only `wm size` and `wm density` without a value are allowed".into()),
    }
}

fn pm(args: &[&str]) -> Res {
    let verb = args.first().copied().unwrap_or("");
    let rest = args.get(1..).unwrap_or_default();
    let a = match verb {
        "list" => words(
            "pm list",
            rest,
            &["-f", "-d", "-e", "-s", "-3", "-i", "-l", "-u", "-U", "-g", "--show-versioncode", "--apex-only"],
            &["--user", "--uid"],
        )?,
        "path" | "dump" | "has-feature" | "get-install-location" => {
            words("pm", rest, &[], &["--user"])?
        }
        "resolve-activity" | "query-activities" | "query-services" | "query-receivers" => words(
            "pm",
            rest,
            &["--brief", "--components"],
            &["--user", "-a", "-c", "-d", "-n", "-p", "-t"],
        )?,
        _ => return Err(format!("`pm {verb}` is not in the allow list (allowed: list, path, dump, has-feature, resolve-activity, query-activities, query-services, query-receivers). A change of a package (install, uninstall, disable, enable, clear, grant) is for a person: do it by hand with adb")),
    };
    let what = [
        "packages",
        "features",
        "libraries",
        "permissions",
        "permission-groups",
        "users",
        "instrumentation",
    ];
    if verb == "list" && !a.pos.first().is_some_and(|w| what.contains(w)) {
        return Err(format!("`pm list` can show: {}", what.join(", ")));
    }
    // `pm dump write` is `dumpsys package write`.
    let app = |p: &str| verb != "dump" || p.contains('.');
    let bad = a.pos.iter().find(|p| !plain(p) || !app(p)).copied();
    nothing_more(&format!("pm {verb}"), bad.as_slice())
}

/// `dumpsys SERVICE`. Some services take commands as arguments (`battery set level 1`), so only
/// the arguments below are allowed.
fn dumpsys(args: &[&str]) -> Res {
    let a = match args {
        ["-l"] => return Ok(()),
        ["-t", n, rest @ ..] if number(n) => rest,
        _ => args,
    };
    let Some((svc, rest)) = a.split_first() else {
        return Err("`dumpsys` needs a service. `dumpsys -l` lists them".into());
    };
    if !plain(svc) {
        return Err(format!("`dumpsys {svc}` is not in the allow list"));
    }
    let app = |s: &str| plain(s) && s.contains('.');
    let ok = match (*svc, rest) {
        (_, []) => true,
        ("activity", ["service" | "provider" | "package", x]) => plain(x),
        ("activity", ["-a", x] | [x] | [x, "-a"]) => [
            "a",
            "activities",
            "top",
            "recents",
            "r",
            "services",
            "s",
            "processes",
            "p",
            "broadcasts",
            "b",
            "intents",
            "i",
            "providers",
            "prov",
            "oom",
            "o",
            "containers",
            "starter",
            "lastanr",
            "settings",
        ]
        .contains(x),
        ("activity", ["services" | "broadcasts" | "processes" | "activities", x]) => app(x),
        ("package", [x]) => {
            app(x)
                || [
                    "queries",
                    "packages",
                    "permissions",
                    "features",
                    "libraries",
                    "resolvers",
                    "preferred",
                    "users",
                    "shared-users",
                    "verifiers",
                    "version",
                ]
                .contains(x)
        }
        ("window", ["-a", x] | [x]) => [
            "windows", "w", "displays", "d", "policy", "p", "tokens", "t", "sessions", "s",
            "visible", "all", "a", "lastanr", "input",
        ]
        .contains(x),
        ("meminfo", x) => x
            .iter()
            .all(|x| app(x) || number(x) || ["-a", "-s", "-S", "-c", "--package"].contains(x)),
        ("gfxinfo", [x] | [x, "framestats"]) => app(x),
        ("SurfaceFlinger", ["--list" | "--display-id"]) => true,
        ("batterystats", ["--charged"]) => true,
        ("batterystats" | "procstats" | "usagestats" | "jobscheduler" | "notification", [x]) => {
            app(x)
        }
        _ => false,
    };
    if ok {
        Ok(())
    } else {
        Err(format!("`dumpsys {svc} {}` is not in the allow list: an argument can be a command. Send `dumpsys {svc}` with a pipe into grep", rest.join(" ")))
    }
}

fn content(args: &[&str]) -> Res {
    match args.first() {
        Some(&"query") => {
            let a = words("content query", &args[1..], &[], &["--user", "--uri", "--projection", "--where", "--sort"])?;
            nothing_more("content query", &a.pos)
        }
        _ => Err("only `content query` is allowed. The other verbs can change data; use the settings tool for a setting".into()),
    }
}

/// `media` and `cmd media_session`.
fn media_session(args: &[&str]) -> Res<Effect> {
    let verb = args.first().copied().unwrap_or("");
    let rest = args.get(1..).unwrap_or_default();
    match (verb, rest) {
        ("list-sessions", []) => Ok(Effect::Read),
        (
            "dispatch",
            ["play" | "pause" | "play-pause" | "stop" | "next" | "previous" | "rewind"
            | "fast-forward" | "mute"],
        ) => Ok(Effect::Start),
        ("volume", _) => {
            let a = words(
                "media volume",
                rest,
                &["--get", "--show"],
                &["--stream", "--set", "--adj"],
            )?;
            nothing_more("media volume", &a.pos)?;
            let n = |o: &str| a.get(o).is_none_or(number);
            if !n("--stream")
                || !n("--set")
                || a.get("--adj")
                    .is_some_and(|x| !["raise", "lower", "same"].contains(&x))
            {
                return Err("a volume is a number, and `--adj` is raise, lower or same".into());
            }
            if a.has("--set") || a.has("--adj") || a.has("--show") {
                Ok(Effect::Change)
            } else {
                Ok(Effect::Read)
            }
        }
        _ => Err(format!(
            "`media {}` is not in the allow list (allowed: list-sessions, dispatch KEY, volume)",
            args.join(" ")
        )),
    }
}

/// `input keyevent|text|tap|swipe`. The guards in tools.rs examine the result.
fn input(args: &[&str]) -> Res<Effect> {
    static R: OnceLock<Regex> = OnceLock::new();
    let key = |k: &&str| is(&R, r"^([0-9]{1,4}|[A-Z][A-Z0-9_]*)$", k);
    let point = |v: &[&str]| v.iter().all(|n| number(n) && !n.starts_with('-'));
    let ok = match args {
        ["keyevent", "--longpress", k] => key(k),
        ["keyevent", keys @ ..] => !keys.is_empty() && keys.iter().all(key),
        ["text", _] => true,
        ["tap", p @ ..] => p.len() == 2 && point(p),
        ["swipe", p @ ..] => (4..=5).contains(&p.len()) && point(p),
        _ => false,
    };
    if let ["keyevent", "--longpress", k] = args {
        crate::guard::long_press(k)?;
    }
    if !ok {
        return Err("only `input keyevent KEY...`, `input keyevent --longpress KEY`, `input text`, `input tap X Y` and `input swipe` are allowed".into());
    }
    Ok(Effect::Input(args.iter().map(|a| a.to_string()).collect()))
}

// ---------- settings ----------

/// The settings that the server can change. All other keys are refused, because a wrong key can
/// cut adb, the network, the setup or the package safety.
const WRITABLE: &[(&str, &[&str])] = &[
    (
        "system",
        &[
            "font_scale",
            "screen_brightness",
            "screen_brightness_mode",
            "screen_off_timeout",
            "sound_effects_enabled",
            "time_12_24",
        ],
    ),
    (
        "secure",
        &[
            "screensaver_activate_on_dock",
            "screensaver_activate_on_sleep",
            "screensaver_components",
            "screensaver_enabled",
            "sleep_timeout",
        ],
    ),
    (
        "global",
        &[
            "animator_duration_scale",
            "auto_time",
            "auto_time_zone",
            "transition_animation_scale",
            "window_animation_scale",
        ],
    ),
];

pub fn check_setting(ns: &str, key: &str) -> Res {
    if WRITABLE
        .iter()
        .any(|(n, keys)| *n == ns && keys.contains(&key))
    {
        return Ok(());
    }
    let all = WRITABLE
        .iter()
        .map(|(n, keys)| format!("{n}: {}", keys.join(", ")));
    Err(refusal(format!(
        "a change of the setting `{ns} {key}` is refused, because a wrong key can cut adb, the network or the setup. The server can change only: {}",
        all.collect::<Vec<_>>().join("; ")
    )))
}

fn settings(args: &[&str]) -> Res<Effect> {
    // Android accepts `--user N` at each place before the key.
    let mut w: Vec<&str> = vec![];
    let mut it = args.iter().copied();
    while w.len() < 3 {
        match it.next() {
            Some("--user") => {
                words(
                    "settings",
                    &["--user", it.next().unwrap_or("")],
                    &[],
                    &["--user"],
                )?;
            }
            Some(a) if plain(a) => w.push(a),
            Some(a) => return Err(format!("`settings` with `{a}` is not in the allow list")),
            None => break,
        }
    }
    let rest: Vec<&str> = it.collect();
    match (&w[..], &rest[..]) {
        (["list", "system" | "secure" | "global"], []) => Ok(Effect::Read),
        (["get", "system" | "secure" | "global", _], []) => Ok(Effect::Read),
        (["put", ns, key], [v]) if !v.starts_with("--") => {
            check_setting(ns, key).map(|_| Effect::Change)
        }
        (["delete", ns, key], []) => check_setting(ns, key).map(|_| Effect::Change),
        _ => Err("only these forms are allowed: `settings list NS`, `settings get NS KEY`, `settings put NS KEY VALUE`, `settings delete NS KEY`".into()),
    }
}

// ---------- apps and intents ----------

const OWN: &str = "org.example.";
const TV_SETTINGS: &str = "com.android.tv.settings";

/// Apps that the server can start and stop.
const APPS: &[&str] = &[
    "com.amazon.amazonvideo.livingroom",
    "com.apple.atve.androidtv.appletv",
    "com.crunchyroll.crunchyroid",
    "com.disney.disneyplus",
    "com.google.android.play.games",
    "com.google.android.youtube.tv",
    "com.google.android.youtube.tvmusic",
    "com.google.android.youtube.tvunplugged",
    "com.haystack.android",
    "com.hulu.livingroomplus",
    "com.netflix.ninja",
    "com.plexapp.android",
    "com.spotify.tv.android",
    "com.tubitv",
    "com.wbd.stream",
    "org.smarttube.stable",
    "org.videolan.vlc",
    "org.xbmc.kodi",
    "org.zwanoo.android.speedtest",
    "tv.pluto.android",
];

/// Apps that the server can start, but not stop: the TV needs them.
const OPEN_ONLY: &[&str] = &[
    "com.android.vending",
    "com.google.android.apps.tv.launcherx",
    "com.spocky.projengmenu",
];

fn known_app(pkg: &str) -> bool {
    pkg.starts_with(OWN) || APPS.contains(&pkg) || OPEN_ONLY.contains(&pkg)
}

fn can_stop(pkg: &str) -> bool {
    pkg != "org.example.bridge" && (pkg.starts_with(OWN) || APPS.contains(&pkg))
}

/// An app of Android or of the maker of the TV. Its screens can reset the TV, change the
/// firmware or set a factory flag.
pub fn is_system(pkg: &str) -> bool {
    static R: OnceLock<Regex> = OnceLock::new();
    !known_app(pkg)
        && is(
            &R,
            r"(?i)^(android$|com\.(google\.)?android\.(tv|settings|systemui|packageinstaller|permissioncontroller|tungsten|managedprovisioning|dynsystem|gms|gsf)\b|com\.android\.|(com\.)?mediatek\.|com\.(vt|at|cltv|vidaa|hisense|factory)\.|net\.vidaatv\.)|setting|setup|factory|engineer",
            pkg,
        )
}

/// The app part and the class part of `pkg/.Class`.
fn component(c: &str) -> Res<(&str, &str)> {
    c.split_once('/')
        .filter(|(p, k)| plain(p) && plain(k.trim_start_matches('.')) && !k.contains('/'))
        .ok_or_else(|| format!("`{c}` is not a component (package/.Activity)"))
}

fn action(a: &str) -> Res {
    static PAGES: OnceLock<Regex> = OnceLock::new();
    static ERASE: OnceLock<Regex> = OnceLock::new();
    let page = is(&PAGES, r"^android\.settings\.[A-Z0-9_]+$", a)
        && !is(&ERASE, r"RESET|CLEAR|ERASE|WIPE|FACTORY", a);
    let known = [
        "android.intent.action.MAIN",
        "android.intent.action.VIEW",
        "android.intent.action.SEARCH",
        "android.intent.action.WEB_SEARCH",
        "android.media.action.MEDIA_PLAY_FROM_SEARCH",
    ];
    if page || known.contains(&a) || (a.starts_with(OWN) && plain(a)) {
        return Ok(());
    }
    Err(format!("the action `{a}` is not in the allow list (allowed: {}, android.settings.*, org.example.*). An action can reset, restart or uninstall", known.join(", ")))
}

/// Addresses that can go to an app that the sender does not name.
const SCHEMES: &[&str] = &[
    "http",
    "https",
    "rtsp",
    "market",
    "youtube",
    "vnd.youtube",
    "vnd.youtube.launch",
    "spotify",
    "nflx",
    "netflix",
    "plex",
    "hulu",
    "disneyplus",
    "kodi",
    "vlc",
    "testapp",
];

const INTENT_FLAGS: &[&str] = &[
    "-W",
    "-S",
    "--activity-clear-task",
    "--activity-clear-top",
    "--activity-new-task",
    "--activity-single-top",
];
const INTENT_VALUES: &[&str] = &["-a", "-n", "-p", "-d", "-t", "-c", "-f", "--user"];
/// Categories that can go to an app that the sender does not name.
const CATEGORIES: &[&str] = &[
    "android.intent.category.BROWSABLE",
    "android.intent.category.DEFAULT",
    "android.intent.category.HOME",
    "android.intent.category.LAUNCHER",
    "android.intent.category.LEANBACK_LAUNCHER",
];
const EXTRAS: &[&str] = &["-e", "--es", "--ei", "--el", "--ez", "--ef"];

/// Check the arguments of `am start` or, with `own_only`, of a broadcast or a service start.
///
/// `launcher` has the components on the launcher of the TV, for apps that this file does not
/// name. None: the caller did not read them yet, so an unknown app passes this first look.
fn intent(args: &[&str], own_only: bool, launcher: Option<&[String]>) -> Res {
    // An extra has a key and a value. They are plain text for the app, so they are not examined.
    let (mut rest, mut extras) = (vec![], false);
    let mut it = args.iter().copied();
    while let Some(x) = it.next() {
        if EXTRAS.contains(&x) {
            extras = true;
            if it.next().and(it.next()).is_none() {
                return Err(format!("`{x}` needs a key and a value"));
            }
        } else {
            rest.push(x);
            if INTENT_VALUES.contains(&x) {
                rest.extend(it.next());
            }
        }
    }
    let a = words("am", &rest, INTENT_FLAGS, INTENT_VALUES)?;
    if ["-a", "-n", "-p", "-d"]
        .iter()
        .any(|o| a.opts.iter().filter(|(k, _)| k == o).count() > 1)
    {
        return Err("an option that is there two times is refused".into());
    }
    // The last word can be a component or a package. Android reads a word with `:` as an intent.
    let named = match a.pos[..] {
        [] => None,
        [x] if plain(x) && !x.contains(':') => Some(x),
        _ => return Err("only one package or component can follow the options. Send an address with `-a android.intent.action.VIEW -d ADDRESS`".into()),
    };
    let targets: Vec<&str> = [a.get("-n"), a.get("-p"), named]
        .into_iter()
        .flatten()
        .collect();
    let mut settings = false;
    for t in &targets {
        let (pkg, class) = if t.contains('/') || a.get("-n") == Some(t) {
            component(t)?
        } else {
            (*t, "")
        };
        if own_only && !pkg.starts_with(OWN) {
            return Err(format!(
                "only `org.example.*` apps can get a broadcast or a service start (got `{pkg}`)"
            ));
        }
        if pkg == TV_SETTINGS {
            settings = true;
            if !["", ".MainSettings", "com.android.tv.settings.MainSettings"].contains(&class) {
                return Err(format!("`{t}` is refused: of the Settings app only `.MainSettings` can start by name. For another page use an action such as android.settings.WIFI_SETTINGS"));
            }
        } else if is_system(pkg) {
            return Err(format!("`{pkg}` is an app of the system or of the maker of the TV. Starting one can reset the TV or set a factory flag that the shell cannot remove"));
        } else if !known_app(pkg) {
            let on_tv =
                |l: &String| l == *t || (class.is_empty() && l.starts_with(&format!("{pkg}/")));
            if launcher.is_some_and(|l| !l.iter().any(on_tv)) {
                return Err(format!("`{t}` is not in the list of known apps. Use the launch tool: it can open each app on the launcher of the TV"));
            }
        }
        if a.has("-S") && !can_stop(pkg) {
            return Err(format!(
                "`-S` is refused for `{pkg}`: the TV needs that app"
            ));
        }
    }
    if targets.is_empty() && a.has("-S") {
        return Err(
            "`-S` needs an app name: without it Android stops the app that it finds".into(),
        );
    }
    if own_only && targets.is_empty() {
        return Err(
            "a broadcast or a service start needs `-n` or `-p` with a `org.example.*` app".into(),
        );
    }
    if let Some(x) = a.get("-a") {
        action(x)?;
        settings |= x.starts_with("android.settings.");
    }
    let other =
        |(k, v): &&(String, Option<&str>)| k == "-c" && v.is_some_and(|v| !CATEGORIES.contains(&v));
    if let (true, Some((_, Some(c)))) = (targets.is_empty() || settings, a.opts.iter().find(other))
    {
        return Err(format!(
            "the category `{c}` is refused here: it can open a setup or system screen"
        ));
    }
    if let Some(d) = a.get("-d") {
        let scheme = d.split_once(':').map_or("", |(s, _)| s).to_lowercase();
        let ok = if settings {
            scheme == "package"
        } else if targets.is_empty() {
            SCHEMES.contains(&scheme.as_str())
        } else {
            plain(&scheme) && !["intent", "android-app"].contains(&scheme.as_str())
        };
        if !ok {
            return Err(format!("the address `{d}` is refused here. Without an app name these types are allowed: {}", SCHEMES.join(", ")));
        }
    }
    if settings && extras {
        return Err("extras for the Settings app are refused: they can open a hidden page".into());
    }
    static TYPE: OnceLock<Regex> = OnceLock::new();
    if a.get("-t")
        .is_some_and(|t| !is(&TYPE, r"^(video|audio|image|text)/[a-z0-9.*+-]+$", t))
    {
        return Err("only video, audio, image and text types are allowed".into());
    }
    Ok(())
}

fn am(args: &[&str]) -> Res<Effect> {
    let verb = args.first().copied().unwrap_or("");
    let rest = args.get(1..).unwrap_or_default();
    match (verb, rest) {
        ("start" | "start-activity", _) => intent(rest, false, Some(&[])).map(|_| Effect::Start),
        ("broadcast" | "startservice" | "start-service" | "start-foreground-service", _) => {
            intent(rest, true, Some(&[])).map(|_| Effect::Start)
        }
        ("force-stop" | "kill", [.., pkg]) => {
            words("am", rest, &[], &["--user"])?;
            if rest.len() > 1 && (rest.len() != 3 || rest[0] != "--user") {
                return Err(format!("`am {verb}` needs one package"));
            }
            if !can_stop(pkg) {
                return Err(format!("`am {verb} {pkg}` is refused: the server stops only known apps and `org.example.*` apps, because the TV can need the others"));
            }
            Ok(Effect::Start)
        }
        ("stack", ["list"]) | ("get-current-user" | "get-config" | "help", []) => Ok(Effect::Read),
        ("get-standby-bucket", [p]) if plain(p) => Ok(Effect::Read),
        _ => Err(format!("`am {verb}` is not in the allow list (allowed: start, broadcast and startservice for org.example.* apps, force-stop, kill, stack list, get-current-user, get-config)")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn effect(c: &str) -> Effect {
        check(c).unwrap_or_else(|e| panic!("{c}: {e}")).effect
    }
    fn refused(c: &str, why: &str) {
        let e = check(c).expect_err(c);
        assert!(
            e.starts_with("REFUSED by tv-mcp policy: ") && e.contains(why),
            "{c}: {e}"
        );
    }
    fn reads(list: &[&str]) {
        for c in list {
            assert_eq!(effect(c), Effect::Read, "{c}");
        }
    }

    #[test]
    fn words_are_read_like_the_shell_does() {
        let w = |c: &str| split_pipeline(c).unwrap();
        assert_eq!(w("a 'b c'\"d\"\\ e|f"), [vec!["a", "b cd e"], vec!["f"]]);
        assert_eq!(
            w(r#"a "x\"y\\z\.\$" '' "\`""#),
            [["a", "x\"y\\z\\.$", "", "`"]]
        );
        assert_eq!(w("a '$;`|\\'"), [["a", "$;`|\\"]]);
        for bad in [
            "", "  ", "a |", "| a", "a || b", "a 'b", "a \"b", "a \\", "a \"b\\", "a\u{7f}",
            "a 'b\nc'",
        ] {
            assert!(split_pipeline(bad).is_err(), "{bad:?}");
        }
        for c in ";&<>`$()*?~{}".chars() {
            assert!(split_pipeline(&format!("a {c}")).is_err(), "{c}");
        }
    }

    #[test]
    fn quote_and_read_give_the_same_word() {
        for s in [
            "abc", "a b", "it's", "x|y", "$HOME", "", "a\\b", "\"", "#x", "é",
        ] {
            let q = quote(s);
            assert_eq!(split_pipeline(&format!("echo {q}")).unwrap(), [["echo", s]]);
        }
        assert_eq!(quote("a-_./:=@%+,Z9"), "a-_./:=@%+,Z9");
        assert_eq!(
            check("ls  'a b' | wc  -l").unwrap().line,
            "ls 'a b' | wc -l"
        );
    }

    #[test]
    fn options_of_unix_programs() {
        let a = unix(
            "p",
            &["-vA3", "-e", "x", "f", "-n5", "--", "-z"],
            "vA#e:n#",
            &[],
        )
        .unwrap();
        assert_eq!(a.pos, ["f", "-z"]);
        assert!(a.has("v") && !a.has("3"));
        assert_eq!(
            (a.get("A"), a.get("e"), a.get("n")),
            (Some("3"), Some("x"), Some("5"))
        );
        let long = ["--a", "--b="];
        assert_eq!(
            unix("p", &["--b", "1", "--b=2", "--a"], "", &long)
                .unwrap()
                .get("--b"),
            Some("2")
        );
        for bad in [
            &["-x"][..],
            &["-A"],
            &["-Ax"],
            &["-A", "x"],
            &["-e"],
            &["-e", "-v"],
            &["-:"],
            &["-#"],
            &["-5"],
            &["--c"],
            &["--a=1"],
            &["--b"],
            &["--b", "--a"],
            &["--"],
        ] {
            let r = unix("p", bad, "vA#e:n#", &long);
            assert!(r.is_err() || bad == ["--"], "{bad:?}");
        }
        assert_eq!(unix("p", &["-5"], "0n#", &[]).unwrap().get("n"), Some("5"));
        assert_eq!(unix("p", &["-"], "v", &[]).unwrap().pos, ["-"]);
    }

    #[test]
    fn filters_read_only_the_pipe() {
        reads(&[
            "ls | grep -vE -A3 x",
            "ls | grep -e x",
            "ls | grep --color=never x",
            "ls | head -20",
            "ls | tail -n +5",
            "ls | wc -l",
            "ls | sort -t: -k2,2n -ru",
            "ls | cut -d ' ' -f 1,3-5 | cut -c1-9",
        ]);
        refused("ls | grep x /proc/version", "after a pipe");
        refused("ls | grep -e x y", "after a pipe");
        refused("ls | grep --color x /sdcard/a", "`--color`");
        refused("ls | grep", "needs a pattern");
        refused("ls | grep -r x", "`-r`");
        refused("ls | tail -f", "`-f`");
        refused("ls | wc x", "after a pipe");
        refused("ls | cat", "can follow a pipe");
        refused("ls | sort -T /sdcard", "`-T`");
        refused("reboot | grep x", "restart or erase");
    }

    #[test]
    fn programs_that_read() {
        reads(&[
            "cat /proc/version /sdcard/a /proc/net/dev",
            "head -3 /proc/meminfo",
            "grep -i mem /proc/meminfo",
            "grep -r -e x /sdcard",
            "date",
            "date +%s",
            "date -u +%s",
            "device_config list",
            "device_config get a b",
            "ime list",
            "find /sdcard",
            "find /sdcard /storage -maxdepth 2 -type f -name '*.mp4' -size +10M",
            "ip addr show wlan0",
            "ip -6 route show table all",
            "ip route show dev wlan0",
            "ip r",
            "ping -c 2 -W 1 1.1.1.1",
            "service list",
            "service check power",
            "sm list-disks",
            "screencap -p",
            "top -b -n 1 -m 10",
            "toybox",
            "screenrecord --time-limit 10 --output-format=h264 -",
            "uiautomator dump --compressed /dev/tty",
            "ls -la /dev/block",
            "echo reboot",
            "content query --uri content://settings/global --where \"name='x'\"",
        ]);
        refused("cat", "needs a file");
        refused("cat /dev/input/event0", "device");
        refused("cat dev/input/event0", "device");
        refused("cat .//dev/input/event0", "device");
        refused("cat /proc/../dev/x", "`..`");
        refused("head -c 24 /proc/self/root/dev/input/event0", "device");
        refused("cat /proc/self/cwd/dev/input/event0", "device");
        refused("grep x", "needs a file");
        refused("grep x /dev/kmsg", "device");
        refused("grep --color x /dev/kmsg /sdcard/a", "`--color`");
        refused("date 0101", "date +FORMAT");
        refused("date +%s 0101", "date +FORMAT");
        refused("device_config put a b", "device_config put");
        refused("service", "allowed: list, check");
        refused("service list -x", "with `-x`");
        refused("find -name x", "needs a file");
        refused("find /dev", "device");
        refused("find /sdcard -name", "find -name");
        refused("find /sdcard -maxdepth x", "-maxdepth");
        refused("find /sdcard -type x", "-type");
        refused("find /sdcard -name -delete", "-delete");
        refused("find /sdcard -exec ls", "-exec");
        refused("ip -batch x", "`-batch`");
        refused("ip", "read forms");
        refused("ip addr flush dev wlan0", "read forms");
        refused("ip addr show dev -x", "read forms");
        refused("ip route show table -x", "read forms");
        refused("ip tunnel", "read forms");
        refused("ping 1.1.1.1", "-c 1");
        refused("ping -c 0 1.1.1.1", "-c 1");
        refused("ping -c 11 1.1.1.1", "-c 1");
        refused("ping -c 1", "one host");
        refused("ping -c 1 'a b'", "one host");
        refused("screenrecord --time-limit 11 -", "screen tool");
        refused("screenrecord -", "screen tool");
        refused("screenrecord --time-limit 1 /sdcard/x", "screen tool");
        refused("top", "-n 1");
        refused("top -n 1 x", "`x`");
        refused("toybox ls", "without `toybox`");
        refused(
            "content delete --uri content://settings/global",
            "content query",
        );
        refused("content query x", "`x`");
        refused("/system/bin/ls", "without a path");
        refused("/system/bin/reboot", "restart or erase");
        refused("frobnicate", "not in the allow list");
        refused("LS", "not in the allow list");
    }

    #[test]
    fn logcat_forms() {
        reads(&[
            "logcat -d '*:V'",
            "logcat -t 50",
            "logcat -dvtime -b crash",
            "logcat -g",
            "logcat -S",
            "logcat -L",
            "logcat --last",
            "logcat -d --pid=5 -m 3 -e x -s Tag Other:I",
        ]);
        assert_eq!(effect("logcat -c"), Effect::Change);
        assert_eq!(effect("logcat --clear"), Effect::Change);
        assert_eq!(effect("logcat -b all -c"), Effect::Change);
        refused("logcat", "needs `-d`");
        refused("logcat -d 'a b'", "`a b`");
        refused("logcat -d -G 1M", "-G");
        refused("logcat -d Tag:Q", "`Tag:Q`");
    }

    #[test]
    fn package_reads_and_no_package_changes() {
        reads(&[
            "pm list packages -d --user 0", "pm list users", "pm dump org.smarttube.stable", "pm has-feature android.software.leanback",
            "cmd package list packages", "cmd package query-activities --brief -a android.intent.action.MAIN -c android.intent.category.LAUNCHER",
        ]);
        refused("pm", "by hand");
        refused("pm list", "can show");
        refused("pm list staged-sessions", "can show");
        refused("pm list packages --user 10", "--user 0");
        refused("pm path 'a b'", "`a b`");
        refused("pm list packages -x", "`-x`");
        refused("pm list packages --user", "needs a value");
        refused("cmd package clear a.b", "by hand");
    }

    #[test]
    fn android_reads() {
        reads(&[
            "cmd -l",
            "cmd wifi list-networks",
            "cmd overlay list",
            "cmd device_config get a b",
            "cmd appops get a.b",
            "cmd input_method list",
            "cmd user list",
            "cmd window size",
            "wm density",
            "am stack list",
            "am get-current-user",
            "am get-standby-bucket a.b",
            "cmd activity get-config",
            "media list-sessions",
            "media volume --stream 3 --get",
            "dumpsys -l",
            "dumpsys -t 5 activity top",
            "dumpsys activity -a recents",
            "dumpsys activity services org.example.testapp",
            "dumpsys activity package a.b",
            "dumpsys window displays",
            "dumpsys meminfo -a org.example.testapp",
            "dumpsys meminfo 123",
            "dumpsys gfxinfo org.example.testapp framestats",
            "dumpsys SurfaceFlinger --list",
            "dumpsys batterystats --charged",
            "dumpsys usagestats a.b",
            "dumpsys power",
        ]);
        refused("cmd", "needs a service");
        refused("cmd -l x", "`x`");
        refused("cmd -w wifi status", "name the service first");
        refused("cmd wifi", "status");
        refused("cmd wifi status -x", "`-x`");
        refused("cmd notification post", "dumpsys notification");
        refused("cmd role add-role-holder x y", "get-role-holders");
        refused("cmd overlay disable x", "list, dump");
        refused("cmd user remove 1", "allowed: list");
        refused("cmd window density 50", "without a value");
        refused("wm", "without a value");
        refused("dumpsys", "needs a service");
        refused("dumpsys -t x power", "not in the allow list");
        refused("dumpsys --clear x", "not in the allow list");
        refused("dumpsys activity service a.b x", "can be a command");
        refused("dumpsys activity services x", "can be a command");
        refused("dumpsys gfxinfo a.b reset", "can be a command");
        refused("dumpsys gfxinfo reset", "can be a command");
        refused("dumpsys procstats --clear", "can be a command");
        refused("dumpsys meminfo x", "can be a command");
        refused("dumpsys package check-permission a b", "can be a command");
        refused("dumpsys SurfaceFlinger --latency-clear", "can be a command");
        refused("am", "not in the allow list");
        refused("am get-config x", "not in the allow list");
    }

    #[test]
    fn media_and_input() {
        refused("input keyevent --longpress 26", "power menu");
        for c in [
            "media volume --stream 3 --set 5",
            "cmd media_session volume --adj raise",
            "media volume --show",
        ] {
            assert_eq!(effect(c), Effect::Change, "{c}");
        }
        for c in [
            "media dispatch pause",
            "cmd media_session dispatch play",
            "am force-stop com.netflix.ninja",
            "am kill --user 0 org.example.testapp",
        ] {
            assert_eq!(effect(c), Effect::Start, "{c}");
        }
        for c in [
            "media volume --set x",
            "media volume --stream x",
            "media volume --adj x",
            "media volume 5",
        ] {
            refused(c, "");
        }
        refused("media dispatch headsethook", "dispatch KEY");
        refused("media", "dispatch KEY");
        let i = |c: &str| match effect(c) {
            Effect::Input(a) => a.join(" "),
            e => panic!("{c}: {e:?}"),
        };
        assert_eq!(
            i("cmd input keyevent 23 KEYCODE_BACK"),
            "keyevent 23 KEYCODE_BACK"
        );
        assert_eq!(i("input keyevent --longpress 4"), "keyevent --longpress 4");
        assert_eq!(i("input text a%sb"), "text a%sb");
        assert_eq!(i("input text -5"), "text -5");
        assert_eq!(i("input tap 5 5"), "tap 5 5");
        assert_eq!(i("input swipe 1 2 3 4"), "swipe 1 2 3 4");
        assert_eq!(i("input swipe 1 2 3 4 500"), "swipe 1 2 3 4 500");
        for c in [
            "input",
            "input keyevent",
            "input keyevent --doubletap 23",
            "input keyevent --longpress 23 23",
            "input keyevent x",
            "input keyevent 4 -d",
            "input text",
            "input text a b",
            "input tap 5",
            "input tap 5 -5",
            "input tap 5 x",
            "input swipe 1 2 3",
            "input swipe 1 2 3 4 5 6",
            "input dpad keyevent 23",
            "input press",
        ] {
            refused(c, "only `input keyevent");
        }
    }

    #[test]
    fn settings_have_a_list_of_keys_that_can_change() {
        reads(&[
            "settings list global",
            "settings get secure assistant",
            "settings --user 0 get --user current system x",
        ]);
        for c in [
            "settings put system screen_off_timeout 600000",
            "settings --user 0 put global animator_duration_scale 0.5",
            "settings put --user 0 secure sleep_timeout -1",
            "cmd settings delete system screen_brightness",
        ] {
            assert_eq!(effect(c), Effect::Change, "{c}");
        }
        for k in [
            "wifi_on",
            "adb_wifi_enabled",
            "device_provisioned",
            "screen_off_timeout",
        ] {
            refused(&format!("settings put global {k} 0"), "can cut adb");
            refused(&format!("settings delete global {k}"), "can cut adb");
            assert!(check_setting("global", k).is_err());
        }
        assert!(check_setting("system", "screen_off_timeout").is_ok());
        for c in [
            "settings",
            "settings get",
            "settings get global",
            "settings get x y",
            "settings list global x",
            "settings get global a b",
            "settings put system screen_off_timeout",
            "settings put system screen_off_timeout 1 default",
            "settings put system screen_off_timeout --user",
            "settings delete system screen_brightness x",
            "settings reset global x",
            "settings get -x global",
            "settings get global 'a b'",
            "settings --user 10 get global x",
            "settings --user",
        ] {
            refused(c, "");
        }
    }

    #[test]
    fn apps_that_can_start_and_stop() {
        for c in [
            "am start org.example.testapp/.MainActivity",
            "am start org.smarttube.stable",
            "am start-activity -W -S -n org.example.testapp/.MainActivity --activity-clear-task",
            "am start -a android.intent.action.VIEW -d 'https://www.youtube.com/watch?v=factory_reset&x=/reboot'",
            "am start -a android.intent.action.VIEW -d 'https://x.y/a b' -t video/mp4 -n org.videolan.vlc/.StartActivity",
            "am start -a android.intent.action.VIEW -d hbo:x -p com.wbd.stream",
            "am start -a android.settings.APPLICATION_DETAILS_SETTINGS -d package:a.b",
            "am start -n com.android.tv.settings/.MainSettings",
            "am start -n com.android.vending/.Main",
            "am start -a android.intent.action.SEARCH --es query -n --ez x true --ei n 5",
            "am broadcast -n org.example.testapp/.R -a org.example.testapp.GO",
            "am start-foreground-service -p org.example.testapp",
        ] {
            assert_eq!(effect(c), Effect::Start, "{c}");
        }
        refused("am start -n com.example.foo/.Main", "launch tool");
        refused(
            "am start -n com.android.tv.settings/.device.storage.ResetActivity",
            "only `.MainSettings`",
        );
        refused(
            "am start com.android.tv.settings/.device.storage.ResetActivity",
            "only `.MainSettings`",
        );
        refused(
            "am start -n com.android.tv.settings/.MainSettings -e a b",
            "hidden page",
        );
        refused(
            "am start -a android.settings.SETTINGS -e a b",
            "hidden page",
        );
        refused(
            "am start -a android.settings.SETTINGS -d https://x",
            "address",
        );
        refused("am start -a android.settings.FACTORY_RESET", "action");
        refused("am start -a android.settings.SETTINGS.x", "action");
        refused("am start -a 'org.example.x y'", "action");
        refused("am start -n com.vt.tv.ota/.Main", "maker of the TV");
        refused("am start -p com.android.systemui", "maker of the TV");
        refused(
            "am start -n org.example.testapp/.Main -n com.vt.tv.ota/.Main",
            "two times",
        );
        refused("am start -n org.example.testapp", "not a component");
        refused("am start -n org.example.testapp/a/b", "not a component");
        refused(
            "am start org.example.testapp/.Main com.vt.factory/.Main",
            "only one",
        );
        refused("am start https://x.y", "only one");
        refused(
            "am start -a android.intent.action.VIEW -d INTENT:x",
            "address",
        );
        refused(
            "am start -a android.intent.action.VIEW -d android-app:x -p org.smarttube.stable",
            "address",
        );
        refused(
            "am start -a android.intent.action.VIEW -d x -p org.smarttube.stable",
            "address",
        );
        refused(
            "am start -a android.intent.action.VIEW -d file:///sdcard/x.apk",
            "address",
        );
        refused(
            "am start -d https://x -t application/vnd.android.package-archive",
            "types",
        );
        refused("am start -S -n com.android.vending/.Main", "`-S`");
        refused("am start --user 10 org.example.testapp/.Main", "--user 0");
        refused("am start -e a", "key and a value");
        refused(
            "am start --grant-read-uri-permission",
            "`--grant-read-uri-permission`",
        );
        refused(
            "am broadcast -a org.example.testapp.GO",
            "needs `-n` or `-p`",
        );
        refused("am broadcast -n org.smarttube.stable/.R", "org.example");
        for p in [
            "com.android.vending",
            "com.spocky.projengmenu",
            "org.example.bridge",
            "com.example.foo",
            "com.google.android.gms",
        ] {
            refused(&format!("am force-stop {p}"), "known apps");
        }
        refused(
            "am force-stop org.example.testapp com.netflix.ninja",
            "one package",
        );
        refused("am force-stop x --user org.example.testapp", "--user 0");
        refused("am force-stop", "not in the allow list");
        refused("am force-stop a.b c.d org.example.testapp", "one package");
        refused("am get-standby-bucket 'a b'", "not in the allow list");
    }

    #[test]
    fn the_launcher_of_the_tv_adds_apps_but_no_vendor_apps() {
        let on_tv = [
            "com.example.foo/.Main".to_string(),
            "com.vt.tv.ota/.Main".to_string(),
        ];
        let go = |args: &[&str]| check_start(args, Some(&on_tv));
        let c = go(&["-n", "com.example.foo/.Main"]).unwrap();
        assert_eq!(
            (c.line.as_str(), c.effect),
            ("am start -n com.example.foo/.Main", Effect::Start)
        );
        assert!(go(&[
            "-a",
            "android.intent.action.VIEW",
            "-d",
            "foo:x",
            "-p",
            "com.example.foo"
        ])
        .is_ok());
        assert!(go(&["-n", "com.example.foo/.Hidden"]).is_err());
        assert!(go(&["-p", "com.example.fo"]).is_err());
        assert!(go(&["-n", "com.vt.tv.ota/.Main"]).is_err());
        assert!(check_start(&["-n", "com.example.foo/.Main"], None).is_ok());
        assert!(check_start(&["-n", "com.vt.tv.ota/.Main"], None)
            .unwrap_err()
            .starts_with("REFUSED"));
        assert!(check("am start -n com.example.foo/.Main").is_err());
    }

    #[test]
    fn system_and_vendor_apps() {
        for p in [
            "android",
            "com.android.tv.settings",
            "com.android.systemui",
            "com.google.android.packageinstaller",
            "com.google.android.gms",
            "com.google.android.gsf",
            "com.mediatek.wwtv.tvcenter",
            "mediatek.factorymenu.ui",
            "com.vt.tv.commonui",
            "com.factory.tv.at",
            "com.google.android.tungsten.setupwraith",
            "com.oem.TvSettings",
        ] {
            assert!(is_system(p), "{p}");
        }
        for p in [
            "org.example.testapp",
            "org.smarttube.stable",
            "com.android.vending",
            "com.google.android.apps.tv.launcherx",
            "com.example.foo",
            "android.foo",
            "com.vtx.app",
        ] {
            assert!(!is_system(p), "{p}");
        }
    }
}
