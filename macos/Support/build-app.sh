#!/bin/bash
# Собирает EcoFlow Desk.app (Apple Silicon и Intel) и архив для раздачи: build/EcoFlowDesk-macOS.zip.
set -euo pipefail
cd "$(dirname "$0")/.."

VERSION=$(sed -n 's/^version = "\(.*\)"/\1/p' ../Cargo.toml | head -1)
ARCHS=(--arch arm64 --arch x86_64)
swift build -c release "${ARCHS[@]}"
BIN="$(swift build -c release "${ARCHS[@]}" --show-bin-path)/EcoFlowDesk"

APP="build/EcoFlow Desk.app"
rm -rf build
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp "$BIN" "$APP/Contents/MacOS/EcoFlowDesk"
sed "s/__VERSION__/${VERSION:-1.0}/g" Support/Info.plist > "$APP/Contents/Info.plist"

# значок из того же рисунка, что у версии для Windows
ICONSET=build/AppIcon.iconset
mkdir -p "$ICONSET"
for s in 16 32 128 256 512; do
  sips -z $s $s ../icon.png --out "$ICONSET/icon_${s}x${s}.png" >/dev/null
  sips -z $((s * 2)) $((s * 2)) ../icon.png --out "$ICONSET/icon_${s}x${s}@2x.png" >/dev/null
done
iconutil -c icns "$ICONSET" -o "$APP/Contents/Resources/AppIcon.icns"
rm -rf "$ICONSET"

# подпись без сертификата: программа запускается на этом Mac, на другом — через «Открыть» в контекстном меню
codesign --force --sign - --timestamp=none "$APP"
ditto -c -k --keepParent "$APP" build/EcoFlowDesk-macOS.zip
echo "Готово: macos/$APP"
