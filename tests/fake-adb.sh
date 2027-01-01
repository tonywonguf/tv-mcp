#!/bin/sh
# A fake adb for the tests. It reads the TV from files in $FAKE_TV and logs what the server sends.
#   fg         the component on top            sessions  the answer of dumpsys media_session
#   blind      dumpsys media_session fails: no first line
#   rc         the exit code of a command that is not named below
#   last       lastUserActivityTime (ms)       ui.xml    the UI dump
#   dry        the answer of the test-run guard command (default: it is on)
#   locale     the language of the TV (default: English)
#   pid audio  the process id of TestApp and the answer of dumpsys audio (default: nothing)
#   err        the error output of a command that changes something or is not named below
#   after/KEY/ files that replace the ones above when KEY arrives (a key that opens a screen)
cd "$FAKE_TV" || exit 1
[ "$1" = -s ] && shift 2
[ "$1" = connect ] && exit 0
cmd=$2
case "$cmd" in
  "dumpsys activity"*) echo "    topResumedActivity=ActivityRecord{1a2b u0 $(cat fg) t12}" ;;
  "dumpsys media_session"*) [ -f blind ] || echo "MEDIA SESSION SERVICE (dumpsys media_session)"; cat sessions ;;
  "pidof org.example.testapp") if [ -f pid ]; then cat pid; fi ;;
  "dumpsys audio"*) if [ -f audio ]; then cat audio; fi ;;
  "dumpsys power"*) echo "    lastUserActivityTime=$(cat last) (12 ms ago)" ;;
  "dumpsys display"*) echo "  mScreenState=ON" ;;
  "cmd media_session volume --stream 3 --get"*) echo "volume is 5 in range [0..100]" ;;
  "cmd package query-activities"*) echo "org.example.testapp/.MainActivity"; echo "org.smarttube.stable/.Main"; echo "org.other.app/.Main"; echo "com.vt.tv.usbota/.Main" ;;
  *"setprop debug.testapp.dryuntil"*) echo "DRY" >> log; if [ -f dry ]; then cat dry; else echo 1900; echo 1000; fi ;;
  "getprop | grep -F"*) if [ -f locale ]; then cat locale; else echo "[persist.sys.locale]: [en-US]"; fi ;;
  "settings get system font_scale") echo null ;;
  "uiautomator dump"*) [ -f ui.xml ] && cat ui.xml || echo "ERROR: could not get idle state." ;;
  *)
    echo "$cmd" >> log
    case "$cmd" in input*|"cmd input"*) echo $(($(cat last) + 100)) > last ;; esac
    k=${cmd##* }
    [ -d "after/$k" ] && cp "after/$k/"* .
    [ -f err ] && echo "Starting: Intent" && cat err >&2
    [ -f rc ] && exit "$(cat rc)"
    ;;
esac
exit 0
