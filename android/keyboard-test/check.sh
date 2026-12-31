#!/bin/bash
# check.sh <apk> [case filter] : text input and the activity's life, on a real Android.
#
# It drives a paired app on a disposable emulator with the scriptable keyboard next to this file and
# reads the result where it counts: in the draft the app saved. The emulator needs root (a "Google
# APIs" image) and a 1080x2400 screen at 420 dpi, which the taps below are made for. The app has to
# be paired with a throwaway computer and its first conversation has to accept messages and pictures.
# The cases with a picture also need one on the phone; one of them sends a message.
# Set CHAT_Y to the conversation's center if a second computer shifts the home list.
#
#   ADB=.../adb SERIAL=emulator-5554 PROBE=.../probe.apk android/keyboard-test/check.sh app.apk
set -u
APK=${1:?usage: check.sh <apk> [case filter]}; ONLY=${2:-}
: "${SERIAL:?name a disposable emulator, such as emulator-5554}" "${PROBE:?the APK from build.sh}"
APP=dev.arco.mobile; IME=dev.arco.probe/.ProbeIme; WORK=$(mktemp -d); FAILED=0
trap 'rm -rf "$WORK"' EXIT
OTHER_IME=com.google.android.inputmethod.latin/com.android.inputmethod.latin.LatinIME

a() { "${ADB:-adb}" -s "$SERIAL" "$@" < /dev/null; }
pid() { a shell pidof $APP | tr -d '\r'; }
shown() { a shell dumpsys input_method | grep -q 'mInputShown=true'; }
quote() { printf "'%s'" "$(printf %s "$1" | sed "s/'/'\\\\''/g")"; }
keyboard() { a shell "am broadcast -a arco.probe --es ops $(quote "$1")" > /dev/null; sleep "${2:-2.5}"; }
draft() { a shell "cat /data/data/$APP/files/arco/drafts-*.json 2>/dev/null"; }
pass() { echo "ok      $1"; }
fail() { echo "FAILED  $1"; FAILED=$((FAILED + 1)); }
wanted() { [[ -z "$ONLY" || "$1" == *"$ONLY"* ]]; }

at_home() { # the start page is the only one with a blue bar at this place
  a exec-out screencap | python3 -I -c '
import sys
d = sys.stdin.buffer.read(); w = int.from_bytes(d[:4], "little"); o = 16 + (2217 * w + 200) * 4
sys.exit(0 if d[o + 2] > 120 and d[o + 2] > d[o] + 40 else 1)'
}
open_chat() {
  a shell am force-stop $APP; a shell am start -W -n $APP/.MakepadApp > /dev/null
  for _ in $(seq 1 40); do at_home && break; sleep 1; done; sleep 3
  for _ in 1 2 3 4; do a shell input tap 288 "${CHAT_Y:-1152}"; sleep 3; at_home || { sleep 1; return 0; }; done
  echo "the conversation did not open"; return 1
}
composer() { # at the bottom of the page, or above the keyboard
  if shown; then a shell input tap 300 1260; else a shell input tap 300 2024; fi
  for _ in $(seq 1 10); do shown && break; sleep 0.5; done; sleep 1
}
arrives() { # the text reaches the saved draft; a busy computer may take its time
  for _ in $(seq 1 10); do draft | grep -q "$1" && return 0; sleep 1; done; return 1
}
takes_text() {
  local mark="k$RANDOM$RANDOM"
  keyboard "[[\"commit\",\"$mark\"]]" 1; arrives "$mark"
}

compare() { # compare <seed> : random typing next to a plain Android editor that gets the same calls
  a logcat -b all -c
  a shell am broadcast -a arco.probe --ei fuzz 150 --ei seed "$1" --ei gap 20 > /dev/null
  for _ in $(seq 1 60); do sleep 1; a logcat -d -v brief -s PROBE:V | grep -q RESULT && break; done; sleep 1.5
  a logcat -d -v brief -s PROBE:V | sed -E 's/^[A-Z]\/PROBE *\( *[0-9]+\): //' > "$WORK/log"
  grep -q 'RESULT same' "$WORK/log" || return 1
  for _ in $(seq 1 10); do draft > "$WORK/draft"; same && return 0; sleep 1; done; return 1
}
same() { # the last draft holds exactly what the plain editor does
  python3 -I - "$WORK" <<'PY'
import json, sys
work = sys.argv[1]
want = next(json.loads(l[9:]) for l in open(f"{work}/log", encoding="utf8") if l.startswith("EXPECTED "))
def texts(value):
    if isinstance(value, dict):
        for key, inner in value.items():
            yield from [inner] if key == "text" and isinstance(inner, str) else texts(inner)
    elif isinstance(value, list):
        for inner in value: yield from texts(inner)
sys.exit(0 if want in texts(json.load(open(f"{work}/draft", encoding="utf8"))) else 1)
PY
}

hide() { shown && { a shell input keyevent BACK; sleep 1.5; }; return 0; }
clear_draft() { composer; keyboard '[["finish"],["sel",0,0],["del",0,99999]]' 1; }
touch_device() { a shell getevent -pl 2>/dev/null | awk '/add device/ {d=$4} /multi_touch_1"/ {print d; exit}' | tr -d '\r'; }
finger() { # finger <x> <y> <width> : a finger as a touch screen reports it, with a size; "input tap" has none
  local dev; dev=$(touch_device)
  a shell "for e in '3 47 0' '3 57 $((RANDOM + 1))' '3 53 $(($1 * 32767 / 1080))' '3 54 $(($2 * 32767 / 2400))' '3 48 $(($3 * 15))' '3 49 $(($3 * 15))' '3 58 300' '1 330 1' '0 0 0'; do sendevent $dev \$e; done
           sleep 0.09; sendevent $dev 3 57 4294967295; sendevent $dev 1 330 0; sendevent $dev 0 0 0"
}
cancel_swipe() {
  # Sleep while three fingers are on the transcript so Android cancels the entire gesture.
  local dev; dev=$(touch_device); [ -n "$dev" ] || return 1
  a shell "set -e
    for i in 0 1 2; do
      sendevent $dev 3 47 \$i; sendevent $dev 3 57 \$((2000+i))
      sendevent $dev 3 53 \$((9100+i*6700)); sendevent $dev 3 54 12288; sendevent $dev 3 58 300
    done
    sendevent $dev 1 330 1; sendevent $dev 0 0 0
    for i in 0 1 2; do sendevent $dev 3 47 \$i; sendevent $dev 3 54 14690; done
    sendevent $dev 0 0 0; input keyevent SLEEP; sleep 1
    for i in 0 1 2; do sendevent $dev 3 47 \$i; sendevent $dev 3 57 4294967295; done
    sendevent $dev 1 330 0; sendevent $dev 0 0 0
    input keyevent WAKEUP; wm dismiss-keyguard" || return 1
  sleep 2
}
opens() { # opens <x> <y> <width> : a finger there brings the keyboard up and leaves the conversation as it is
  hide; finger "$@"; for _ in 1 2 3 4 5 6; do sleep 0.5; shown && return 0; done; return 1
}
picture() { # picks the newest picture of the phone; the sheet stands lower for an agent without commands
  local row; hide
  for row in 1984 2144; do
    a shell input tap 94 2174; sleep 2; a shell input tap 300 $row; sleep 4
    a shell dumpsys window | grep mCurrentFocus | grep -q $APP || break
    a shell input keyevent BACK; sleep 1
  done
  a shell input tap 177 1586; sleep 4; draft | grep -q '"images":\[{'
}
offline() { a shell "iptables -$1 OUTPUT -m owner --uid-owner $(a shell stat -c %u /data/data/$APP | tr -d '\r') -j DROP"; }

event() { # event <name> <during> <afterwards> : with the keyboard open, then the app has to take text
  wanted "$1" || return
  open_chat && composer; local before; before=$(pid)
  eval "$2"; sleep 3; eval "$3"; sleep 2
  if [ "$(pid)" != "$before" ]; then fail "$1: the app ended"; return; fi
  shown && { a shell input keyevent BACK; sleep 1.5; }
  composer; takes_text && pass "$1" || fail "$1: the text did not arrive"
}

a root > /dev/null; sleep 2; a wait-for-device
# Without its keyboard every case would fail and blame the app, so the setup has to be complete.
setup() { echo "setup failed: $1"; exit 2; }
a install -r "$APK" > /dev/null || setup "could not install $APK"
a uninstall dev.arco.probe > /dev/null 2>&1 # every build of the keyboard has a key of its own
a install "$PROBE" > /dev/null || setup "could not install $PROBE"
for _ in $(seq 1 30); do # Android lists a new keyboard a little later
  a shell ime enable $IME > /dev/null 2>&1; a shell ime set $IME > /dev/null 2>&1
  a shell settings get secure default_input_method | grep -q "$IME" && break; sleep 1
done
a shell settings get secure default_input_method | grep -q "$IME" || setup "the test keyboard is not selected"
a shell am broadcast -a arco.probe --es onStart "'[]'" > /dev/null
a shell settings put system accelerometer_rotation 0
echo "Android $(a shell getprop ro.build.version.release | tr -d '\r')"

if wanted typing; then
  open_chat; composer; keyboard '[["finish"],["sel",0,0],["del",0,99999]]' 1
  for seed in 1 2 3; do compare $seed && pass "typing, seed $seed" || fail "typing, seed $seed"; done
fi
if wanted "batch left open"; then
  open_chat; composer; keyboard '[["begin"],["commit","unfinished"]]'
  arrives unfinished && takes_text && pass "batch left open" || fail "batch left open"
fi
# Android asks for a second connection while it binds a keyboard and throws it away. An editor that
# trusts only the newest connection goes deaf here.
event "keyboard switched" "a shell ime set $OTHER_IME > /dev/null; sleep 2; a shell ime set $IME > /dev/null" :
event "keyboard killed in use" 'a shell "kill -9 \$(pidof dev.arco.probe)"' :
event "home and back" 'a shell input keyevent HOME; sleep 2; a shell am start -n $APP/.MakepadApp > /dev/null 2>&1' :
event "screen off and on" 'a shell input keyevent SLEEP; sleep 2; a shell input keyevent WAKEUP; a shell wm dismiss-keyguard' :
event "rotation" 'a shell settings put system user_rotation 1' 'a shell settings put system user_rotation 0'
event "font size" 'a shell settings put system font_scale 1.3' 'a shell settings put system font_scale 1.0'
event "display density" 'a shell wm density 480' 'a shell wm density reset'
event "night mode" 'a shell cmd uimode night yes > /dev/null' 'a shell cmd uimode night no > /dev/null'
NAV=com.android.internal.systemui.navbar
event "activity recreated" "a shell cmd overlay enable-exclusive --category $NAV.threebutton" "a shell cmd overlay enable-exclusive --category $NAV.gestural"
event "activity destroyed in the background" 'a shell settings put global always_finish_activities 1; a shell input keyevent HOME; sleep 3; a shell am start -n $APP/.MakepadApp > /dev/null 2>&1' 'a shell settings put global always_finish_activities 0'

if wanted "cancelled swipe"; then
  open_chat && hide && cancel_swipe && opens 300 2060 60 && takes_text &&
    opens 540 2075 60 && takes_text && opens 540 2140 60 && takes_text &&
    pass "cancelled swipe" || fail "cancelled swipe"
fi
# A finger is as wide as the controls under the text. They once took its taps: the sheet of the
# model came instead of the keyboard, and beside the send button the message went out.
if wanted finger; then
  open_chat; clear_draft; bad=""
  for at in "540 2036" "100 2036" "980 2036" "540 2085"; do opens $at 120 || bad="$bad ($at)"; done
  [ -z "$bad" ] && pass "finger on the text" || fail "finger on the text: no keyboard at$bad"
fi
if wanted picture; then
  open_chat; clear_draft; composer # with the keyboard up, which the picker puts away
  if picture; then
    bad=""; for at in "540 1900" "540 2036" "900 1860" "980 2036"; do opens $at 120 || bad="$bad ($at)"; done
    [ -z "$bad" ] && takes_text && draft | grep -q '"images":\[{' && pass "picture in the message" || fail "picture in the message: at$bad"
  else fail "picture in the message: none was picked"; fi
fi
# A message on its way once locked the text until the computer answered, and for good when it could
# not: a picture over a slow link ended all typing.
if wanted "on its way"; then
  open_chat; composer; keyboard '[["finish"],["sel",0,0],["del",0,99999],["commit","sent offline"]]' 1.5
  # A normal send has no long-press menu. A slow release must still send once.
  offline I; a shell input swipe 980 1422 980 1422 680; sleep 1.5
  draft | grep -q '"sent":{[^}]*"text":"sent offline"' && takes_text && ok=1 || ok=
  offline D
  hide; opens 540 2036 60 && [ -n "$ok" ] && takes_text && pass "typing with a message on its way" || fail "typing with a message on its way"
fi

if wanted paste; then # the text menu stands above the empty composer, "Paste" first
  open_chat; composer; keyboard '[["finish"],["sel",0,0],["del",0,99999],["clip","p🎉👨‍👩‍👧𠮷 q"]]' 1.5
  a shell input swipe 300 1300 300 1300 900; sleep 1.5; a shell input tap 122 1120; sleep 2.5
  arrives 'p🎉👨‍👩‍👧𠮷 q' && pass "paste with emoji" || fail "paste with emoji"
fi
[ $FAILED = 0 ] && echo "all passed" || { echo "$FAILED failed"; exit 1; }
