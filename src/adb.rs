//! Thin wrapper around the adb binary. Every shell command passes the policy first,
//! and a command that changes something also needs the watch check.

use crate::guard::{self, Pass};
use crate::policy::{self, Checked, Effect};
use std::io::{Read, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

pub struct Adb {
    pub serial: String,
    pub bin: String,
}

pub struct Out {
    pub stdout: Vec<u8>,
    pub stderr: String,
    pub ok: bool,
    /// None: a signal ended adb.
    pub code: Option<i32>,
}

impl Adb {
    /// The target has no default: a wrong address must not get input.
    pub fn from_env() -> Result<Self, String> {
        let serial = std::env::var("TV_ADB_SERIAL").unwrap_or_default();
        if serial.is_empty() {
            return Err(
                "set TV_ADB_SERIAL to the adb address of the TV, for example 192.0.2.10:5555"
                    .into(),
            );
        }
        Ok(Adb {
            serial,
            bin: std::env::var("TV_ADB_BIN").unwrap_or_else(|_| "adb".into()),
        })
    }

    fn raw(&self, args: &[&str], timeout: Duration) -> Result<Out, String> {
        let mut child = Command::new(&self.bin)
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("cannot run adb: {e}"))?;
        let mut so = child.stdout.take().unwrap();
        let mut se = child.stderr.take().unwrap();
        let t1 = std::thread::spawn(move || {
            let mut b = vec![];
            let _ = so.read_to_end(&mut b);
            b
        });
        let t2 = std::thread::spawn(move || {
            let mut b = String::new();
            let _ = se.read_to_string(&mut b);
            b
        });
        let start = Instant::now();
        let status = loop {
            if let Some(s) = child.try_wait().map_err(|e| e.to_string())? {
                break s;
            }
            if start.elapsed() > timeout {
                // A child of adb can hold the pipes, so the two threads are not joined here.
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("adb timed out after {} s", timeout.as_secs()));
            }
            std::thread::sleep(Duration::from_millis(10));
        };
        let stdout = t1.join().unwrap_or_default();
        let stderr = t2.join().unwrap_or_default();
        Ok(Out {
            stdout,
            stderr,
            ok: status.success(),
            code: status.code(),
        })
    }

    /// Run adb with a reconnect on "offline" or "not found".
    fn run(&self, args: &[&str], timeout: Duration) -> Result<Out, String> {
        let args = [&["-s", &self.serial], args].concat();
        let o = self.raw(&args, timeout)?;
        let lost = o.stderr.contains("not found")
            || o.stderr.contains("offline")
            || o.stderr.contains("no devices");
        if !o.ok && lost {
            let _ = self.raw(&["connect", &self.serial], Duration::from_secs(20));
            return self.raw(&args, timeout);
        }
        Ok(o)
    }

    /// Run one command that only reads. The policy refuses the others here: they need `act`.
    pub fn shell(&self, cmd: &str) -> Result<String, String> {
        Ok(self
            .send(&read_only(cmd)?, Duration::from_secs(20), true)?
            .0)
    }

    /// The same for a person or an agent: the error output is in the answer.
    pub fn shell_t(&self, cmd: &str, timeout: Duration) -> Result<String, String> {
        self.send(&read_only(cmd)?, timeout, true)
            .map(|(o, e)| o + &e)
    }

    /// Run one command that changes something. The pass shows that the watch check was done.
    pub fn act(&self, _: &Pass, cmd: &Checked) -> Result<String, String> {
        // A search after the command can have no match too: `am start ... | grep Error`.
        let search = cmd.line.contains(" | grep ");
        self.send(&cmd.line, Duration::from_secs(60), search)
            .map(|(o, e)| o + &e)
            .map_err(|e| if e.contains("timed out") || e.contains("(exit code 255)") { format!("{e}. The command can be on the TV already: look at the screen before you send it again") } else { e })
    }

    fn send(
        &self,
        line: &str,
        timeout: Duration,
        search: bool,
    ) -> Result<(String, String), String> {
        let o = self.run(&["shell", line], timeout)?;
        let text = String::from_utf8_lossy(&o.stdout).into_owned();
        // A search with no match ends with code 1 and no text. Another silent failure is an error:
        // adb ends with 255 when the connection drops.
        let no_match = search && o.code == Some(1) && o.stderr.trim().is_empty();
        if !o.ok && text.trim().is_empty() && !no_match {
            let code = o.code.map_or(String::from("none"), |c| c.to_string());
            return Err(format!(
                "adb shell failed (exit code {code}): {}",
                o.stderr.trim()
            ));
        }
        Ok((text, o.stderr))
    }

    /// Turn on the test-run guard of TestApp: it sends no watch reports until the time in
    /// debug.testapp.dryuntil (TV clock). The policy refuses `setprop` for each caller, so this
    /// one fixed command does not go through it. It does nothing for a forced action: that action
    /// is for a person who watches, and that person must keep the watch reports.
    pub fn testapp_dry(&self, pass: &Pass) -> Result<(), String> {
        if pass.forced() {
            return Ok(());
        }
        let cmd = format!(
            "n=$(date +%s); setprop debug.testapp.dryuntil $((n + {})); getprop debug.testapp.dryuntil; echo $n",
            guard::DRY_SECS
        );
        let o = self.run(&["shell", &cmd], Duration::from_secs(20))?;
        let text = String::from_utf8_lossy(&o.stdout).into_owned();
        if guard::dry_is_on(&text) {
            Ok(())
        } else {
            Err(format!(
                "the TestApp test-run guard did not turn on, so nothing was sent (answer: {:?} {})",
                text.trim(),
                o.stderr.trim()
            ))
        }
    }

    /// Binary output (screencap, uiautomator to /dev/tty). Policy still applies.
    pub fn exec_out(&self, cmd: &str, timeout: Duration) -> Result<Vec<u8>, String> {
        let o = self.run(&["exec-out", &read_only(cmd)?], timeout)?;
        if !o.ok && o.stdout.is_empty() {
            return Err(format!("adb exec-out failed: {}", o.stderr.trim()));
        }
        Ok(o.stdout)
    }
}

fn read_only(cmd: &str) -> Result<String, String> {
    let c = policy::check(cmd)?;
    if c.effect != Effect::Read {
        return Err(format!(
            "`{cmd}` changes something, but the server did not look if a person watches. Nothing was sent."
        ));
    }
    Ok(c.line)
}

/// The folder for the action log and the time of our last input.
fn state_dir() -> std::path::PathBuf {
    std::env::var("XDG_STATE_HOME")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|_| {
            std::path::PathBuf::from(std::env::var("HOME").unwrap_or_default()).join(".local/state")
        })
        .join("tv-mcp")
}

fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Save the TV time of our last input, so later input of a person can be told apart.
pub fn save_own_input(last_ms: i64) {
    let dir = state_dir();
    let _ = std::fs::create_dir_all(&dir);
    let _ = std::fs::write(dir.join("last-input"), format!("{last_ms} {}\n", now()));
}

/// The TV time of our last input (ms), and how long ago it was (seconds).
pub fn own_input() -> Option<(i64, i64)> {
    let t = std::fs::read_to_string(state_dir().join("last-input")).ok()?;
    let mut n = t.split_whitespace().map(|x| x.parse::<i64>());
    let last = n.next()?.ok()?;
    let at = n.next()?.ok()?;
    Some((last, now() as i64 - at))
}

/// Append one line to the action log (mutating actions only).
pub fn log_action(line: &str) {
    let dir = state_dir();
    let _ = std::fs::create_dir_all(&dir);
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .mode(0o600)
        .open(dir.join("actions.log"))
    {
        let line = line.replace(char::is_control, " ");
        let _ = writeln!(f, "{} {line}", now());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hanging_adb_ends_at_the_time_limit() {
        let adb = Adb {
            serial: "none".into(),
            bin: "/bin/sh".into(),
        };
        let start = Instant::now();
        let r = adb.raw(&["-c", "sleep 9; :"], Duration::from_millis(200));
        assert!(r.is_err_and(|e| e.contains("timed out")));
        assert!(start.elapsed() < Duration::from_secs(5));
    }

    #[test]
    fn a_change_without_the_watch_check_is_not_sent() {
        let adb = Adb {
            serial: "none".into(),
            bin: "/bin/echo".into(),
        };
        assert_eq!(
            adb.shell("ls  /sdcard").unwrap().trim(),
            "-s none shell ls /sdcard"
        );
        for c in [
            "input keyevent 23",
            "settings put system screen_brightness 5",
            "am start org.example.testapp",
        ] {
            let e = adb.shell(c).unwrap_err();
            assert!(e.contains("Nothing was sent"), "{e}");
            assert!(adb.exec_out(c, Duration::from_secs(1)).is_err());
        }
        assert!(adb.shell("reboot").unwrap_err().contains("REFUSED"));
        assert!(adb.exec_out("reboot", Duration::from_secs(1)).is_err());
    }
}
