#!/bin/sh
# Builds ios/StremflixEngine.xcframework for iPhones and Apple Silicon simulators. Needs a Mac with Xcode.
set -eu
cd "$(dirname "$0")/.."
# C dependencies (SQLite, AWS-LC) read it too, so every object file targets the same iOS.
export IPHONEOS_DEPLOYMENT_TARGET=16.0
set --
for t in aarch64-apple-ios aarch64-apple-ios-sim; do
  cargo build -p stremflix-ios --release --locked --target "$t"
  set -- "$@" -library "target/$t/release/libstremflix_ios.a" -headers ios/engine/include
done
rm -rf ios/StremflixEngine.xcframework
xcodebuild -create-xcframework "$@" -output ios/StremflixEngine.xcframework
