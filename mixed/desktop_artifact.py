"""Shared checks for opt-in desktop builder manifests."""
import hashlib
import json


SETTINGS_ENTRY = "mixed/App.tsx"
SCREENS_ENTRY = "mixed/Lab.tsx"


def verify_metadata(manifest, binary_name, *, screens=False):
    if (
        not isinstance(manifest, dict)
        or manifest.get("profile") != "release"
        or manifest.get("debug_assertions") is not False
        or manifest.get("opt_level") not in ("1", "2", "3", "s", "z")
        or manifest.get("binary") != binary_name
    ):
        raise ValueError("Expected matching optimized release artifact metadata")
    features = manifest.get("features")
    if (
        not isinstance(features, list)
        or not all(isinstance(feature, str) for feature in features)
        or "mixed-ui" not in features
        or "test-support" in features
        or "mixed-pilot" in features
        or ("mixed-screens" in features) != screens
    ):
        mode = "mixed-screens" if screens else "Settings-only mixed-ui"
        raise ValueError(f"Expected {mode} release artifact")

    expected_entry = SCREENS_ENTRY if screens else SETTINGS_ENTRY
    # Older Settings-only builder manifests predate the entry field. Screens
    # builds must always identify the distinct entry explicitly.
    legacy_entry = None if screens else SETTINGS_ENTRY
    if manifest.get("entry", legacy_entry) != expected_entry:
        raise ValueError(f"Expected release artifact entry {expected_entry!r}")


def sha256_file(path):
    # The system Python on macOS can predate hashlib.file_digest (3.11).
    digest = hashlib.sha256()
    with path.open("rb") as source:
        for block in iter(lambda: source.read(1024 * 1024), b""):
            digest.update(block)
    return digest.hexdigest()


def verify_release_inputs(binary, staged_binary, staged_bundle, *, screens=False):
    manifest_path = binary.parent / "artifact.json"
    try:
        manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
    except (OSError, ValueError) as error:
        raise ValueError(f"Cannot read release evidence: {manifest_path}") from error
    verify_metadata(manifest, binary.name, screens=screens)
    if sha256_file(staged_binary) != manifest.get("binary_sha256"):
        raise ValueError("Release artifact binary SHA-256 does not match builder evidence")
    if sha256_file(staged_bundle) != manifest.get("bundle_sha256"):
        raise ValueError("Release artifact bundle SHA-256 does not match builder evidence")
