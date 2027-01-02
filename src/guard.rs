//! Guards on input: which keys, taps and labels may go to the TV, and when.
//! `policy.rs` examines commands. This file examines what the screen shows.
//! All functions here are pure. `tools.rs` reads the TV and calls them.

use crate::policy;
use crate::ui::Node;
use regex::Regex;
use std::sync::OnceLock;

pub const TESTAPP: &str = "org.example.testapp";
/// The TestApp test-run guard stays on for this time (seconds).
pub const DRY_SECS: i64 = 900;
/// Input that comes later than this after our own input is from a person (ms).
const OWN_INPUT_MS: i64 = 1500;
/// After this time without our own input, playback does not count as ours (seconds).
const OWN_FOR_SECS: i64 = 1800;

fn re(cell: &'static OnceLock<Regex>, pat: &str) -> &'static Regex {
    cell.get_or_init(|| Regex::new(pat).expect("valid regex"))
}

/// The package of a component such as `pkg/.Activity`.
pub fn package(component: &str) -> &str {
    component.split('/').next().unwrap_or("")
}

pub fn is_testapp(component: &str) -> bool {
    package(component) == TESTAPP
}

/// An app of the system or of the maker of the TV (Settings is one), the Play Store (it can
/// uninstall), or an app that the server could not read. Then the screen decides.
pub fn needs_screen_check(component: &str) -> bool {
    let pkg = package(component);
    policy::is_system(pkg) || pkg == "com.android.vending" || !component.contains('/')
}

/// The long press of a power key opens the power menu. On some TVs it restarts the TV.
pub fn long_press(key: &str) -> Result<(), String> {
    if canon(key).ends_with("POWER") {
        return Err(
            "a long press of a power key is refused: it opens the power menu, which can restart the TV"
                .into(),
        );
    }
    Ok(())
}

/// One name for each key: `23` and `KEYCODE_DPAD_CENTER` are the same key.
fn canon(key: &str) -> String {
    let k = key.trim().to_uppercase();
    let k = k.strip_prefix("KEYCODE_").unwrap_or(&k);
    // A number of two digits or more is a key code. KEYCODE_7 is the digit key.
    if k.len() == 1 && key.trim().len() > 1 {
        return k.to_string();
    }
    let Ok(n) = k.parse::<u32>() else {
        return k.to_string();
    };
    match n {
        3 => "HOME",
        4 => "BACK",
        19 => "DPAD_UP",
        20 => "DPAD_DOWN",
        21 => "DPAD_LEFT",
        22 => "DPAD_RIGHT",
        24 => "VOLUME_UP",
        25 => "VOLUME_DOWN",
        26 => "POWER",
        177 => "TV_POWER",
        179 => "STB_POWER",
        181 => "AVR_POWER",
        67 => "DEL",
        82 => "MENU",
        111 => "ESCAPE",
        164 => "VOLUME_MUTE",
        176 => "SETTINGS",
        223 => "SLEEP",
        224 => "WAKEUP",
        _ => return format!("#{n}"),
    }
    .to_string()
}

/// A key that cannot open an app or a screen.
pub fn keeps_screen(key: &str) -> bool {
    let k = canon(key);
    (k.len() == 1 && k.chars().all(|c| c.is_ascii_digit()))
        || k.starts_with("VOLUME_")
        || k.starts_with("MEDIA_")
        || matches!(
            k.as_str(),
            "DPAD_UP"
                | "DPAD_DOWN"
                | "DPAD_LEFT"
                | "DPAD_RIGHT"
                | "DEL"
                | "PAGE_UP"
                | "PAGE_DOWN"
                | "MOVE_END"
        )
}

/// A key that can push the button that has the focus. Unknown keys count.
pub fn activates(key: &str) -> bool {
    !keeps_screen(key)
        && !matches!(
            canon(key).as_str(),
            "HOME"
                | "BACK"
                | "MENU"
                | "ESCAPE"
                | "SETTINGS"
                | "SLEEP"
                | "WAKEUP"
                | "SEARCH"
                | "GUIDE"
                | "INFO"
                | "CAPTIONS"
                | "TAB"
                | "TV_INPUT"
                | "CHANNEL_UP"
                | "CHANNEL_DOWN"
        )
}

/// A label that starts a reset, an erase or an uninstall, or removes an account. The words in
/// other languages are a second line: `Screen` also reads the activity, the resource ids and the
/// language of the TV.
fn erases(label: &str) -> bool {
    static R: OnceLock<Regex> = OnceLock::new();
    re(&R, r"(?i)(\breset\b|\berase\b|\bwipe\b|\buninstall\b|\bfactory (data|default|setting|mode|menu)|^\s*factory\s*$|\b(clear|delete|remove) (all|every)|\b(clear|delete) (app )?(data|storage)\b|\bforget\b|\bremove (the |this )?account\b|\bremove work profile\b|\bdelete restricted profile\b|restore (to )?(the )?(default|factory|original)|\bformat (as|usb|storage|drive|device|sd)\b|^\s*format\s*$|werkseinstellung|zur(ü|ue)cksetzen|restablecer|de f[aá]brica|r[ée]initialis|d'usine|redefinir|ripristin|fabrieksinst|сброс|出厂|出廠|重置|初期化|リセット|초기화|deinstall|d[ée]sinstall|desinstal|disinstall|odinstal|avinstall|verwijderen|удалить|卸载|解除安裝|アンインストール|제거|삭제)")
        .is_match(label)
}

/// A text that can stand above the confirm button of a reset.
fn warns(label: &str) -> bool {
    static R: OnceLock<Regex> = OnceLock::new();
    erases(label)
        || re(
            &R,
            r"(?i)(\brestore\b|\boriginal (state|settings)\b|\ball (of )?(your |the )?(personal )?(data|content|apps|settings|accounts)\b)",
        )
        .is_match(label)
}

/// The name part of a resource id. Android does not translate it.
fn rid_name(n: &Node) -> &str {
    n.rid.rsplit('/').next().unwrap_or("")
}

fn rid_erases(n: &Node) -> bool {
    static R: OnceLock<Regex> = OnceLock::new();
    re(
        &R,
        r"(?i)(reset|master_?clear|factory|wipe|erase|uninstall|format_(as|storage|device|confirm))",
    )
    .is_match(rid_name(n))
}

/// The positive button of an Android dialog, or its third button.
fn is_ok_button(n: &Node) -> bool {
    matches!(rid_name(n), "button1" | "button3")
}

fn is_cancel_button(n: &Node) -> bool {
    rid_name(n) == "button2"
}

fn confirms(label: &str) -> bool {
    static R: OnceLock<Regex> = OnceLock::new();
    re(
        &R,
        r"(?i)^\s*(yes|ok|okay|continue|confirm|next|delete|proceed|start|agree|accept)?\s*$",
    )
    .is_match(label)
}

fn leaves(label: &str) -> bool {
    static R: OnceLock<Regex> = OnceLock::new();
    re(
        &R,
        r"(?i)^\s*(cancel|no|back|go back|not now|close|skip)\s*$",
    )
    .is_match(label)
}

fn is_reset_activity(component: &str) -> bool {
    static R: OnceLock<Regex> = OnceLock::new();
    let class = component.split_once('/').map(|(_, c)| c).unwrap_or("");
    re(&R, r"(?i)(reset|masterclear|wipe|erase|format|uninstall)").is_match(class)
}

/// Is the TV in English? `props` has the language properties of the TV. When the server cannot
/// read the language, the answer is no.
pub fn is_english(props: &str) -> bool {
    let of = |name: &str| {
        props
            .lines()
            .filter_map(|l| {
                l.trim()
                    .strip_prefix(&format!("[{name}]: ["))?
                    .strip_suffix(']')
            })
            .find(|v| !v.is_empty())
    };
    of("persist.sys.locale")
        .or_else(|| of("ro.product.locale"))
        .is_some_and(|l| l == "en" || l.starts_with("en-"))
}

/// What a system app shows.
pub struct Screen<'a> {
    pub component: &'a str,
    pub nodes: &'a [Node],
    /// The labels are in English, so the server can judge them.
    pub english: bool,
}

impl Screen<'_> {
    /// Check the element that has the focus, before a key that pushes it.
    pub fn check_focus(&self) -> Result<(), String> {
        let Some(f) = self.nodes.iter().rfind(|n| n.focused) else {
            return Err("REFUSED by tv-mcp policy: no element has the focus on this Settings screen, so the server cannot see what OK does. Push a D-pad key first.".into());
        };
        self.judge(&self.parts(f.idx))
    }

    /// Check the element at a point, before a tap.
    pub fn check_point(&self, p: (i32, i32)) -> Result<(), String> {
        let area = |n: &Node| (n.bounds.2 - n.bounds.0) as i64 * (n.bounds.3 - n.bounds.1) as i64;
        let at = || self.nodes.iter().filter(|n| n.contains(p));
        let hit = at()
            .filter(|n| n.focusable || n.clickable)
            .min_by_key(|n| area(n));
        let mut parts = hit.map(|n| self.parts(n.idx)).unwrap_or_default();
        // The text at the point counts too, also when it is not in the element.
        for n in at().filter(|n| !n.label().is_empty()) {
            if !parts.iter().any(|x| x.idx == n.idx) {
                parts.push(n);
            }
        }
        self.judge(&parts)
    }

    /// An element: its own node and the nodes in it.
    fn parts(&self, owner: usize) -> Vec<&Node> {
        let (l, t, r, b) = self.nodes[owner].bounds;
        let inside = |n: &Node| {
            let x = n.bounds;
            n.idx > owner && x.0 >= l && x.1 >= t && x.2 <= r && x.3 <= b
        };
        self.nodes
            .iter()
            .filter(|n| n.idx == owner || n.focus_owner == Some(owner) || inside(n))
            .collect()
    }

    /// May the element with these nodes be pushed?
    fn judge(&self, parts: &[&Node]) -> Result<(), String> {
        let labels: Vec<String> = parts.iter().map(|n| n.label()).collect();
        let labels: Vec<&String> = labels.iter().filter(|l| !l.is_empty()).collect();
        let what = labels.iter().map(|l| l.as_str()).collect::<Vec<_>>();
        let what = what.join(" / ");
        let no = |why: &str| {
            Err(format!(
                "REFUSED by tv-mcp policy: {why} (element \"{what}\"). It can erase the TV or remove something from it. The server never does this step: the user must do it with the remote. Go away with `back`."
            ))
        };
        // The text and the description count one by one too: a word such as "Format" must not
        // pass because the element has a second text beside it.
        if labels.iter().any(|l| erases(l))
            || parts
                .iter()
                .any(|n| erases(&n.text) || erases(&n.desc) || rid_erases(n))
        {
            return no("this element starts a reset, an erase or a removal");
        }
        // A box with a cancel button in it is not a cancel button.
        let own = |n: &Node| n.idx == parts[0].idx || n.focus_owner == Some(parts[0].idx);
        let ok_button = parts.iter().any(|n| is_ok_button(n));
        if (!ok_button && parts.iter().any(|n| is_cancel_button(n) && own(n)))
            || (!labels.is_empty() && labels.iter().all(|l| leaves(l)))
        {
            return Ok(());
        }
        if is_reset_activity(self.component) {
            return no("this is a reset or erase screen");
        }
        let warned = self
            .nodes
            .iter()
            .any(|n| warns(&n.label()) || rid_erases(n));
        if warned && (ok_button || what.split(" / ").any(confirms)) {
            return no("this can confirm a reset, an erase or a removal that the screen shows");
        }
        let steps = |n: &Node| {
            rid_name(n).starts_with("guidedactions") || rid_name(n).starts_with("guidance_")
        };
        if !self.english && (ok_button || self.nodes.iter().any(steps)) {
            return no("the TV is not in English, so the server cannot see what this dialog does");
        }
        Ok(())
    }
}

/// The TestApp player is on top. TestApp has no media session, so the audio service must tell.
pub fn is_testapp_player(component: &str) -> bool {
    is_testapp(component) && component.ends_with(".PlayerActivity")
}

/// Is each audio player of this process at rest? `dump` is the answer of `dumpsys audio`.
/// When the dump names no player of the process, the server cannot tell, and the answer is no.
pub fn at_rest(dump: &str, pid: &str) -> bool {
    let mut found = false;
    for line in dump.lines() {
        let Some((_, rest)) = line.split_once(" u/pid:") else {
            continue;
        };
        let mut words = rest.split_whitespace();
        if words.next().and_then(|w| w.split_once('/')).map(|(_, p)| p) != Some(pid) {
            continue;
        }
        let state = words.next().and_then(|w| w.strip_prefix("state:"));
        if !matches!(state, Some("paused" | "stopped" | "idle" | "released")) {
            return false;
        }
        found = true;
    }
    found
}

/// The proof that the watch check was done. Only `allow` makes one, and `Adb::act` needs one.
pub struct Pass {
    forced: bool,
}

impl Pass {
    /// Someone may be watching, and the user asked for the action. Then the action is for that
    /// person, so it is not a test run.
    pub fn forced(&self) -> bool {
        self.forced
    }
}

/// The watch check. See `watched` for the arguments.
pub fn allow(
    component: &str,
    playing: Option<&str>,
    last_ms: Option<i64>,
    own: Option<(i64, i64)>,
    force: bool,
) -> Result<Pass, String> {
    match watched(component, playing, last_ms, own) {
        None => Ok(Pass { forced: false }),
        Some(_) if force => Ok(Pass { forced: true }),
        Some(who) => Err(format!("REFUSED by tv-mcp policy: {who}, and you did not start it. Someone may be watching. Nothing was sent. Send it again with force: true only when the user asked for this action.")),
    }
}

/// Who plays media now, if a person can be watching it. None: nobody, or we started it.
///
/// `last_ms` is the time of the last user activity on the TV (ms since start).
/// `own` is that time after our last input, and how long ago that was (seconds).
fn watched(
    component: &str,
    playing: Option<&str>,
    last_ms: Option<i64>,
    own: Option<(i64, i64)>,
) -> Option<String> {
    let live = matches!(
        package(component),
        "com.mediatek.wwtv.tvcenter" | "com.android.tv"
    );
    let who = match playing {
        Some(p) => format!("{p} plays"),
        None if live => "live TV or an HDMI input shows".to_string(),
        None => return None,
    };
    if let (Some(last), Some((ours, age))) = (last_ms, own) {
        let same = last >= ours && last <= ours + OWN_INPUT_MS;
        if same && (0..=OWN_FOR_SECS).contains(&age) {
            return None;
        }
    }
    Some(who)
}

/// Check the answer of the command that turns on the TestApp test-run guard:
/// the value of the property and the TV clock.
pub fn dry_is_on(answer: &str) -> bool {
    let n: Vec<i64> = answer
        .split_whitespace()
        .filter_map(|x| x.parse().ok())
        .collect();
    n.len() == 2 && (DRY_SECS - 10..=DRY_SECS).contains(&(n[0] - n[1]))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SETTINGS: &str = "com.android.tv.settings/.MainSettings";

    fn node(idx: usize, text: &str, x: i32, focused: bool, owner: Option<usize>) -> Node {
        Node {
            idx,
            text: text.into(),
            desc: String::new(),
            rid: String::new(),
            class: "V".into(),
            bounds: (x, 0, x + 100, 100),
            focusable: owner == Some(idx),
            focused,
            clickable: owner == Some(idx),
            selected: false,
            checked: None,
            scrollable: false,
            focus_owner: owner,
        }
    }
    /// A screen with one button for each label. `f` has the focus.
    fn screen(labels: &[&str], f: usize) -> Vec<Node> {
        labels
            .iter()
            .enumerate()
            .flat_map(|(i, l)| {
                let (b, x) = (i * 2, i as i32 * 200);
                [
                    node(b, "", x, i == f, Some(b)),
                    node(b + 1, l, x, false, Some(b)),
                ]
            })
            .collect()
    }
    fn check_focus(component: &str, nodes: &[Node]) -> Result<(), String> {
        let english = true;
        Screen {
            component,
            nodes,
            english,
        }
        .check_focus()
    }
    fn check_point(component: &str, nodes: &[Node], p: (i32, i32)) -> Result<(), String> {
        let english = true;
        Screen {
            component,
            nodes,
            english,
        }
        .check_point(p)
    }
    fn focus(comp: &str, labels: &[&str], f: usize) -> bool {
        check_focus(comp, &screen(labels, f)).is_ok()
    }
    /// A screen of buttons with these resource ids and labels. `f` has the focus.
    fn with_ids(comp: &str, english: bool, items: &[(&str, &str)], f: usize) -> Result<(), String> {
        let nodes: Vec<Node> = items
            .iter()
            .enumerate()
            .map(|(i, (rid, l))| Node {
                rid: format!("com.x:id/{rid}"),
                ..node(i, l, i as i32 * 200, i == f, Some(i))
            })
            .collect();
        let s = Screen {
            component: comp,
            nodes: &nodes,
            english,
        };
        let r = s.check_focus();
        assert_eq!(r.is_ok(), s.check_point((f as i32 * 200 + 50, 50)).is_ok());
        r
    }

    #[test]
    fn resource_ids_tell_a_reset_in_each_language() {
        let ok = |items: &[(&str, &str)], f| with_ids(SETTINGS, true, items, f).is_ok();
        for id in [
            "reset",
            "master_clear_button",
            "masterclear",
            "factory_row",
            "wipe_all",
            "eraseBtn",
            "uninstall_button",
            "format_confirm",
        ] {
            assert!(!ok(&[(id, "Weiter")], 0), "{id}");
            // The same id beside the focus: only a button that confirms is refused.
            assert!(!ok(&[(id, "?"), ("button1", "Weiter")], 1), "{id}");
            assert!(!ok(&[(id, "?"), ("button3", "Weiter")], 1), "{id}");
            assert!(!ok(&[(id, "?"), ("x", "OK")], 1), "{id}");
            assert!(ok(&[(id, "?"), ("button2", "Weiter")], 1), "{id}");
            assert!(ok(&[(id, "?"), ("row", "Weiter")], 1), "{id}");
        }
        assert!(ok(&[("time_format", "x"), ("button1", "OK")], 0));
        assert!(ok(&[("text", "Pair?"), ("button1", "OK")], 1));
        assert!(!ok(&[("button2", "Reset")], 0));
    }

    #[test]
    fn a_dialog_that_the_server_cannot_read_gets_only_cancel() {
        let go = |english, items: &[(&str, &str)], f| with_ids(SETTINGS, english, items, f).is_ok();
        let dialog = [
            ("message", "Kaikki"),
            ("button1", "Kylla"),
            ("button2", "Ei"),
            ("button3", "Muu"),
        ];
        assert!(go(true, &dialog, 1) && !go(false, &dialog, 1));
        assert!(go(false, &dialog, 2));
        assert!(!go(false, &dialog, 3));
        for id in ["guidedactions_item_title", "guidance_title"] {
            assert!(!go(false, &[(id, "Kylla"), ("x", "Muu")], 1), "{id}");
            assert!(go(true, &[(id, "Kylla"), ("x", "Muu")], 1), "{id}");
        }
        // The cancel button of a reset screen operates in each language.
        let reset = "com.android.tv.settings/.device.storage.ResetActivity";
        let two = [("button1", "Kylla"), ("button2", "Peruuta")];
        assert!(with_ids(reset, false, &two, 0).is_err());
        assert!(with_ids(reset, false, &two, 1).is_ok());
        // A normal page is open in each language, but not a known reset word.
        assert!(go(false, &[("title", "Verkko")], 0));
        for l in [
            "Auf Werkseinstellungen zurücksetzen",
            "Restablecer datos de fábrica",
            "恢复出厂设置",
            "初期化",
            "Réinitialiser",
        ] {
            assert!(!go(true, &[("title", l)], 0), "{l}");
        }
    }

    #[test]
    fn the_language_of_the_tv() {
        let p = "[persist.sys.locale]: [";
        let r = "[ro.product.locale]: [";
        assert!(is_english(&format!("{p}en-US]\n")));
        assert!(is_english(&format!("{p}en]")));
        assert!(!is_english(&format!("{r}en-US]\n{p}de-DE]")));
        assert!(is_english(&format!("{r}en-GB]\n{p}]")));
        assert!(!is_english(&format!("{p}enm-US]")));
        assert!(!is_english(""));
    }

    #[test]
    fn a_film_title_is_not_a_reset() {
        for l in [
            "chocolate factory",
            "Charlie and the Chocolate Factory",
            "Factory tour",
        ] {
            assert!(focus(SETTINGS, &["About", l], 1), "{l}");
        }
        for l in [
            "Factory",
            "Factory settings",
            "Factory default",
            "Uninstall",
            "Restore to defaults",
            "Restore defaults",
        ] {
            assert!(!focus(SETTINGS, &["About", l], 1), "{l}");
        }
    }

    #[test]
    fn a_long_press_of_power_is_refused_and_a_short_name_counts() {
        for k in [
            "26",
            "026",
            "KEYCODE_POWER",
            "177",
            "179",
            "181",
            "KEYCODE_TV_POWER",
        ] {
            assert!(long_press(k).unwrap_err().contains("power menu"), "{k}");
            assert!(activates(k), "{k}");
        }
        assert!(long_press("23").is_ok());
    }

    #[test]
    fn a_pass_needs_a_free_tv_or_force() {
        let app = "org.smarttube.stable/.Main";
        let p = Some("org.smarttube.stable");
        assert!(!allow(app, None, Some(5), None, false).unwrap().forced());
        assert!(!allow(app, None, Some(5), None, true).unwrap().forced());
        let e = allow(app, p, Some(5), None, false).err().unwrap();
        assert!(
            e.contains("REFUSED") && e.contains("org.smarttube.stable plays"),
            "{e}"
        );
        assert!(allow(app, p, Some(5), None, true).unwrap().forced());
    }

    #[test]
    fn reset_rows_are_refused_and_other_rows_are_not() {
        for bad in [
            "Factory reset",
            "Reset",
            "Factory data reset",
            "Erase everything",
            "Erase & format as removable storage",
            "Restore default settings",
            "Clear all data",
            "Delete all your personal data",
            "Format",
            "Wipe data",
        ] {
            assert!(!focus(SETTINGS, &["About", bad], 1), "{bad}");
        }
        // The focus is on another row of the same page.
        assert!(focus(
            SETTINGS,
            &["Android TV OS version", "Factory reset"],
            0
        ));
        for good in [
            "Network & Internet",
            "Digital audio output format",
            "Use 24-hour format",
            "Restart",
            "Presets",
        ] {
            assert!(focus(SETTINGS, &["About", good], 1), "{good}");
        }
    }

    #[test]
    fn confirm_buttons_are_refused_only_near_a_reset_text() {
        for text in [
            "Restore this TV?",
            "Back to the original state",
            "You lose all your personal data",
        ] {
            assert!(!focus(SETTINGS, &[text, "OK"], 1), "{text}");
            assert!(focus(SETTINGS, &[text, "About"], 0), "{text}");
        }
        let text = "This will erase all data from the TV";
        for b in [
            "OK",
            "Yes",
            "Continue",
            "Delete",
            " next ",
            "",
            "OK / You cannot go back",
        ] {
            assert!(!focus(SETTINGS, &[text, b], 1), "{b}");
            assert!(focus(SETTINGS, &["Bluetooth", b], 1), "{b}");
        }
        assert!(focus(SETTINGS, &[text, "Cancel"], 1));
    }

    #[test]
    fn on_a_reset_screen_only_cancel_is_allowed() {
        let c = "com.android.tv.settings/.device.storage.ResetActivity";
        assert!(!focus(c, &["Something", "Go"], 1));
        assert!(focus(c, &["Something", "Cancel"], 1));
        assert!(focus(SETTINGS, &["Something", "Go"], 1));
        assert!(!focus("com.x.settings/.FormatActivity", &["Go"], 0));
        // Only the class counts, not the package.
        assert!(focus("com.reset.settings/.Main", &["Go"], 0));
    }

    #[test]
    fn no_focus_is_refused() {
        let e = check_focus(SETTINGS, &screen(&["About"], 9)).unwrap_err();
        assert!(
            e.contains("REFUSED") && e.contains("no element has the focus"),
            "{e}"
        );
    }

    #[test]
    fn a_tap_is_judged_by_the_element_at_the_point() {
        let s = screen(&["About", "Factory reset"], 0);
        assert!(check_point(SETTINGS, &s, (50, 50)).is_ok());
        assert!(check_point(SETTINGS, &s, (250, 50)).is_err());
        // An empty point on a page with a reset text: the server cannot see what it does.
        assert!(check_point(SETTINGS, &s, (900, 50)).is_err());
        assert!(check_point(SETTINGS, &screen(&["About"], 0), (900, 50)).is_ok());
        // The smallest element at the point decides, not the page around it.
        let mut page = screen(&["Cancel", "Factory reset"], 0);
        let mut root = node(4, "", 0, false, Some(4));
        root.bounds = (0, 0, 1000, 100);
        page.push(root);
        page[2].focus_owner = Some(2);
        page.push(node(5, "Erase everything", 600, false, Some(4)));
        assert!(check_point(SETTINGS, &page, (50, 50)).is_ok());
        assert!(check_point(SETTINGS, &page, (650, 50)).is_err());
    }

    #[test]
    fn a_tap_goes_to_the_element_with_the_smallest_area() {
        // The small element is Cancel, and the large one erases. Both have the point.
        let tap = |small: (i32, i32, i32, i32), large: (i32, i32, i32, i32), p| {
            let mut s = screen(&["Cancel", "Erase everything"], 0);
            s[0].bounds = small;
            s[0].clickable = false; // focusable is sufficient
            s[2].bounds = large;
            (s[1].bounds, s[3].bounds) = ((0, 0, 1, 1), (0, 0, 1, 1));
            check_point(SETTINGS, &s, p).is_ok()
        };
        let small = (500, 500, 600, 600);
        for (large, name) in [
            ((400, 400, 700, 700), "around it"),
            ((0, 500, 600, 600), "far left"),
            ((500, 0, 600, 600), "far up"),
        ] {
            assert!(tap(small, large, (550, 550)), "{name}");
            assert!(!tap(large, small, (550, 550)), "{name}");
        }
        // Thin and tall, against a square with a larger area.
        assert!(tap((500, 500, 510, 700), (450, 500, 550, 600), (505, 550)));
        // Wide and low, against a tall one with a larger area.
        assert!(tap((500, 500, 700, 600), (500, 500, 700, 800), (550, 550)));
    }

    #[test]
    fn a_text_at_the_point_counts_when_it_is_not_in_the_element() {
        let mut s = screen(&["Option"], 0);
        assert!(check_point(SETTINGS, &s, (50, 50)).is_ok());
        s.push(node(2, "Erase everything", 0, false, None));
        assert!(check_point(SETTINGS, &s, (50, 50)).is_err());
    }

    #[test]
    fn keys_that_push_the_focus() {
        for k in [
            "KEYCODE_DPAD_CENTER",
            "23",
            "023",
            "KEYCODE_ENTER",
            "66",
            "KEYCODE_SPACE",
            "62",
            "KEYCODE_NUMPAD_ENTER",
            "160",
            "KEYCODE_BUTTON_A",
            "96",
            "KEYCODE_FOO",
            "keycode_enter",
            "KEYCODE_A",
        ] {
            assert!(activates(k), "{k}");
            assert!(!keeps_screen(k), "{k}");
        }
        for k in [
            "KEYCODE_BACK",
            "4",
            "KEYCODE_HOME",
            "3",
            "KEYCODE_SETTINGS",
            "176",
            "KEYCODE_WAKEUP",
            "KEYCODE_TAB",
            "82",
            "111",
            "223",
            "224",
        ] {
            assert!(!activates(k), "{k}");
            assert!(!keeps_screen(k), "{k}");
        }
        for k in [
            "KEYCODE_DPAD_DOWN",
            "20",
            "19",
            "21",
            "22",
            "KEYCODE_VOLUME_UP",
            "24",
            "25",
            "164",
            "KEYCODE_MEDIA_PLAY",
            "KEYCODE_7",
            "KEYCODE_DEL",
            "67",
            "KEYCODE_MOVE_END",
        ] {
            assert!(keeps_screen(k), "{k}");
            assert!(!activates(k), "{k}");
        }
        // `7` is the key code 7 (the digit 0), but nothing says so here: it counts as a push.
        assert!(activates("7"));
    }

    #[test]
    fn settings_apps_and_unreadable_apps_need_the_screen_check() {
        for c in [
            SETTINGS,
            "com.android.settings/.X",
            "com.mediatek.TvSettings/.X",
            "com.vt.tv.commonui/.X",
            "com.android.systemui/.X",
            "com.google.android.tungsten.setupwraith/.X",
            "unknown",
            "",
        ] {
            assert!(needs_screen_check(c), "{c}");
        }
        assert!(!needs_screen_check("org.example.testapp/.MainActivity"));
        // A Settings word in the activity name of another app does not count.
        assert!(!needs_screen_check("org.example.testapp/.SettingsScreen"));
        assert!(is_testapp("org.example.testapp/.MainActivity"));
        assert!(!is_testapp("org.example.testapp2/.MainActivity"));
        assert!(!is_testapp("x.y/org.example.testapp"));
    }

    #[test]
    fn who_is_watching() {
        let app = "org.smarttube.stable/.Main";
        let p = Some("org.smarttube.stable");
        assert_eq!(watched(app, None, Some(5), None), None);
        assert!(watched(app, p, Some(5000), None)
            .unwrap()
            .contains("org.smarttube.stable plays"));
        // Our own input was the last one.
        assert_eq!(watched(app, p, Some(5000), Some((5000, 0))), None);
        assert_eq!(watched(app, p, Some(6500), Some((5000, 1800))), None);
        // A person used the remote after us.
        assert!(watched(app, p, Some(6501), Some((5000, 5))).is_some());
        // The TV started again, our input is old, or the clock moved back.
        assert!(watched(app, p, Some(4999), Some((5000, 5))).is_some());
        assert!(watched(app, p, Some(5000), Some((5000, 1801))).is_some());
        assert!(watched(app, p, Some(5000), Some((5000, -1))).is_some());
        assert!(watched(app, p, None, Some((5000, 5))).is_some());
        // Live TV and HDMI have no media session.
        assert!(watched("com.mediatek.wwtv.tvcenter/.X", None, Some(5), None).is_some());
        assert!(watched("com.android.tv/.X", None, Some(5), None).is_some());
    }

    #[test]
    fn the_testapp_player() {
        assert!(is_testapp_player("org.example.testapp/.PlayerActivity"));
        assert!(!is_testapp_player("org.example.testapp/.MainActivity"));
        assert!(!is_testapp_player("a.b/.PlayerActivity"));
        assert!(!is_testapp_player("unknown"));
    }

    #[test]
    fn the_audio_players_of_a_process() {
        let line = |pid: &str, state: &str| {
            format!("  AudioPlaybackConfiguration piid:7 type:android.media.AudioTrack u/pid:10150/{pid} state:{state} attr:AudioAttributes: usage=USAGE_MEDIA\n")
        };
        for rest in ["paused", "stopped", "idle", "released"] {
            assert!(at_rest(&line("42", rest), "42"), "{rest}");
        }
        for busy in ["started", "unknown", "new-state", ""] {
            assert!(!at_rest(&line("42", busy), "42"), "{busy}");
        }
        // One started player is enough, in each order.
        let (p, s) = (line("42", "paused"), line("42", "started"));
        assert!(!at_rest(&format!("{p}{s}"), "42"));
        assert!(!at_rest(&format!("{s}{p}"), "42"));
        // Only the players of this process count, and there must be one.
        assert!(at_rest(&format!("{}{p}", line("420", "started")), "42"));
        assert!(!at_rest(&line("420", "paused"), "42"));
        assert!(!at_rest("  players:\n", "42"));
        assert!(!at_rest(" u/pid:42 state:paused", "42"));
        assert!(!at_rest(&p, ""));
    }

    #[test]
    fn the_dry_guard_answer() {
        assert!(dry_is_on("1900\n1000\n"));
        assert!(dry_is_on("1900\n1010"));
        assert!(!dry_is_on("1900\n1011"));
        assert!(!dry_is_on("1901\n1000"));
        assert!(!dry_is_on("\n1000"));
        assert!(!dry_is_on("1900"));
        assert!(!dry_is_on(""));
    }
}
