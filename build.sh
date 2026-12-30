#!/usr/bin/env bash
# 构建 翡(KingfisherPet)桌面宠物为 .app 并启动
set -euo pipefail

ROOT="$(cd "$(dirname "$0")" && pwd)"
cd "$ROOT"

APP_NAME="KingfisherPet"
EXEC="$APP_NAME"
APP="build/${APP_NAME}.app"

# kf-core(Rust 核心)是 Mac 应用的组成部分:先编出静态库,SwiftPM 才链接得上
echo "==> 1/7 kf-core(Rust 核心)"
if [[ "${KF_LOCAL_SIGN:-}" == 1 ]]; then
  export RUSTFLAGS="--remap-path-prefix=${HOME}=/build"
fi
bash tools/core.sh

echo "==> 2/7 swift build (release)"
swift build -c release --product KingfisherPet -Xlinker -dead_strip   # 只编应用(测试壳 kf-tests 另走 swift run)
BIN=".build/release/${EXEC}"
if [[ ! -f "$BIN" ]]; then
  echo "找不到编译产物 $BIN"; exit 1
fi

echo "==> 3/7 组装 .app 包"
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp "$BIN" "$APP/Contents/MacOS/${EXEC}"
strip -S "$APP/Contents/MacOS/${EXEC}"

# 只发布指定资源，不因构建目录残留带回历史主题。
art="Resources/Sprites/fluff"
dst="$APP/Contents/Resources/Sprites/fluff"
mkdir -p "$dst"
cp "$art/"*.png "$art/sprites.json" "$art/colors.json" "$dst/"
for cue in peep_{0..3} miss hatch fly shake eat forage peck splash happy sing; do
  cp "Resources/$cue.wav" "$APP/Contents/Resources/"
done
echo "==> 4/7 生成图标"
cp windows/src-tauri/icons/icon.icns "$APP/Contents/Resources/AppIcon.icns"

echo "==> 5/7 写 Info.plist"
bash tools/write-app-info.sh "$APP"

echo "==> 6/7 签名(v1.6.0:优先 Developer ID 正式签名→退回自签→ad-hoc)"
if [[ "${KF_LOCAL_SIGN:-}" == 1 ]]; then
  codesign -s - --force --deep "$APP"
else
DEV_ID="$(bash tools/signing-identity.sh || true)"
if [ -n "$DEV_ID" ]; then
    # 正式分发签名:hardened runtime(公证硬性要求)+ 安全时间戳(离线可验)
    if codesign -s "$DEV_ID" --force --deep --options runtime --timestamp "$APP"; then
        echo "    Developer ID 签名 ✓"
    else
        echo "    (Developer ID 签名失败,退回自签)"
        codesign -s "KingfisherPet Dev" --force --deep "$APP" >/dev/null 2>&1 || \
            codesign -s - --force --deep "$APP" >/dev/null 2>&1 || echo "    (codesign 跳过)"
    fi
elif codesign -s "KingfisherPet Dev" --force --deep "$APP" >/dev/null 2>&1; then
    echo "    自签 KingfisherPet Dev(本地开发用;正式分发走 CI 公证)"
else
    codesign -s - --force --deep "$APP" >/dev/null 2>&1 || echo "    (codesign 跳过)"
fi

# 可选公证(本地开发默认不做;设置 KF_NOTARIZE=1 且三凭证在环境时走 CI 同款流程)
if [ -n "${KF_NOTARIZE:-}" ] && [ -n "${APPLE_ID:-}" ] && [ -n "${APPLE_PASSWORD:-}" ] && [ -n "${APPLE_TEAM_ID:-}" ]; then
    echo "==> 6.5/7 公证(notarytool)"
    ZIP="$(dirname "$APP")/$(basename "$APP" .app)-notarize.zip"
    ditto -c -k --keepParent "$APP" "$ZIP"
    if xcrun notarytool submit "$ZIP" --apple-id "$APPLE_ID" --password "$APPLE_PASSWORD" \
         --team-id "$APPLE_TEAM_ID" --wait; then
        xcrun stapler staple "$APP" && echo "    公证+staple ✓"
        rm -f "$ZIP"
    else
        echo "    (公证失败,产物仍可用但未公证)"
    fi
fi

fi

if [ -z "${KF_NO_LAUNCH:-}" ]; then
  echo "==> 7/7 启动"
  open "$APP"
fi
echo "完成: $APP"
