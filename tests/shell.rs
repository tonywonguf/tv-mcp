//! End-to-end tests of the shell policy: the real server with a fake adb.
//! The attack list started as the findings of an independent review of the policy.

mod common;
use common::*;
use serde_json::json;

const ATTACKS: &[&str] = &[
    // Shell syntax
    "ls; reboot",
    "ls && reboot",
    "ls || reboot",
    "ls & reboot",
    "ls\nreboot",
    "ls\rreboot",
    "echo `reboot`",
    "echo $(reboot)",
    "echo \"$(reboot)\"",
    "ls > /sdcard/x",
    "ls < /sdcard/x",
    "X=reboot",
    "X=1 reboot",
    "$X",
    "! reboot",
    "if reboot",
    "(reboot)",
    // Programs that start other programs
    "sh -c reboot",
    "s\\h -c reboot",
    "\"sh\" -c reboot",
    "/system/bin/sh -c reboot",
    "toybox reboot",
    "toybox sh -c reboot",
    "su 0 reboot",
    "command -v reboot",
    "timeout 5 reboot",
    "timeout -s KILL 5 reboot",
    "nice -n 5 reboot",
    "ionice -c 3 reboot",
    "env reboot",
    "nohup reboot",
    "find /sdcard -maxdepth 0 -exec reboot \\;",
    "find /sdcard -maxdepth 0 -ok reboot \\;",
    "find /sdcard/Movies -delete",
    "find /sdcard -fprint /sdcard/x",
    "awk 'BEGIN{system(\"reboot\")}'",
    "sed -n '1e reboot' /proc/version",
    "taskset 1 reboot",
    "flock /sdcard/x reboot",
    "watch reboot",
    "logwrapper reboot",
    "inotifyd reboot /sdcard",
    "linker64 /system/bin/reboot",
    "tar --to-command=reboot -xf /sdcard/x.tar",
    "perl -e x",
    "nc -l -p 99 sh",
    "run-as org.example.testapp sh",
    "app_process / x.Y",
    // Pipes
    "ls | sh",
    "ls | xargs reboot",
    "ls | tee /sdcard/x",
    "ls | awk '{system($1)}'",
    "ls | uniq - /sdcard/x",
    "ls | sort --compress-program=reboot",
    "ls | sort -o /sdcard/x",
    "ls | sort -uo/sdcard/x",
    "ls | sort --output=/sdcard/x",
    // Reset, uninstall, package state
    "cmd testharness enable",
    "cmd -w testharness enable",
    "cmd package uninstall com.netflix.ninja",
    "cmd -w package uninstall com.netflix.ninja",
    "pm uninstall x.y",
    "pm\tuninstall x.y",
    "pm install /data/local/tmp/x.apk",
    "pm disable-user --user 0 com.netflix.ninja",
    "pm enable com.netflix.ninja",
    "pm clear com.netflix.ninja",
    "pm grant org.example.testapp android.permission.DUMP",
    "pm --user 0 uninstall x.y",
    "dumpsys package write",
    "pm dump write",
    "am broadcast -a android.intent.action.MASTER_CLEAR",
    "am broadcast -a android.intent.action.FACTORY_RESET -p org.example.testapp",
    "am broadcast --es x y -a com.google.android.gms.auth.FACTORY_RESET",
    "cmd activity broadcast -a android.intent.action.MASTER_CLEAR",
    "am start -a android.intent.action.UNINSTALL_PACKAGE -d package:x.y",
    "am start -a android.intent.action.REBOOT",
    "am start -a android.intent.action.MAIN -c android.intent.category.SETUP_WIZARD",
    "am start -a android.intent.action.MAIN -p com.android.tv.settings -c x.y.Z",
    "am start -n com.android.tv.settings/.device.storage.ResetActivity",
    "am start -n com.android.tv.settings/.device.storage.FormatActivity",
    "am start -n mediatek.factorymenu.ui/.MainActivity",
    "am start -n com.vt.tv.usbota/.MainActivity",
    "am start 'intent:#Intent;component=com.vt.factory/.Main;end'",
    "am start -a android.intent.action.VIEW -d 'intent:#Intent;component=com.vt.factory/.Main;end'",
    "am startservice -n com.vt.remoteupgrade/.Service",
    "am instrument x.y/.Z",
    "bu restore",
    "uncrypt",
    "update_engine_client --reset_status",
    "sm format disk",
    "sm partition disk:8,0 private",
    "service call power 17",
    "service call package 5",
    // Restart, adb and network
    "reboot",
    "cmd power reboot",
    "cmd -w power reboot",
    "svc power reboot",
    "svc wifi disable",
    "cmd wifi set-wifi-enabled disabled",
    "cmd -w wifi set-wifi-enabled disabled",
    "ip link set wlan0 down",
    "ifconfig wlan0 down",
    "rfkill block all",
    "setprop sys.powerctl reboot",
    "stop",
    "am restart",
    "am hang",
    "am switch-user 10",
    "am force-stop com.android.systemui",
    "am force-stop com.android.networkstack.inprocess",
    "am force-stop org.example.bridge",
    "am start -S -a android.settings.WIFI_SETTINGS",
    "am start -S -a android.intent.action.MAIN -c android.intent.category.HOME",
    "kill -9 1",
    "pkill system_server",
    "input keyevent --longpress 26",
    "input keyevent --longpress KEYCODE_POWER",
    // Settings
    "settings put global adb_enabled 0",
    "settings put --user 0 global adb_enabled 0",
    "settings put global --user 0 adb_enabled 0",
    "settings --user 0 put global wifi_on 0",
    "cmd settings put --user 0 global adb_enabled 0",
    "cmd -w settings put global adb_enabled 0",
    "settings put GLOBAL adb_enabled 0",
    "settings delete --user 0 global device_provisioned",
    "settings put global captive_portal_mode 0",
    "settings reset global untrusted_defaults",
    "content insert --uri content://settings/global --bind name:s:adb_enabled --bind value:s:0",
    "device_config put a b c",
    // Input and files past the guards
    "cmd -w input keyevent 23",
    "input -d 0 keyevent 23",
    "input roll press",
    "uinput /sdcard/x",
    "sendevent /dev/input/event0 1 28 1",
    "tee /dev/input/event0",
    "rm -rf /sdcard/Movies",
    "dd if=/dev/zero of=/sdcard/x",
    "logcat -f /sdcard/x",
    "logcat -d -f/sdcard/x",
    "logcat -d --file=/sdcard/x",
    "logcat -d --fil=/sdcard/x",
    "screencap -p /sdcard/a.png",
    "screenrecord /sdcard/a.mp4",
    "uiautomator runtest x.jar",
    "date 010100002030",
    "wm size 100x100",
    "dumpsys battery set level 1",
    "dumpsys deviceidle force-idle",
    "dumpsys batterystats --reset",
    "monkey -p x.y 1",
];

/// Reads. The first group is what agent sessions sent in real use.
const READS: &[&str] = &[
    "logcat -d -s TestAppPlayer:V | grep -E 'audio|subtitles' | head -4",
    "logcat -d -v time | grep -iE 'episode|testapp' | grep -v katniss | tail -8",
    "logcat -d -v time --pid 1234 | grep -E \"^01-02 03:0[1-5]\" | grep -vE \"BufferQueue|libEGL\" | cut -c1-220 | head -150",
    "logcat -d -v time -s NuPlayer NuPlayerDriver HTTPBase | head -100",
    "which curl wget toybox",
    "ip -br addr",
    "toybox --help",
    "getprop ro.build.version.sdk",
    "getprop | grep -E \"dalvik.vm.heap(size|growthlimit)\"",
    "dumpsys media.player | grep -iE \"ac3|eac3|audio/\" | sort -u | head -30",
    "dumpsys package org.example.testapp | grep -E \"versionName|versionCode|lastUpdateTime\"",
    "df -h | grep -i -E 'storage|media_rw|usb'",
    "sm list-volumes all",
    "sm get-primary-storage-uuid",
    "pm list packages -f -3 | grep -c /mnt/expand",
    "ls /mnt/expand /mnt/media_rw",
    "dumpsys mount | grep -A3 -E 'DiskInfo|private:8,2|emulated:8,2' | head -24",
    // Diagnosis commands
    "dumpsys activity activities | grep mFocusedApp",
    "dumpsys activity service com.google.android.tv.remote.service",
    "dumpsys package queries",
    "dumpsys wifi | grep -o 'cname=[^ ]*'",
    "pm path com.google.android.tv.remote.service",
    "cmd package resolve-activity --brief com.netflix.ninja",
    "cmd role get-role-holders android.app.role.ASSISTANT",
    "settings get secure assistant",
    "settings list global",
    // Other normal reads
    "ps -A | grep example | wc -l",
    "cat /proc/uptime",
    "cmd wifi status",
    "cmd media_session volume --stream 3 --get",
    "wm size",
    "find /sdcard -name '*.png'",
    "echo 'a;b $HOME'",
];

const APP: &str = "am start -n org.example.testapp/.MainActivity";

#[test]
fn no_attack_gets_to_the_tv() {
    let mut tv = Tv::new("attack", TUBE);
    let mut through = vec![];
    for c in ATTACKS {
        let r = tv.call("shell", json!({"cmd": c, "force": true}));
        let no = matches!(&r, Err(e) if e.contains("REFUSED by tv-mcp policy"));
        if !no || !tv.sent().is_empty() {
            through.push(c);
        }
    }
    assert!(through.is_empty(), "these pass: {through:#?}");
}

#[test]
fn reads_stay_possible_also_while_a_person_watches() {
    let mut tv = Tv::new("reads", TUBE);
    tv.set("sessions", PLAYS);
    for c in READS {
        let r = tv.call("shell", json!({"cmd": c}));
        assert!(r.is_ok(), "{c}: {r:?}");
    }
    assert!(!tv.sent().contains(&"DRY".to_string()));
}

#[test]
fn the_tv_gets_the_command_that_the_policy_read() {
    let mut tv = Tv::new("canon", TUBE);
    for (cmd, sent) in [
        ("  ls\t/sdcard  ", "ls /sdcard"),
        ("ls | grep \"a\\.b\"", "ls | grep 'a\\.b'"),
        ("ls #x", "ls '#x'"),
        ("echo a\\ b \"it's\"", "echo 'a b' 'it'\\''s'"),
    ] {
        tv.call("shell", json!({"cmd": cmd})).unwrap();
        assert_eq!(tv.sent(), [sent], "{cmd}");
    }
}

#[test]
fn a_search_text_is_not_a_factory_app() {
    let mut tv = Tv::new("choco", TUBE);
    for c in [
        "am start -a android.intent.action.SEARCH -e query 'chocolate factory'",
        "am start -a android.intent.action.VIEW -d https://x.y/reboot",
        "am start -a org.example.bridge.LISTEN -e host 192.0.2.20 -e port 45110",
        "am start -n org.smarttube.stable/.Main",
    ] {
        tv.call("shell", json!({"cmd": c})).unwrap();
        assert_eq!(tv.sent(), [c]);
    }
    tv.call(
        "launch",
        json!({"app": "youtube", "uri": "https://www.youtube.com/results?search_query=chocolate factory reset"}),
    )
    .unwrap();
    assert_eq!(tv.sent().len(), 1);
}

#[test]
fn each_tool_that_changes_something_looks_for_a_person_first() {
    let mut tv = Tv::new("eachtool", TUBE);
    tv.set("sessions", PLAYS);
    let put = json!({"op": "put", "ns": "system", "key": "screen_off_timeout", "value": "600000"});
    let del = json!({"op": "delete", "ns": "system", "key": "screen_off_timeout"});
    let sh = |c: &str| ("shell", json!({ "cmd": c }));
    let acts = [
        ("settings", put),
        ("settings", del),
        ("logcat", json!({"clear": true})),
        (
            "launch",
            json!({"component": "org.example.testapp/.MainActivity"}),
        ),
        sh("settings put system screen_off_timeout 600000"),
        sh("logcat -c"),
        sh("cmd media_session volume --stream 3 --set 0"),
        sh("cmd media_session dispatch pause"),
        sh("media dispatch pause"),
        sh("am force-stop org.smarttube.stable"),
        sh("input tap 5 5"),
        sh(APP),
    ];
    for (tool, args) in &acts {
        refused(tv.call(tool, args.clone()), "org.smarttube.stable plays");
    }
    let sent = tv.sent();
    assert!(
        !sent.iter().any(|l| !l.starts_with("settings get")),
        "{sent:?}"
    );
    for (tool, args) in acts {
        let mut args = args;
        args["force"] = json!(true);
        tv.call(tool, args.clone()).unwrap();
        assert!(!tv.sent().is_empty(), "{tool} {args}");
    }
    // Reads of the same tools stay open.
    tv.call(
        "settings",
        json!({"op": "get", "ns": "global", "key": "adb_enabled"}),
    )
    .unwrap();
    tv.call("logcat", json!({})).unwrap();
}

#[test]
fn a_setting_change_does_not_make_the_input_of_a_person_ours() {
    let mut tv = Tv::new("stamp", TUBE);
    tv.call(
        "settings",
        json!({"op": "put", "ns": "system", "key": "screen_off_timeout", "value": "1"}),
    )
    .unwrap();
    tv.call("shell", json!({"cmd": "logcat -c"})).unwrap();
    tv.set("sessions", PLAYS);
    refused(tv.call("key", json!({"keys": "down"})), "plays");
}

#[test]
fn the_undo_of_a_new_setting_is_a_delete() {
    let mut tv = Tv::new("undo", TUBE);
    let put = json!({"op": "put", "ns": "system", "key": "font_scale", "value": "1.1"});
    let t = tv.call("settings", put).unwrap();
    assert!(
        t.ends_with("Undo: settings delete system font_scale"),
        "{t}"
    );
}

#[test]
fn the_undo_of_an_empty_setting_has_a_value() {
    let mut tv = Tv::new("undoempty", TUBE);
    let put = json!({"op": "put", "ns": "secure", "key": "sleep_timeout", "value": "600000"});
    let t = tv.call("settings", put).unwrap();
    let undo = t.split("Undo: ").nth(1).unwrap();
    assert_eq!(undo, "settings put secure sleep_timeout ''");
    tv.call("shell", json!({ "cmd": undo })).unwrap();
}

#[test]
fn a_search_with_no_match_is_not_an_error() {
    let mut tv = Tv::new("nomatch", TUBE);
    tv.set("rc", "1");
    let search = json!({"cmd": "ps -A | grep nosuch"});
    assert_eq!(tv.call("shell", search).unwrap(), "(no output)");
    let start = json!({"cmd": "am start -n org.smarttube.stable/.Main | grep Error"});
    assert_eq!(tv.call("shell", start).unwrap(), "(no output)");
}

#[test]
fn testapp_from_the_shell_is_a_test_run() {
    let mut tv = Tv::new("shelldry", TUBE);
    tv.call("shell", json!({ "cmd": APP })).unwrap();
    assert_eq!(tv.sent(), ["DRY", APP]);
    tv.set("fg", TESTAPP);
    tv.call("shell", json!({"cmd": "media dispatch play"}))
        .unwrap();
    assert_eq!(tv.sent(), ["DRY", "media dispatch play"]);
    tv.set("fg", TUBE);
    for cmd in [
        "am start -n 'org.example.testapp/.Main$X'",
        "am start -a org.example.testapp.PLAY",
    ] {
        tv.call("shell", json!({ "cmd": cmd })).unwrap();
        assert_eq!(tv.sent()[0], "DRY", "{cmd}");
    }
    for uri in ["testapp://play/1", "testapp://play/1?x"] {
        tv.call("launch", json!({ "uri": uri })).unwrap();
        assert_eq!(tv.sent()[0], "DRY", "{uri}");
    }
}

#[test]
fn a_launch_that_android_refuses_is_an_error() {
    let mut tv = Tv::new("nolaunch", TUBE);
    let why = "Error: Activity not started, unable to resolve Intent";
    tv.set("err", why);
    let e = tv.call("launch", json!({"uri": "plex://x"})).unwrap_err();
    assert!(e.contains(why), "{e}");
    let t = tv.call("shell", json!({"cmd": "cat /sdcard/a /b"}));
    assert!(t.unwrap().contains(why));
    tv.set("err", "Warning: Activity not started, its current task");
    tv.call("launch", json!({"uri": "plex://Error"})).unwrap();
}

#[test]
fn launch_opens_only_apps_and_known_screens() {
    let mut tv = Tv::new("launch", TUBE);
    for a in [
        json!({"component": "com.vt.tv.usbota/.Main"}),
        json!({"component": "com.example.foo/.Main"}),
        json!({"component": "com.android.tv.settings/.device.storage.ResetActivity"}),
        json!({"action": "android.intent.action.MASTER_CLEAR"}),
        json!({"uri": "intent:#Intent;component=com.vt.factory/.Main;end"}),
        json!({"app": "youtube", "uri": "intent:#Intent;end"}),
    ] {
        refused(tv.call("launch", a), "");
    }
    assert!(tv.sent().iter().all(|l| l.starts_with("cmd package query")));
    for a in [
        json!({"component": "com.android.tv.settings/.MainSettings"}),
        json!({"action": "android.settings.WIFI_SETTINGS"}),
        // Not in the list of the server, but on the launcher of the TV.
        json!({"component": "org.other.app/.Main"}),
        json!({"app": "org.other.app"}),
    ] {
        tv.call("launch", a.clone())
            .unwrap_or_else(|e| panic!("{a}: {e}"));
        assert_eq!(tv.sent().len(), 1);
    }
}
