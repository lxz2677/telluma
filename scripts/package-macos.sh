#!/usr/bin/env bash
# Package Telluma into a macOS Apple Silicon (arm64) `.app` bundle, `.dmg` installer,
# and `.zip` auto-update archive.
#
# Default mode uses free local ad-hoc signing (`codesign --sign -`).
# To produce a notarized public release later with an Apple Developer ID account:
#   SIGN_IDENTITY="Developer ID Application: Your Name (TEAMID)" \
#   NOTARY_PROFILE="telluma-notary" \
#   ./scripts/package-macos.sh
#
# Optional release manifest signing (generates `dist/latest.json` and `dist/SHA256SUMS.txt`):
#   SIGNING_PRIVATE_KEY="<base64-ed25519-private-key>" \
#   ./scripts/package-macos.sh

set -euo pipefail

ROOT_DIR="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT_DIR"

APP_NAME="Telluma"
BUNDLE_ID="${BUNDLE_ID:-com.telluma.app}"
SIGN_IDENTITY="${SIGN_IDENTITY:--}"
NOTARY_PROFILE="${NOTARY_PROFILE:-}"
SIGNING_PRIVATE_KEY="${SIGNING_PRIVATE_KEY:-}"

VERSION="$(awk -F'"' '/^version[[:space:]]*=/{print $2; exit}' Cargo.toml)"
if [[ -z "$VERSION" ]]; then
    echo "error: failed to read version from Cargo.toml" >&2
    exit 1
fi

ARCH="$(uname -m)"
if [[ "$ARCH" != "arm64" ]]; then
    echo "warning: running on $ARCH; targeting host architecture ($ARCH)" >&2
fi

case "$ARCH" in
    arm64)  PLATFORM_KEY="macos-aarch64" ;;
    x86_64) PLATFORM_KEY="macos-x86_64" ;;
    *)      PLATFORM_KEY="macos-${ARCH}" ;;
esac

DIST_DIR="$ROOT_DIR/dist"
APP_BUNDLE="$DIST_DIR/${APP_NAME}.app"
DMG_NAME="${APP_NAME}-${VERSION}-${ARCH}.dmg"
DMG_PATH="$DIST_DIR/$DMG_NAME"
ZIP_NAME="${APP_NAME}-${VERSION}-${ARCH}.zip"
ZIP_PATH="$DIST_DIR/$ZIP_NAME"
WORK_DIR="$(mktemp -d "${TMPDIR:-/tmp}/telluma-pkg.XXXXXX")"
trap 'rm -rf "$WORK_DIR"' EXIT

echo "==> [1/6] Building release binary (${APP_NAME} v${VERSION}, ${ARCH})..."
cargo build --release --bin "$APP_NAME"

echo "==> [2/6] Generating multi-resolution AppIcon.icns..."
ICON_PNG="$WORK_DIR/AppIcon-1024.png"
ICONSET_DIR="$WORK_DIR/AppIcon.iconset"
ICNS_PATH="$WORK_DIR/AppIcon.icns"
mkdir -p "$ICONSET_DIR"

cargo run --release --example export_icon -- "$ICON_PNG"

for sz in 16 32 128 256 512; do
    sips -z "$sz" "$sz" "$ICON_PNG" --out "$ICONSET_DIR/icon_${sz}x${sz}.png" >/dev/null
    sz2=$((sz * 2))
    sips -z "$sz2" "$sz2" "$ICON_PNG" --out "$ICONSET_DIR/icon_${sz}x${sz}@2x.png" >/dev/null
done
iconutil -c icns "$ICONSET_DIR" -o "$ICNS_PATH"

echo "==> [3/6] Assembling ${APP_BUNDLE}..."
rm -rf "$APP_BUNDLE"
mkdir -p "$APP_BUNDLE/Contents/MacOS" "$APP_BUNDLE/Contents/Resources" "$DIST_DIR"

cp "$ROOT_DIR/target/release/$APP_NAME" "$APP_BUNDLE/Contents/MacOS/$APP_NAME"
chmod +x "$APP_BUNDLE/Contents/MacOS/$APP_NAME"
cp "$ICNS_PATH" "$APP_BUNDLE/Contents/Resources/AppIcon.icns"

# Bundle the complete modular Skill directory (SKILL.md + references/styles/*).
rm -rf "$APP_BUNDLE/Contents/Resources/skills"
mkdir -p "$APP_BUNDLE/Contents/Resources/skills"
cp -R "$ROOT_DIR/skills/telluma" "$APP_BUNDLE/Contents/Resources/skills/telluma"
find "$APP_BUNDLE/Contents/Resources/skills" -name ".DS_Store" -delete

printf 'APPL????' > "$APP_BUNDLE/Contents/PkgInfo"

sed \
    -e "s|__VERSION__|${VERSION}|g" \
    -e "s|__BUNDLE_ID__|${BUNDLE_ID}|g" \
    "$ROOT_DIR/packaging/macos/Info.plist.template" \
    > "$APP_BUNDLE/Contents/Info.plist"

# Validate generated plist syntax.
plutil -lint "$APP_BUNDLE/Contents/Info.plist" >/dev/null

echo "==> [4/6] Signing ${APP_NAME}.app (identity: ${SIGN_IDENTITY})..."
if [[ "$SIGN_IDENTITY" == "-" ]]; then
    codesign --force --deep --sign - "$APP_BUNDLE"
else
    codesign --force --deep --options runtime --timestamp --sign "$SIGN_IDENTITY" "$APP_BUNDLE"
fi
codesign --verify --deep --strict "$APP_BUNDLE"

echo "==> [5/6] Creating ${ZIP_NAME} (auto-update bundle) and ${DMG_NAME} (installer)..."
rm -f "$ZIP_PATH"
ditto -c -k --keepParent "$APP_BUNDLE" "$ZIP_PATH"

DMG_STAGING="$WORK_DIR/dmg-root"
mkdir -p "$DMG_STAGING"
ditto "$APP_BUNDLE" "$DMG_STAGING/${APP_NAME}.app"
ln -s /Applications "$DMG_STAGING/Applications"

rm -f "$DMG_PATH"
hdiutil create \
    -volname "${APP_NAME} ${VERSION}" \
    -srcfolder "$DMG_STAGING" \
    -ov \
    -format UDZO \
    "$DMG_PATH" >/dev/null

if [[ "$SIGN_IDENTITY" != "-" ]]; then
    codesign --force --timestamp --sign "$SIGN_IDENTITY" "$DMG_PATH"
fi

if [[ -n "$NOTARY_PROFILE" ]]; then
    echo "==> Submitting ${DMG_NAME} for Apple notarization (profile: ${NOTARY_PROFILE})..."
    xcrun notarytool submit "$DMG_PATH" --keychain-profile "$NOTARY_PROFILE" --wait
    xcrun stapler staple "$DMG_PATH"
fi

echo "==> [6/6] Computing checksums..."
(
    cd "$DIST_DIR"
    shasum -a 256 "$DMG_NAME" "$ZIP_NAME" > SHA256SUMS.txt
)

if [[ -n "$SIGNING_PRIVATE_KEY" ]]; then
    echo "==> Signing update archive & generating dist/latest.json (${PLATFORM_KEY})..."
    TELLUMA_SIGNING_PRIVATE_KEY="$SIGNING_PRIVATE_KEY" \
        cargo run --release --example release_sign -- build-manifest \
            --version "$VERSION" \
            --platform "$PLATFORM_KEY" \
            --archive "$ZIP_PATH" \
            --installer "$DMG_PATH" \
            --changelog "$ROOT_DIR/CHANGELOG.md" \
            --output "$DIST_DIR/latest.json"
fi

APP_SIZE="$(du -sh "$APP_BUNDLE" | awk '{print $1}')"
DMG_SIZE="$(du -sh "$DMG_PATH" | awk '{print $1}')"
ZIP_SIZE="$(du -sh "$ZIP_PATH" | awk '{print $1}')"

echo ""
echo "Done!"
echo "  App bundle : $APP_BUNDLE ($APP_SIZE)"
echo "  Update zip : $ZIP_PATH ($ZIP_SIZE)"
echo "  DMG image  : $DMG_PATH ($DMG_SIZE)"
echo "  Checksums  : $DIST_DIR/SHA256SUMS.txt"
if [[ -n "$SIGNING_PRIVATE_KEY" ]]; then
    echo "  Manifest   : $DIST_DIR/latest.json"
fi
if [[ "$SIGN_IDENTITY" == "-" ]]; then
    echo ""
    echo "Note (ad-hoc signed): works directly on your Mac. If a recipient sees a Gatekeeper"
    echo "warning after downloading from the web, they can either open System Settings ->"
    echo "Privacy & Security -> Open Anyway, or run:"
    echo "  xattr -cr /Applications/${APP_NAME}.app"
fi
