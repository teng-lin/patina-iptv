"""Generate only the disposable Android debug overlay. NSH verifies signed packages."""
import json
from pathlib import Path
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
from ui_updater import validate


def stage(source: Path, app: Path, output: Path, identity: str):
    config = validate(source, identity)
    # NSH checks app.json against the updater id. Keep Android's applicationId
    # and the shared sync-host stage independent of this engine identity.
    manifest = json.loads(app.read_bytes())
    manifest["id"] = identity
    directory = output / "nsh"
    (directory / "assets").mkdir(parents=True, exist_ok=True)
    (directory / "app.json").write_text(json.dumps(manifest), encoding="utf-8")
    (directory / "assets/nsh-updater.json").write_text(json.dumps(config), encoding="utf-8")


if __name__ == "__main__":
    from ui_contract import app_id

    source, app, output = map(Path, sys.argv[1:])
    stage(source, app, output, app_id("android"))
