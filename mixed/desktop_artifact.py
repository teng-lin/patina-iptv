"""Shared checks for the opt-in Settings desktop builder manifest."""
import hashlib
import json


def verify_metadata(manifest, binary_name):
    if (
        not isinstance(manifest, dict)
        or manifest.get("profile") != "release"
        or manifest.get("debug_assertions") is not False
        or manifest.get("opt_level") not in ("1", "2", "3", "s", "z")
        or manifest.get("binary") != binary_name
    ):
        raise ValueError("Expected matching optimized release artifact metadata")
    features = manifest.get("features")
    if (not isinstance(features, list) or not all(isinstance(f, str) for f in features)
            or "mixed-ui" not in features or "test-support" in features or "mixed-pilot" in features):
        raise ValueError("Expected Settings-only mixed-ui release artifact")


def sha256_file(path):
    # The system Python on macOS can predate hashlib.file_digest (3.11).
    digest = hashlib.sha256()
    with path.open("rb") as source:
        for block in iter(lambda: source.read(1024 * 1024), b""):
            digest.update(block)
    return digest.hexdigest()


def verify_release_inputs(binary, staged_binary, staged_bundle):
    manifest_path = binary.parent / "artifact.json"
    try:
        manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
    except (OSError, ValueError) as error:
        raise ValueError(f"Cannot read release evidence: {manifest_path}") from error
    verify_metadata(manifest, binary.name)
    if sha256_file(staged_binary) != manifest.get("binary_sha256"):
        raise ValueError("Release artifact binary SHA-256 does not match builder evidence")
    if sha256_file(staged_bundle) != manifest.get("bundle_sha256"):
        raise ValueError("Release artifact bundle SHA-256 does not match builder evidence")
