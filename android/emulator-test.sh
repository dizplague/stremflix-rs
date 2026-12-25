#!/bin/bash
# Drives the app on an emulator with a remote's keys and keeps screenshots. Run by .github/workflows/android.yml.
set -u
mkdir -p shots
shot() { sleep "${2:-2}"; adb exec-out screencap -p > "shots/$1.png"; }
key() { for k in "$@"; do adb shell input keyevent "$k"; sleep 1; done; }
./target/release/test-addon --port 7070 --media-dir demo-media/addon --seed > addon.log & addon=$!
sleep 5
# The seeder's port, so the emulator reaches it at the same address.
peer=$(grep -o "x.pe=127.0.0.1:[0-9]*" addon.log | grep -o "[0-9]*$"); adb reverse "tcp:$peer" "tcp:$peer"
adb reverse tcp:7070 tcp:7070
adb shell wm size 1920x1080; adb shell wm density 320
adb shell settings put system accelerometer_rotation 0; adb shell settings put system user_rotation 0
adb logcat -c
adb install emulator/test.apk || exit 1
app=io.github.stremflix.tv
# How many of the app's audio players run now; the lines go to the log.
sound() { local pid; pid=$(adb shell pidof $app | tr -d '\r'); adb shell dumpsys audio | grep "/$pid " | sed "s/^/$1: /" >&2; adb shell dumpsys audio | grep "/$pid " | grep -c "state:started"; }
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
playing=$(sound first)
key DPAD_DOWN; shot 09-controls 1
key DPAD_RIGHT DPAD_RIGHT; shot 10-controls 1
key HOME; shot 11-away 2
adb shell am start -W $app/.TvActivity; shot 12-back 4
key DPAD_CENTER; shot 13-resumed 4
key DPAD_DOWN DPAD_RIGHT DPAD_RIGHT DPAD_RIGHT DPAD_CENTER; shot 14-menu 1
key BACK BACK; shot 15-left 3
key DPAD_DOWN DPAD_CENTER; shot 16-torrent 12
torrent=$(sound torrent)
key BACK
sleep 2; key DPAD_UP DPAD_CENTER; shot 16b-again 8; again=$(sound again)
key BACK
# Over https: needs Android's certificate check to work. Cinemeta is Stremio's own catalog of titles, without streams.
adb shell am start -W -a android.intent.action.VIEW -d stremio://v3-cinemeta.strem.io/manifest.json $app/.TvActivity
sleep 4; key DPAD_CENTER; sleep 2; key ENTER; shot 17-https 8
key BACK; shot 18-home 12
adb logcat -d > shots/logcat.txt
echo "app log:"; grep -E "RustStd|mpv|AudioTrack|AudioFlinger|AudioManager" shots/logcat.txt | grep -v s_glBind | cut -c1-200 | tail -50
# In the log too, for whoever can read it but not download artifacts.
montage shots/[01]*.png -tile 3x -geometry 640x360+3+3 -quality 60 shots/sheet.jpg && { echo "sheet:begin"; base64 -w 4000 shots/sheet.jpg; echo "sheet:end"; }
echo "audio players started while playing: $playing, torrent: $torrent, http again: $again"
pid=$(adb shell pidof $app | tr -d '\r')
kill $addon
[ "$playing" -gt 0 ] && [ "$torrent" -gt 0 ] || { echo "nothing played"; exit 1; }
[ -n "$pid" ] && ! grep -q "Fatal signal\|panic: " shots/logcat.txt || { echo "the app crashed"; grep -B2 -A30 "Fatal signal\|panic: \|FATAL EXCEPTION" shots/logcat.txt | head -80; exit 1; }
