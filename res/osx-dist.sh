#!/usr/bin/env bash

MACOS_CODESIGN_IDENTITY="${MACOS_CODESIGN_IDENTITY:-Developer ID Application: Izzbie, LLC (899GNQRPG7)}"
export MACOS_CODESIGN_IDENTITY
echo "$MACOS_CODESIGN_IDENTITY"
cargo install flutter_rust_bridge_codegen --version 1.80.1 --features uuid --locked
cd flutter; flutter pub get; cd -
~/.cargo/bin/flutter_rust_bridge_codegen --rust-input ./src/flutter_ffi.rs --dart-output ./flutter/lib/generated_bridge.dart --c-output ./flutter/macos/Runner/bridge_generated.h
./build.py --flutter
rm izzbiedesk-$VERSION.dmg
# security find-identity -v
create-dmg --icon "IzzbieDesk.app" 200 190 --hide-extension "IzzbieDesk.app" --window-size 800 400 --app-drop-link 600 185 izzbiedesk-$VERSION.dmg ./flutter/build/macos/Build/Products/Release/IzzbieDesk.app
codesign --force --timestamp --sign "$MACOS_CODESIGN_IDENTITY" "izzbiedesk-$VERSION.dmg"
codesign --verify --verbose=4 "izzbiedesk-$VERSION.dmg"
# notarize the izzbiedesk-${{ env.VERSION }}.dmg
rcodesign notary-submit --api-key-path ~/.p12/api-key.json  --staple izzbiedesk-$VERSION.dmg
