#!/usr/bin/env bash
# Run only after signing credentials and the temporary keychain are removed.
set -euo pipefail
cd "$(dirname "$0")/../.."
: "${VERSION:?}"
for name in MACOS_CERTIFICATE MACOS_CERTIFICATE_PASSWORD APPLE_APP_PASSWORD; do
  if [ -n "${!name:-}" ]; then
    echo "Do not launch package code with signing credentials" >&2
    exit 1
  fi
done
dmg="$PWD/dist/Patina-$VERSION-macos-arm64.dmg"
mount=$(mktemp -d "${RUNNER_TEMP:-$PWD/target}/patina-smoke.XXXXXX")
trap 'rmdir "$mount"' EXIT
python3 tools/ci/verify-macos-dmg.py --attach "$mount" "$dmg"
trap 'python3 tools/ci/verify-macos-dmg.py --detach "$dmg" && rmdir "$mount" || exit 1' EXIT
app="$mount/Patina.app"
codesign --verify --deep --strict "$app"
python3 tools/ci/check-notices.py "$app" mpv-runtime/components.json
python3 - "$app" <<'PY'
from pathlib import Path
import plistlib
import subprocess
import sys
app = Path(sys.argv[1])
info = plistlib.loads((app / "Contents/Info.plist").read_bytes())
subprocess.run(["python3", "tools/ci/smoke-desktop.py", str(app / "Contents/MacOS" / info["CFBundleExecutable"])], check=True)
PY
