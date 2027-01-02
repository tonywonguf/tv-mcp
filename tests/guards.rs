//! End-to-end tests of the input guards: the real server with a fake adb.

mod common;
use common::*;
use serde_json::json;

#[test]
fn input_to_testapp_turns_on_the_test_run_guard_first() {
    let mut tv = Tv::new("dry", TESTAPP);
    tv.set("ui.xml", &Tv::screen(&["Play", "Search"], 0));
    tv.call("key", json!({"keys": "down down"})).unwrap();
    assert_eq!(tv.sent(), ["DRY", "DPAD_DOWN", "DPAD_DOWN"]);
    tv.call("key", json!({"keys": "ok", "long": true})).unwrap();
    assert_eq!(
        tv.sent(),
        ["DRY", "input keyevent --longpress KEYCODE_DPAD_CENTER"]
    );
    tv.call("tap", json!({"x": 5, "y": 6})).unwrap();
    assert_eq!(tv.sent(), ["DRY", "input tap 5 6"]);
    tv.call("select", json!({"text": "Play"})).unwrap();
    assert_eq!(tv.sent(), ["DRY", "DPAD_CENTER"]);
    tv.call("select", json!({"text": "Play", "click": false}))
        .unwrap();
    assert_eq!(tv.sent(), ["DRY"]);
    tv.call("text", json!({"text": "a b", "submit": true}))
        .unwrap();
    assert_eq!(
        tv.sent(),
        [
            "DRY",
            "input text a",
            "DRY",
            "input text %sb",
            "DRY",
            "ENTER"
        ]
    );
    tv.call("media", json!({"action": "vol_up"})).unwrap();
    assert_eq!(tv.sent(), ["DRY", "VOLUME_UP"]);
    tv.call("media", json!({"action": "next"})).unwrap();
    assert_eq!(tv.sent(), ["DRY", "MEDIA_NEXT"]);
    tv.call("shell", json!({"cmd": "input keyevent 23"}))
        .unwrap();
    assert_eq!(tv.sent(), ["DRY", "input keyevent 23"]);
}

#[test]
fn reads_and_other_apps_do_not_touch_the_test_run_guard() {
    let mut tv = Tv::new("nodry", TUBE);
    tv.call("key", json!({"keys": "down ok"})).unwrap();
    assert_eq!(tv.sent(), ["DPAD_DOWN", "DPAD_CENTER"]);
    tv.set("fg", TESTAPP);
    tv.call("state", json!({})).unwrap();
    tv.call("media", json!({"action": "volume"})).unwrap();
    tv.call("media", json!({"action": "status"})).unwrap();
    assert!(tv.sent().is_empty());
}

#[test]
fn a_key_that_opens_testapp_turns_on_the_guard_before_the_next_key() {
    let mut tv = Tv::new("open", TUBE);
    tv.set("after/KEYCODE_DPAD_CENTER/fg", TESTAPP);
    tv.call("key", json!({"keys": "down ok down down", "delay_ms": 0}))
        .unwrap();
    assert_eq!(
        tv.sent(),
        [
            "DPAD_DOWN",
            "DPAD_CENTER",
            "DRY",
            "DPAD_DOWN KEYCODE_DPAD_DOWN"
        ]
    );
    tv.set("fg", TUBE);
    tv.call("launch", json!({"app": "org.example.testapp"}))
        .unwrap();
    assert_eq!(
        tv.sent(),
        ["DRY", "am start -n org.example.testapp/.MainActivity"]
    );
    tv.call("launch", json!({"app": "youtube"})).unwrap();
    assert_eq!(tv.sent(), ["am start -n org.smarttube.stable/.Main"]);
}

#[test]
fn no_key_goes_to_testapp_when_the_guard_does_not_turn_on() {
    let mut tv = Tv::new("dryfail", TESTAPP);
    tv.set("dry", "\n1000\n");
    let e = tv.call("key", json!({"keys": "ok"})).unwrap_err();
    assert!(e.contains("test-run guard did not turn on"), "{e}");
    assert_eq!(tv.sent(), ["DRY"]);
}

#[test]
fn a_walk_to_factory_reset_stops_before_ok() {
    let mut tv = Tv::new("reset", SETTINGS);
    tv.set("ui.xml", &Tv::screen(&["About", "Factory reset"], 0));
    tv.set(
        "after/KEYCODE_DPAD_RIGHT/ui.xml",
        &Tv::screen(&["About", "Factory reset"], 1),
    );
    let r = tv.call("key", json!({"keys": "right ok ok"}));
    assert!(
        r.as_ref().unwrap_err().contains("(1 of 3 keys were sent)"),
        "{r:?}"
    );
    refused(r, "Factory reset");
    assert_eq!(tv.sent(), ["DPAD_RIGHT"]);
    // A refused key is not our input: it must not hide the input of a person.
    let own = tv.dir.join("state/tv-mcp/last-input");
    std::fs::remove_file(&own).unwrap();
    refused(tv.call("key", json!({"keys": "ok"})), "Factory reset");
    assert!(!own.exists());
    // `force` does not open this door.
    refused(
        tv.call("key", json!({"keys": "23", "force": true})),
        "Factory reset",
    );
    refused(
        tv.call("key", json!({"keys": "enter", "long": true})),
        "Factory reset",
    );
    refused(
        tv.call("key", json!({"keys": "right ok", "delay_ms": 0})),
        "Factory reset",
    );
    assert_eq!(tv.sent(), ["DPAD_RIGHT"]);
    refused(
        tv.call("select", json!({"text": "Factory reset"})),
        "Factory reset",
    );
    refused(
        tv.call("tap", json!({"text": "Factory reset"})),
        "Factory reset",
    );
    refused(tv.call("tap", json!({"x": 250, "y": 50})), "Factory reset");
    refused(
        tv.call("text", json!({"text": "a", "submit": true})),
        "Factory reset",
    );
    refused(tv.call("text", json!({"text": "a b"})), "Factory reset");
    refused(
        tv.call("shell", json!({"cmd": "input tap 250 50"})),
        "raw input",
    );
    refused(
        tv.call("shell", json!({"cmd": "cmd input keyevent 23"})),
        "raw input",
    );
    assert!(tv.sent().is_empty());
    // Other rows, moves and the way out operate.
    tv.call("select", json!({"text": "Factory reset", "click": false}))
        .unwrap();
    tv.call("tap", json!({"text": "About"})).unwrap();
    tv.call("key", json!({"keys": "left back home"})).unwrap();
    assert_eq!(tv.sent(), ["input tap 50 50", "DPAD_LEFT", "BACK", "HOME"]);
    tv.set("ui.xml", &Tv::screen(&["About", "Factory reset"], 0));
    tv.call("key", json!({"keys": "ok"})).unwrap();
    assert_eq!(tv.sent(), ["DPAD_CENTER"]);
}

#[test]
fn a_percent_sign_is_typed_as_it_is() {
    let mut tv = Tv::new("percent", TUBE);
    for (text, sent) in [
        ("50% off", vec!["input text 50%", "input text %soff"]),
        ("a%sb", vec!["input text a%", "input text sb"]),
    ] {
        tv.call("text", json!({ "text": text })).unwrap();
        assert_eq!(tv.sent(), sent);
    }
}

#[test]
fn the_screen_is_checked_before_each_space_and_enter() {
    let mut tv = Tv::new("spaces", SETTINGS);
    let reset = Tv::screen(&["About", "Factory reset"], 1);
    tv.set("after/%s/ui.xml", &reset);
    tv.set("after/abc/ui.xml", &reset);
    for (args, sent) in [
        (json!({"text": "   "}), "input text %s"),
        (json!({"text": "abc", "submit": true}), "input text abc"),
    ] {
        tv.set("ui.xml", &Tv::screen(&["About", "Factory reset"], 0));
        refused(tv.call("text", args), "Factory reset");
        assert_eq!(tv.sent(), [sent]);
    }
}

#[test]
fn buttons_that_forget_or_remove_are_refused() {
    let mut tv = Tv::new("forget", SETTINGS);
    for label in [
        "Forget",
        "Forget network",
        "Remove account",
        "Remove this account",
        "Remove work profile",
        "Deinstallieren",
        "Désinstaller",
        "Desinstalar",
        "Disinstalla",
        "アンインストール",
    ] {
        tv.set("ui.xml", &Tv::screen(&[label], 0));
        no_way_in(&mut tv, label, 50);
    }
    tv.set("ui.xml", &Tv::screen(&["Remove account", "OK"], 1));
    refused(tv.call("key", json!({"keys": "ok"})), "confirm");
    assert!(tv.sent().is_empty());
}

#[test]
fn a_tap_on_the_edge_of_two_rows_counts_for_the_lower_row() {
    let mut tv = Tv::new("edge", SETTINGS);
    let row = |text: &str, y: i32| {
        let label = format!(
            "<node text=\"{text}\" bounds=\"[10,{}][390,{}]\"/>",
            y + 10,
            y + 90
        );
        format!(
            "<node focusable=\"true\" clickable=\"true\" bounds=\"[0,{y}][400,{}]\">{label}</node>",
            y + 100
        )
    };
    tv.set(
        "ui.xml",
        &page(&[row("About", 0), row("Factory reset", 100)]),
    );
    refused(tv.call("tap", json!({"x": 5, "y": 100})), "Factory reset");
    tv.call("tap", json!({"x": 5, "y": 99})).unwrap();
    assert_eq!(tv.sent(), ["input tap 5 99"]);
}

#[test]
fn media_sessions_that_the_server_cannot_read_stop_an_action() {
    let mut tv = Tv::new("blind", TUBE);
    tv.set("blind", "");
    refused(tv.call("key", json!({"keys": "down"})), "media sessions");
    assert!(tv.sent().is_empty());
    tv.call("key", json!({"keys": "down", "force": true}))
        .unwrap();
    assert_eq!(tv.sent(), ["DPAD_DOWN"]);
}

#[test]
fn a_film_that_starts_during_a_long_call_stops_the_rest() {
    let mut tv = Tv::new("long", TUBE);
    let dir = tv.dir.clone();
    let person = std::thread::spawn(move || {
        while std::fs::read_to_string(dir.join("log")).unwrap().is_empty() {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        std::thread::sleep(std::time::Duration::from_millis(2000));
        std::fs::write(dir.join("last"), "900000").unwrap();
        std::fs::write(dir.join("sessions"), PLAYS).unwrap();
    });
    let keys = json!({"keys": "down*2", "delay_ms": 5000});
    refused(tv.call("key", keys), "(1 of 2 keys were sent)");
    person.join().unwrap();
    assert_eq!(tv.sent(), ["DPAD_DOWN"]);
    // The server did not take the input of the person for its own.
    refused(tv.call("key", json!({"keys": "down"})), "plays");
}

#[test]
fn a_settings_screen_that_opens_in_the_middle_is_checked() {
    let mut tv = Tv::new("middle", TUBE);
    tv.set("ui.xml", &Tv::screen(&["Erase everything"], 0));
    tv.set("after/KEYCODE_SETTINGS/fg", SETTINGS);
    refused(
        tv.call("key", json!({"keys": "settings ok"})),
        "Erase everything",
    );
    assert_eq!(tv.sent(), ["SETTINGS"]);
    tv.set("fg", TUBE);
    refused(
        tv.call("shell", json!({"cmd": "input keyevent 176 23"})),
        "Use the key tool",
    );
    assert!(tv.sent().is_empty());
    tv.call("shell", json!({"cmd": "input keyevent 20 20 23"}))
        .unwrap();
    assert_eq!(tv.sent(), ["input keyevent 20 20 23"]);
}

#[test]
fn a_settings_screen_that_opens_late_is_checked() {
    let mut tv = Tv::new("late", TUBE);
    let about = Tv::screen(&["About", "Factory reset"], 0);
    let reset = Tv::screen(&["About", "Factory reset"], 1);
    tv.set("after/KEYCODE_DPAD_RIGHT/fg", SETTINGS);
    tv.set("after/KEYCODE_DPAD_RIGHT/ui.xml", &reset);
    for (tool, args) in [
        ("key", json!({"keys": "settings right ok"})),
        ("select", json!({"text": "Factory reset"})),
    ] {
        tv.set("fg", TUBE);
        tv.set("ui.xml", &about);
        refused(tv.call(tool, args), "Factory reset");
        assert!(!tv.sent().contains(&"DPAD_CENTER".to_string()), "{tool}");
    }
}

#[test]
fn a_settings_screen_that_cannot_be_read_gets_no_push() {
    let mut tv = Tv::new("nodump", SETTINGS);
    refused(
        tv.call("key", json!({"keys": "down ok"})),
        "cannot read this Settings screen",
    );
    assert_eq!(tv.sent(), ["DPAD_DOWN"]);
    refused(
        tv.call("tap", json!({"x": 5, "y": 5})),
        "cannot read this Settings screen",
    );
    assert!(tv.sent().is_empty());
}

#[test]
fn nothing_goes_to_the_tv_while_a_person_watches() {
    let mut tv = Tv::new("watch", TUBE);
    tv.set("sessions", PLAYS);
    tv.set("ui.xml", &Tv::screen(&["Play"], 0));
    for (tool, args) in [
        ("key", json!({"keys": "down"})),
        ("text", json!({"text": "a"})),
        ("tap", json!({"x": 1, "y": 1})),
        ("select", json!({"text": "Play"})),
        ("launch", json!({"app": "youtube"})),
        ("media", json!({"action": "pause"})),
        ("media", json!({"action": "volume", "level": 3})),
        ("shell", json!({"cmd": "input keyevent 4"})),
        (
            "shell",
            json!({"cmd": "am force-stop org.smarttube.stable"}),
        ),
    ] {
        refused(tv.call(tool, args), "org.smarttube.stable plays");
    }
    assert!(tv.sent().is_empty());
    // Reads stay open.
    for (tool, args) in [
        ("state", json!({})),
        ("ui", json!({})),
        ("media", json!({"action": "volume"})),
        ("shell", json!({"cmd": "getprop ro.product.model"})),
    ] {
        tv.call(tool, args).unwrap();
    }
    assert_eq!(tv.sent(), ["getprop ro.product.model"]);
    // The user asked for it. The next action needs `force` again: a person still watches.
    tv.call("media", json!({"action": "vol_up", "force": true}))
        .unwrap();
    assert_eq!(tv.sent(), ["VOLUME_UP"]);
    refused(tv.call("key", json!({"keys": "down"})), "plays");
}

#[test]
fn each_form_of_the_playback_state_is_read() {
    let mut tv = Tv::new("states", TUBE);
    for (state, free) in [
        ("PLAYING(3)", false),
        ("BUFFERING(6)", false),
        ("10", false),
        ("?", false),
        ("PAUSED(2)", true),
        ("STOPPED(1)", true),
    ] {
        tv.set(
            "sessions",
            &PLAYS.replace("state=3", &format!("state={state}")),
        );
        let r = tv.call("key", json!({"keys": "down"}));
        assert_eq!(r.is_ok(), free, "{state}: {r:?}");
    }
}

#[test]
fn playback_that_the_agent_started_is_not_a_person() {
    let mut tv = Tv::new("own", TUBE);
    tv.set("after/KEYCODE_DPAD_CENTER/sessions", PLAYS);
    tv.call("key", json!({"keys": "ok"})).unwrap();
    tv.call("media", json!({"action": "next"})).unwrap();
    tv.call("tap", json!({"x": 1, "y": 1})).unwrap();
    assert_eq!(tv.sent(), ["DPAD_CENTER", "MEDIA_NEXT", "input tap 1 1"]);
    // Then a person takes the remote.
    tv.set("last", "60000");
    refused(tv.call("key", json!({"keys": "down"})), "plays");
}

#[test]
fn playback_that_the_agent_started_long_ago_can_have_a_person() {
    let mut tv = Tv::new("old", TUBE);
    tv.set("sessions", PLAYS);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    tv.set("state/tv-mcp/last-input", &format!("5000 {}\n", now - 1700));
    tv.call("key", json!({"keys": "down"})).unwrap();
    assert_eq!(tv.sent(), ["DPAD_DOWN"]);
    // The action saved its own time, and it is in the log.
    let saved = std::fs::read_to_string(tv.dir.join("state/tv-mcp/last-input")).unwrap();
    let at: u64 = saved.split_whitespace().nth(1).unwrap().parse().unwrap();
    assert!((now..now + 30).contains(&at), "{saved}");
    let log = std::fs::read_to_string(tv.dir.join("state/tv-mcp/actions.log")).unwrap();
    assert!(log.contains(" key KEYCODE_DPAD_DOWN"), "{log}");
    tv.set("state/tv-mcp/last-input", &format!("5000 {}\n", now - 1900));
    refused(tv.call("key", json!({"keys": "down"})), "plays");
}

#[test]
fn a_person_who_watches_testapp_keeps_the_watch_reports() {
    let mut tv = Tv::new("real", TESTAPP);
    tv.set(
        "sessions",
        &PLAYS.replace("org.smarttube.stable", "org.example.testapp"),
    );
    tv.call("media", json!({"action": "next", "force": true}))
        .unwrap();
    assert_eq!(tv.sent(), ["MEDIA_NEXT"]);
}

fn button(rid: &str, text: &str, x: i32, focused: bool) -> String {
    format!("<node text=\"{text}\" resource-id=\"{rid}\" focusable=\"true\" clickable=\"true\" focused=\"{focused}\" bounds=\"[{x},0][{},100]\"/>", x + 100)
}
fn page(nodes: &[String]) -> String {
    format!(
        "<?xml version='1.0'?><hierarchy rotation=\"0\">{}</hierarchy>",
        nodes.concat()
    )
}

/// Each way to push the element with the focus, which is `label` at x.
fn no_way_in(tv: &mut Tv, label: &str, x: i32) {
    for (tool, args) in [
        ("key", json!({"keys": "ok"})),
        ("key", json!({"keys": "enter", "long": true})),
        ("select", json!({ "text": label })),
        ("tap", json!({ "text": label })),
        ("tap", json!({"x": x, "y": 50})),
        ("text", json!({"text": "", "submit": true})),
        ("shell", json!({"cmd": "input keyevent 23"})),
    ] {
        refused(tv.call(tool, args.clone()), "");
        assert!(tv.sent().is_empty(), "{tool} {args} on {label}");
    }
}

#[test]
fn a_label_in_a_row_counts_for_each_point_of_the_row() {
    let mut tv = Tv::new("row", SETTINGS);
    let label = "<node text=\"Factory reset\" bounds=\"[0,0][200,100]\"/>";
    for row in [
        format!("<node clickable=\"true\" bounds=\"[0,0][400,100]\">{label}</node>"),
        format!("<node focusable=\"true\" focused=\"true\" bounds=\"[0,0][400,100]\"><node focusable=\"true\" bounds=\"[0,0][200,100]\">{label}</node></node>"),
    ] {
        tv.set("ui.xml", &page(&[row]));
        refused(tv.call("tap", json!({"x": 300, "y": 50})), "Factory reset");
        refused(tv.call("key", json!({"keys": "ok"})), "");
    }
    assert!(tv.sent().is_empty());
}

#[test]
fn a_reset_dialog_is_refused_in_each_language() {
    let mut tv = Tv::new("lang", SETTINGS);
    let (b1, b2) = ("android:id/button1", "android:id/button2");
    // The activity says it.
    tv.set(
        "fg",
        "com.android.tv.settings/.device.storage.ResetActivity",
    );
    tv.set("ui.xml", &page(&[button("", "Alles weg", 0, true)]));
    no_way_in(&mut tv, "Alles weg", 50);
    // The resource id says it.
    tv.set("fg", SETTINGS);
    let rid = "com.android.tv.settings:id/master_clear_confirm";
    tv.set("ui.xml", &page(&[button(rid, "Weiter", 0, true)]));
    no_way_in(&mut tv, "Weiter", 50);
    let title = button("com.android.tv.settings:id/reset_title", "?", 400, false);
    tv.set("ui.xml", &page(&[title, button(b1, "Ja", 0, true)]));
    no_way_in(&mut tv, "Ja", 50);
    // Nothing says it, but the server cannot read this language: only the cancel button operates.
    let ask = |f| page(&[button(b1, "Kylla", 0, f), button(b2, "Peruuta", 200, !f)]);
    tv.set(
        "locale",
        "[persist.sys.locale]: [fi-FI]\n[ro.product.locale]: [en-US]",
    );
    tv.set("ui.xml", &ask(true));
    no_way_in(&mut tv, "Kylla", 50);
    tv.set("ui.xml", &ask(false));
    tv.call("key", json!({"keys": "ok"})).unwrap();
    tv.call("tap", json!({"text": "Peruuta"})).unwrap();
    assert_eq!(tv.sent(), ["DPAD_CENTER", "input tap 250 50"]);
    // The same dialog in English, with no word about a reset, operates.
    tv.set("locale", "[persist.sys.locale]: [en-US]");
    tv.set("ui.xml", &ask(true));
    tv.call("key", json!({"keys": "ok"})).unwrap();
    assert_eq!(tv.sent(), ["DPAD_CENTER"]);
}

#[test]
fn vendor_and_system_apps_are_checked_like_settings() {
    let mut tv = Tv::new("vendor", "com.vt.tv.commonui/.Menu");
    tv.set("ui.xml", &Tv::screen(&["Info", "Factory reset"], 1));
    no_way_in(&mut tv, "Factory reset", 250);
    tv.set("ui.xml", &Tv::screen(&["Clear cache", "Clear data"], 1));
    no_way_in(&mut tv, "Clear data", 250);
    tv.set(
        "fg",
        "com.google.android.packageinstaller/com.android.packageinstaller.UninstallerActivity",
    );
    tv.set("ui.xml", &Tv::screen(&["App info", "OK"], 1));
    no_way_in(&mut tv, "OK", 250);
    tv.set("fg", "com.android.vending/.Details");
    tv.set("ui.xml", &Tv::screen(&["Open", "Uninstall"], 1));
    no_way_in(&mut tv, "Uninstall", 250);
}

#[test]
fn an_action_that_was_done_is_not_an_error_when_observe_fails() {
    let mut tv = Tv::new("observe", TUBE);
    for o in ["ui", "x"] {
        let r = tv.call("key", json!({"keys": "ok", "observe": o}));
        assert_eq!(r.unwrap(), "pressed DPAD_CENTER");
        assert_eq!(tv.sent(), ["DPAD_CENTER"]);
    }
}

#[test]
fn a_long_press_of_power_is_refused() {
    let mut tv = Tv::new("power", TUBE);
    for k in ["KEYCODE_POWER", "26", "KEYCODE_TV_POWER"] {
        refused(
            tv.call("key", json!({"keys": k, "long": true, "force": true})),
            "power menu",
        );
    }
    assert!(tv.sent().is_empty());
    tv.call("key", json!({"keys": "26"})).unwrap();
}

const PLAYER: &str = "org.example.testapp/.PlayerActivity";

fn player_line(pid: u32, state: &str) -> String {
    format!("  AudioPlaybackConfiguration piid:39 type:android.media.AudioTrack u/pid:10150/{pid} state:{state} attr:AudioAttributes: usage=USAGE_MEDIA content=CONTENT_TYPE_MOVIE flags=0x800 tags= bundle=null\n")
}

#[test]
fn a_person_who_watches_testapp_is_not_disturbed() {
    let mut tv = Tv::new("tvapp-plays", PLAYER);
    tv.set("pid", "4321\n");
    tv.set("audio", &player_line(4321, "started"));
    let e = tv.call("key", json!({"keys": "ok"})).unwrap_err();
    assert!(e.contains("TestApp plays"), "{e}");
    assert!(tv.sent().is_empty());
    // force sends it, without the test-run guard: the watch reports stay on.
    tv.call("key", json!({"keys": "ok", "force": true}))
        .unwrap();
    assert_eq!(tv.sent(), ["DPAD_CENTER"]);
}

#[test]
fn a_paused_testapp_player_takes_keys() {
    let mut tv = Tv::new("tvapp-paused", PLAYER);
    tv.set("pid", "4321\n");
    // Another app that plays a sound does not count.
    tv.set(
        "audio",
        &(player_line(4321, "paused") + &player_line(999, "started")),
    );
    tv.call("key", json!({"keys": "ok"})).unwrap();
    assert_eq!(tv.sent(), ["DRY", "DPAD_CENTER"]);
}

#[test]
fn a_testapp_player_that_the_server_cannot_read_counts_as_playing() {
    let mut tv = Tv::new("tvapp-unknown", PLAYER);
    refused(tv.call("key", json!({"keys": "ok"})), "TestApp plays");
    tv.set("pid", "4321\n");
    refused(tv.call("key", json!({"keys": "ok"})), "TestApp plays");
    tv.set("audio", &player_line(999, "paused"));
    refused(tv.call("key", json!({"keys": "ok"})), "TestApp plays");
    assert!(tv.sent().is_empty());
}

#[test]
fn testapp_playback_that_the_server_started_takes_keys() {
    let mut tv = Tv::new("tvapp-own", TESTAPP);
    tv.set("after/KEYCODE_DPAD_CENTER/fg", PLAYER);
    tv.set("pid", "4321\n");
    tv.set("audio", &player_line(4321, "started"));
    tv.call("key", json!({"keys": "ok"})).unwrap();
    tv.call("key", json!({"keys": "back"})).unwrap();
    assert_eq!(tv.sent(), ["DRY", "DPAD_CENTER", "DRY", "BACK"]);
}

const PAUSED: &str = "package=org.smarttube.stable\n active=true\n state=PlaybackState {state=2, position=5000, speed=0.0}\n";

#[test]
fn a_forced_call_does_not_make_the_playback_ours() {
    let mut tv = Tv::new("forcedlong", TUBE);
    tv.set("sessions", PLAYS);
    tv.set("after/KEYCODE_MEDIA_PAUSE/sessions", PAUSED);
    tv.set("after/KEYCODE_MEDIA_PLAY/sessions", PLAYS);
    tv.call(
        "key",
        json!({"keys": "pause left left play", "delay_ms": 2600, "force": true}),
    )
    .unwrap();
    assert_eq!(tv.sent().len(), 4);
    refused(tv.call("key", json!({"keys": "down"})), "plays");
}

// adb ends with code 255 and says nothing when the connection drops.
#[test]
fn an_action_that_adb_did_not_finish_is_an_error() {
    let mut tv = Tv::new("dropped", TUBE);
    tv.set("rc", "255");
    let r = tv.call("key", json!({"keys": "ok"}));
    assert!(r.is_err(), "{r:?}");
}

#[test]
fn an_action_that_fails_without_a_text_is_an_error() {
    let mut tv = Tv::new("silent", TUBE);
    tv.set("rc", "1");
    let r = tv.call("key", json!({"keys": "ok"}));
    assert!(r.is_err(), "{r:?}");
}

#[test]
fn a_box_with_a_cancel_button_in_it_is_not_a_cancel_button() {
    let mut tv = Tv::new(
        "box",
        "com.android.tv.settings/.device.storage.ResetActivity",
    );
    let buttons = button("android:id/button1", "Kylla", 0, false)
        + &button("android:id/button2", "Peruuta", 200, false);
    tv.set("ui.xml", &page(&[format!("<node focusable=\"true\" clickable=\"true\" focused=\"true\" bounds=\"[0,0][400,100]\">{buttons}</node>")]));
    refused(tv.call("key", json!({"keys": "ok"})), "");
    // The buttons cannot take the focus, so the box is their owner.
    let buttons = buttons.replace("focusable=\"true\"", "focusable=\"false\"");
    tv.set("ui.xml", &page(&[format!("<node focusable=\"true\" clickable=\"true\" focused=\"true\" bounds=\"[0,0][400,100]\">{buttons}</node>")]));
    refused(tv.call("key", json!({"keys": "ok"})), "");
    assert!(tv.sent().is_empty());
}

#[test]
fn force_while_blind_is_a_forced_action() {
    let mut tv = Tv::new("blindforce", TUBE);
    tv.set("blind", "");
    tv.call("key", json!({"keys": "down", "force": true}))
        .unwrap();
    std::fs::remove_file(tv.dir.join("blind")).unwrap();
    tv.set("sessions", PLAYS);
    refused(tv.call("key", json!({"keys": "down"})), "plays");
}

#[test]
fn a_description_beside_the_text_does_not_hide_a_format_or_factory_button() {
    let mut tv = Tv::new("desc", SETTINGS);
    for (text, desc) in [
        ("Format", "USB drive"),
        ("Factory", "Open"),
        ("USB drive", "Format"),
        ("Open", "Factory"),
    ] {
        tv.set(
            "ui.xml",
            &format!("<?xml version='1.0'?><hierarchy rotation=\"0\"><node text=\"{text}\" content-desc=\"{desc}\" focusable=\"true\" clickable=\"true\" focused=\"true\" bounds=\"[0,0][100,100]\"/></hierarchy>"),
        );
        refused(tv.call("key", json!({"keys": "ok"})), "reset, an erase");
        refused(tv.call("tap", json!({"x": 5, "y": 5})), "reset, an erase");
        assert!(tv.sent().is_empty(), "{text} / {desc}");
    }
}

#[test]
fn a_call_that_gives_no_input_does_not_make_the_input_of_a_person_ours() {
    for (name, tool, args, err) in [
        (
            "stop",
            "shell",
            json!({"cmd": "am force-stop org.smarttube.stable"}),
            "",
        ),
        (
            "cast",
            "shell",
            json!({"cmd": "am broadcast -n org.example.testapp/.R -a org.example.testapp.GO"}),
            "",
        ),
        (
            "service",
            "shell",
            json!({"cmd": "am start-foreground-service -p org.example.testapp"}),
            "",
        ),
        ("pause", "shell", json!({"cmd": "media dispatch pause"}), ""),
        ("typed", "text", json!({"text": ""}), ""),
        (
            "failed",
            "launch",
            json!({"uri": "plex://x"}),
            "Error: Activity not started",
        ),
        (
            "shfail",
            "shell",
            json!({"cmd": "am start -n org.smarttube.stable/.Main"}),
            "Error: Activity not started",
        ),
    ] {
        let mut tv = Tv::new(name, TUBE);
        if !err.is_empty() {
            tv.set("err", err);
        }
        let _ = tv.call(tool, args);
        tv.set("sessions", PLAYS);
        refused(tv.call("key", json!({"keys": "down"})), "plays");
    }
}

#[test]
fn a_video_that_the_agent_started_is_ours() {
    for (name, tool, args) in [
        ("launched", "launch", json!({"app": "youtube"})),
        (
            "shstart",
            "shell",
            json!({"cmd": "am start -n org.smarttube.stable/.Main"}),
        ),
        (
            "shactivity",
            "shell",
            json!({"cmd": "am start-activity -n org.smarttube.stable/.Main"}),
        ),
        ("shplay", "shell", json!({"cmd": "media dispatch play"})),
        (
            "shsession",
            "shell",
            json!({"cmd": "cmd media_session dispatch play"}),
        ),
        ("shtap", "shell", json!({"cmd": "input tap 1 1"})),
        ("typed-ok", "text", json!({"text": "a"})),
        ("enter", "text", json!({"text": "", "submit": true})),
        ("cleared", "text", json!({"text": "", "clear": true})),
    ] {
        let mut tv = Tv::new(name, TUBE);
        tv.call(tool, args).unwrap();
        tv.set("sessions", PLAYS);
        tv.call("key", json!({"keys": "down"})).unwrap();
    }
}
