#!/bin/bash
# Drives the app on an emulator with a remote's keys and keeps screenshots. Run by .github/workflows/android.yml.
set -u
mkdir -p shots
shot() { sleep "${2:-2}"; adb exec-out screencap -p > "shots/$1.png"; }
key() { for k in "$@"; do adb shell input keyevent "$k"; sleep 1; done; }
./target/release/test-addon --port 7070 --media-dir demo-media/addon --seed & addon=$!
adb reverse tcp:7070 tcp:7070
adb shell wm size 1920x1080; adb shell wm density 320
adb shell settings put system accelerometer_rotation 0; adb shell settings put system user_rotation 0
adb logcat -c
adb install emulator/test.apk || exit 1
app=io.github.stremflix.tv
adb shell am start -W -a android.intent.action.VIEW -d stremio://localhost:7070/manifest.json $app/.TvActivity
shot 01-link 15
key DPAD_CENTER; shot 02-keyboard 3
key ENTER; shot 03-installed 6
key BACK; shot 04-home 6
key DPAD_DOWN; shot 05-row 2
key DPAD_CENTER; shot 06-title 5
key DPAD_CENTER; shot 07-streams 4
key DPAD_CENTER; shot 08-playing 12
key I; shot 08b-stats 2; key I
playing=$(adb shell dumpsys audio | grep -c "$(adb shell pidof $app | tr -d "\r").*state:started")
key DPAD_DOWN; shot 09-controls 1
key DPAD_RIGHT DPAD_RIGHT; shot 10-controls 1
key HOME; shot 11-away 2
adb shell am start -W $app/.TvActivity; shot 12-back 4
key DPAD_CENTER; shot 13-resumed 4
key DPAD_DOWN DPAD_RIGHT DPAD_RIGHT DPAD_RIGHT DPAD_CENTER; shot 14-menu 1
key BACK BACK; shot 15-left 3
adb logcat -d > shots/logcat.txt
echo "app log:"; grep -E "RustStd|mpv|MediaCodec|CCodec" shots/logcat.txt | grep -v s_glBind | cut -c1-200 | tail -50
# In the log too, for whoever can read it but not download artifacts.
montage shots/[01]*.png -tile 3x -geometry 640x360+3+3 -quality 60 shots/sheet.jpg && { echo "sheet:begin"; base64 -w 4000 shots/sheet.jpg; echo "sheet:end"; }
echo "audio players started while playing: $playing"
pid=$(adb shell pidof $app | tr -d '\r')
kill $addon
[ "$playing" -gt 0 ] || { echo "nothing played"; exit 1; }
[ -n "$pid" ] && ! grep -q "Fatal signal\|panic: " shots/logcat.txt || { echo "the app crashed"; grep -B2 -A30 "Fatal signal\|panic: \|FATAL EXCEPTION" shots/logcat.txt | head -80; exit 1; }
