#!/usr/bin/env bash
set -euo pipefail

SRC_APP="${1:-/Applications/AdvantageScope.app}"
DST_APP="${2:-$HOME/Downloads/AdvantageScope-ModTest.app}"
REPO_ROOT="$(cd "$(dirname "$0")/.." && pwd)"

if [[ ! -d "$SRC_APP" ]]; then
  echo "Source app not found: $SRC_APP"
  exit 1
fi

echo "==> Copying $SRC_APP -> $DST_APP"
rm -rf "$DST_APP"
cp -R "$SRC_APP" "$DST_APP"

echo "==> Disabling Electron ASAR fuses"
npx --yes @electron/fuses write --app "$DST_APP" \
  OnlyLoadAppFromAsar=off \
  EnableEmbeddedAsarIntegrityValidation=off

RES_DIR="$DST_APP/Contents/Resources"

echo "==> Renaming app.asar -> _app.asar"
mv "$RES_DIR/app.asar" "$RES_DIR/_app.asar"
if [[ -d "$RES_DIR/app.asar.unpacked" ]]; then
  mv "$RES_DIR/app.asar.unpacked" "$RES_DIR/_app.asar.unpacked"
fi

echo "==> Installing modloader shim"
mkdir -p "$RES_DIR/app"
cp -R "$REPO_ROOT/loader/." "$RES_DIR/app/"

echo "==> Re-signing app bundle (ad-hoc)"
codesign --force --deep --sign - "$DST_APP"

echo "Done! Launch with:"
echo "  $DST_APP/Contents/MacOS/AdvantageScope"
