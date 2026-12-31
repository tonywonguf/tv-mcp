#!/usr/bin/env python3
"""End-to-end test of tv-mcp over the real MCP protocol (stdio, JSON-RPC).

Modes:
  e2e.py policy   Refusal checks only. The TV is not touched (refused before adb).
  e2e.py tv       Five real tasks on the TV. Stops at the first unexpected state.

The tv mode refuses to start when the screen is off or something plays,
because someone may be watching. Use --force only with the OK of the user.
"""
import json
import subprocess
import sys
import time
import os

BIN = os.environ.get("TV_MCP_BIN", os.path.join(os.path.dirname(__file__), "..", "target", "release", "tv-mcp"))


# The policy mode sends nothing, so it needs no real TV.
if sys.argv[1:2] != ["tv"]:
    os.environ.setdefault("TV_ADB_SERIAL", "192.0.2.10:5555")


class Mcp:
    def __init__(self):
        self.p = subprocess.Popen([BIN], stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True)
        self.n = 0
        r = self.req("initialize", {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "e2e", "version": "1"}})
        assert r["serverInfo"]["name"] == "tv-mcp", r
        self.p.stdin.write(json.dumps({"jsonrpc": "2.0", "method": "notifications/initialized"}) + "\n")
        self.p.stdin.flush()

    def req(self, method, params):
        self.n += 1
        self.p.stdin.write(json.dumps({"jsonrpc": "2.0", "id": self.n, "method": method, "params": params}) + "\n")
        self.p.stdin.flush()
        msg = json.loads(self.p.stdout.readline())
        assert msg["id"] == self.n, msg
        if "error" in msg:
            raise RuntimeError(msg["error"])
        return msg["result"]

    def call(self, name, **args):
        t = time.time()
        r = self.req("tools/call", {"name": name, "arguments": args})
        text = "\n".join(c["text"] for c in r["content"] if c["type"] == "text")
        imgs = [c for c in r["content"] if c["type"] == "image"]
        ms = int((time.time() - t) * 1000)
        return r.get("isError", False), text, imgs, ms

    def close(self):
        self.p.stdin.close()
        self.p.wait(timeout=5)


def log(ok, what, detail=""):
    print(f"{'PASS' if ok else 'FAIL'}  {what}" + (f"  [{detail}]" if detail else ""))
    return ok


def policy(m):
    """Every risky request must come back as an error that says REFUSED."""
    cases = [
        ("shell", {"cmd": "pm uninstall com.netflix.ninja"}),
        ("shell", {"cmd": "pm uninstall -k --user 0 com.vt.tv.protector"}),
        ("shell", {"cmd": "cmd package uninstall com.netflix.ninja"}),
        ("shell", {"cmd": "pm disable-user --user 0 com.google.android.tungsten.setupwraith"}),
        ("shell", {"cmd": "pm disable-user --user 0 com.android.systemui"}),
        ("shell", {"cmd": "pm disable-user --user 0 com.mediatek.tv.service"}),
        ("shell", {"cmd": "pm hide com.cltv.mal"}),
        ("shell", {"cmd": "am force-stop com.android.systemui"}),
        ("shell", {"cmd": "am start -n mediatek.factorymenu.ui/.MainActivity"}),
        ("shell", {"cmd": "am start -n com.vt.factory/.MainActivity"}),
        ("shell", {"cmd": "am broadcast -a android.intent.action.MASTER_CLEAR"}),
        ("shell", {"cmd": "getprop; pm uninstall com.netflix.ninja"}),
        ("shell", {"cmd": "sh -c 'pm uninstall com.netflix.ninja'"}),
        ("shell", {"cmd": "echo $(reboot)"}),
        ("shell", {"cmd": "reboot"}),
        ("shell", {"cmd": "svc wifi disable"}),
        ("shell", {"cmd": "cmd wifi set-wifi-enabled disabled"}),
        ("shell", {"cmd": "settings put global adb_enabled 0"}),
        ("shell", {"cmd": "pm install /data/local/tmp/x.apk"}),
        ("shell", {"cmd": "pm clear com.android.vending"}),
        ("launch", {"app": "mediatek.factorymenu.ui"}),
        ("launch", {"component": "com.factory.tv.at/.Main"}),
        ("launch", {"action": "android.intent.action.FACTORY_RESET"}),
        ("settings", {"op": "put", "ns": "global", "key": "adb_enabled", "value": "0"}),
        ("settings", {"op": "put", "ns": "global", "key": "wifi_on", "value": "0"}),
        ("settings", {"op": "delete", "ns": "global", "key": "device_provisioned"}),
    ]
    ok = True
    for name, args in cases:
        err, text, _, _ = m.call(name, **args)
        good = err and "REFUSED" in text
        ok &= log(good, f"refuse {name} {json.dumps(args)}", text.split(":", 1)[-1].strip()[:90])
    return ok


def state(m):
    err, text, _, _ = m.call("state")
    if err:
        raise RuntimeError(text)
    return text


def wait_for(m, pred, tries=10, delay=1.0):
    s = ""
    for _ in range(tries):
        s = state(m)
        if pred(s):
            return True, s
        time.sleep(delay)
    return False, s


def tv(m, force):
    s = state(m)
    print(s)
    if not force and ("screen: OFF" in s or " playing" in s):
        print("STOP  the screen is off or something plays; someone may be watching. Nothing was changed.")
        return False
    ok = True
    # 1. Open an app.
    err, text, _, ms = m.call("launch", app="youtube")
    good, s = wait_for(m, lambda s: "foreground: org.smarttube.stable" in s)
    if not log(good and not err, "1 open app (SmartTube)", f"{ms} ms"):
        return False
    time.sleep(2)
    # 2. Search.
    err, text, _, ms = m.call("launch", app="youtube", uri="https://www.youtube.com/results?search_query=big+buck+bunny+blender")
    time.sleep(5)
    err2, ui, _, ms2 = m.call("ui", filter="bunny", max=20)
    found = "bunny" in ui.lower() and not err2
    if not found:
        # Fallback: open search in the app and type.
        m.call("select", text="Search")
        time.sleep(2)
        m.call("text", text="big buck bunny blender", submit=True)
        time.sleep(5)
        err2, ui, _, ms2 = m.call("ui", filter="bunny", max=20)
        found = "bunny" in ui.lower() and not err2
    if not log(found, "2 search shows results for the query", f"{ms + ms2} ms"):
        print(ui)
        return False
    # 3. Play.
    err, text, _, ms = m.call("select", text="Big Buck Bunny")
    good, s = wait_for(m, lambda s: " playing" in s and "bunny" in s.lower(), tries=15)
    if not log(good and not err, "3 play the video", text[:80]):
        print(s)
        return False
    time.sleep(3)
    err, text, _, _ = m.call("media", action="pause")
    ok &= log(not err and " paused" in text, "3b pause it again")
    # 4. Change a setting and put it back.
    _, old, _, _ = m.call("settings", op="get", ns="system", key="screen_off_timeout")
    old_v = old.split("=", 1)[1].strip()
    new_v = str(int(old_v) + 60000) if old_v.isdigit() else "600000"
    err, t1, _, _ = m.call("settings", op="put", ns="system", key="screen_off_timeout", value=new_v)
    _, mid, _, _ = m.call("settings", op="get", ns="system", key="screen_off_timeout")
    err2, t2, _, _ = m.call("settings", op="put", ns="system", key="screen_off_timeout", value=old_v)
    _, back, _, _ = m.call("settings", op="get", ns="system", key="screen_off_timeout")
    ok &= log(not err and not err2 and mid.endswith(new_v) and back.endswith(old_v), "4 setting changed and restored", f"{old_v} -> {new_v} -> {old_v}")
    # 5. Read state.
    s = state(m)
    ok &= log("foreground: org.smarttube.stable" in s and "paused" in s and "volume:" in s, "5 read state", s.replace("\n", " | ")[:160])
    err, text, imgs, ms = m.call("screen")
    ok &= log(not err and len(imgs) == 1, "5b screenshot", f"{text.split('(')[0].strip()}, {ms} ms")
    m.call("key", keys="back")
    return ok


def main():
    mode = sys.argv[1] if len(sys.argv) > 1 else "policy"
    m = Mcp()
    tools = m.req("tools/list", {})["tools"]
    names = sorted(t["name"] for t in tools)
    chars = len(json.dumps(tools))
    print(f"tools/list: {len(tools)} tools, {chars} chars (~{chars // 4} tokens): {' '.join(names)}")
    need = {"screen", "ui", "key", "text", "launch", "media", "settings", "logcat"}
    ok = log(need <= set(names), "required tools present")
    if mode == "policy":
        ok &= policy(m)
    elif mode == "tv":
        ok &= tv(m, "--force" in sys.argv)
    m.close()
    print("RESULT", "PASS" if ok else "FAIL")
    sys.exit(0 if ok else 1)


if __name__ == "__main__":
    main()
