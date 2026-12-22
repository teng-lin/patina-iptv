"""Shared desktop renderer selection, build evidence and TSX bundle checks."""
import hashlib
import json
import os
from pathlib import Path
import re


SETTINGS_ENTRY = "mixed/App.tsx"
SCREENS_ENTRY = "mixed/Lab.tsx"

SETTINGS_PROFILE = "tsx-root-mixed-ui-v1"
SCREENS_PROFILE = "tsx-root-mixed-screens-v1"

REQUIRED_LIBRARY_RENDERERS = (
    ("renderBackup", "tsx-backup"),
    ("renderGuideInspect", "tsx-guide-inspect"),
    ("renderMissingFavoritesBanner", "tsx-missing-favorites-banner"),
    ("renderGuideRepair", "tsx-guide-repair"),
    ("renderPlaylists", "tsx-playlists"),
    ("renderPlaylistsModal", "tsx-playlists-modal"),
    ("renderWizard", "tsx-wizard"),
)

RECORDINGS_RENDERER = ("renderRecordings", "recording-delete-confirmation")

REQUIRED_SCREENS_ONLY_RENDERERS = (
    ("renderPlayerStatus", "tsx-player-status"),
    RECORDINGS_RENDERER,
    ("renderPlayerInfo", "tsx-player-info-header"),
    ("renderStartupRecovery", "tsx-startup-recovery"),
    ("renderVodBrowse", "tsx-vod-browse-nav"),
    ("renderVodDetail", "tsx-vod-detail"),
    ("renderGuideAssignTitle", "tsx-guide-assign-title"),
    ("renderGuideAssignActions", "tsx-guide-assign-actions"),
    ("renderChannelPickerTitle", "tsx-channel-picker-title"),
    ("renderChannelPickerActions", "tsx-channel-picker-actions"),
)

SHARED_SCREENS_RENDERERS = (
    *REQUIRED_LIBRARY_RENDERERS,
    *REQUIRED_SCREENS_ONLY_RENDERERS,
)

# These bindings are required by desktop distribution, independent of the
# desktop/iOS/Android startup check.
REQUIRED_DESKTOP_ONLY_RENDERERS = (
    ("renderPipControls", "tsx-pip-controls"),
    ("renderSportsPreview", "tsx-sports-preview"),
    ("renderSportsRail", "tsx-sports-rail"),
)
REQUIRED_SCREENS_RENDERERS = (*SHARED_SCREENS_RENDERERS, *REQUIRED_DESKTOP_ONLY_RENDERERS)

SCREENS_REQUIRED_RENDERERS = dict(REQUIRED_SCREENS_RENDERERS)

STALE_LIBRARY_SLOT_PROPS = (
    "guideInspect",
    "missingFavoritesBanner",
    "guideRepair",
    "playlists",
    "playlistsModal",
    "vodBrowse",
    "vodDetail",
)

_NULLISH_VALUE = re.compile(
    r"^(?:undefined|null|void\b|false|!1|0|\"\"|''|``|\(\s*\)\s*=>\s*(?:null|undefined|void\b))(?![\w$])"
)



def _has_quoted_literal(text, literal):
    return any(f"{quote}{literal}{quote}" in text for quote in ('"', "'", "`"))


def _has_identifier(text, name):
    return re.search(rf"(?<![-\w]){re.escape(name)}(?![-\w])", text) is not None


def _is_nullish_expr(expr):
    cleaned = expr.strip()
    while cleaned.startswith("(") and not cleaned.startswith("()"):
        cleaned = cleaned[1:].lstrip()
    return _NULLISH_VALUE.match(cleaned) is not None


def _is_nullish_return_body(body):
    cleaned = body.strip()
    if cleaned in ("", ";"):
        return True
    returned = re.match(r"return(?![\w$])", cleaned)
    return returned is not None and _is_nullish_expr(cleaned[returned.end():])


def _renderer_binding(text, prop) -> bool | None:
    """Verify compiled JSX property binding (`prop: fn`, `get prop(){...}`, or `{prop}`),
    returning None for an absent property and False for a nullish binding."""
    key = rf"""(?:{re.escape(prop)}|"{re.escape(prop)}"|'{re.escape(prop)}')"""
    found_valid = None

    # 1. Key-value property bindings: `prop: expr` / `"prop": expr` / `'prop': expr`
    for match in re.finditer(rf"(?<![\w$]){key}\s*:\s*([^,}}]+)", text):
        if _is_nullish_expr(match.group(1)):
            return False
        found_valid = True

    # 2. Solid/NSH JSX getter bindings: `get prop() { return ... }`
    for match in re.finditer(rf"\bget\s+{key}\s*\(\s*\)\s*\{{([^}}]*)\}}", text):
        if _is_nullish_return_body(match.group(1)):
            return False
        found_valid = True

    # 3. ES6 object shorthand property: `{ renderBackup, ... }` / `{ ..., renderBackup }`
    if not found_valid and re.search(rf"[{{\,]\s*{re.escape(prop)}\s*[\,}}]", text):
        found_valid = True

    return found_valid


def required_screens_renderer_problems(text, *, desktop=False):
    """Check the required Screens bindings and marker literals for every packaged host."""
    problems = []
    renderers = REQUIRED_SCREENS_RENDERERS if desktop else SHARED_SCREENS_RENDERERS
    for prop, marker in renderers:
        if not _renderer_binding(text, prop):
            problems.append(f"Missing screens renderer binding: {prop}")
        elif not _has_quoted_literal(text, marker):
            problems.append(f"Missing screens renderer marker: {marker} ({prop})")
    return problems


def verify_bundle_payload(text, *, screens=False, subject="desktop"):
    """Validate compiled desktop TSX payload against the shared profile and
    required-renderer contract matching crates/iptv-app/desktop_bundle.rs."""
    expected, unexpected = (
        (SCREENS_PROFILE, SETTINGS_PROFILE) if screens else (SETTINGS_PROFILE, SCREENS_PROFILE)
    )
    if not _has_quoted_literal(text, expected) or _has_quoted_literal(text, unexpected):
        raise ValueError(
            f"{subject} UI bundle must contain profile {expected!r} and exclude {unexpected!r}"
        )

    if screens:
        problems = required_screens_renderer_problems(text, desktop=True)
        if problems:
            raise ValueError(problems[0])
        for stale in STALE_LIBRARY_SLOT_PROPS:
            if _renderer_binding(text, stale) is not None:
                raise ValueError(
                    f"{subject} screens bundle contains stale Library slot prop {stale!r}"
                )
    else:
        for prop, marker in REQUIRED_LIBRARY_RENDERERS:
            if _has_identifier(text, prop) or _has_quoted_literal(text, marker):
                raise ValueError(
                    f"{subject} Settings-only bundle must not contain Library renderer {prop!r} ({marker!r})"
                )
        for prop, marker in (*REQUIRED_SCREENS_ONLY_RENDERERS, *REQUIRED_DESKTOP_ONLY_RENDERERS):
            if _has_identifier(text, prop) or _has_quoted_literal(text, marker):
                raise ValueError(
                    f"{subject} Settings-only bundle must not contain screens renderer {prop!r} ({marker!r})"
                )


def verify_bundle_file(path, *, screens=False, subject="desktop"):
    verify_bundle_payload(path.read_text(encoding="utf-8"), screens=screens, subject=subject)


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


RELEASE_MODES = ("rust", "mixed-screens")


def read_json(path):
    if path.is_symlink() or not path.is_file():
        raise ValueError(f"Missing regular JSON file: {path}")
    try:
        result = json.loads(path.read_text(encoding="utf-8"))
    except (OSError, ValueError) as exc:
        raise ValueError(f"Cannot read {path}") from exc
    if not isinstance(result, dict):
        raise ValueError(f"Expected a JSON object in {path}")
    return result


def validate_release_mode(platform, mode, env=None):
    if mode not in RELEASE_MODES:
        raise ValueError(f"PATINA_{platform.upper()}_RENDERER must be one of {RELEASE_MODES}, got {mode!r}")
    env = os.environ if env is None else env
    # build.rs reads both desktop flags regardless of the compilation target.
    for variable in ("PATINA_COMPILED_UI", "PATINA_LINUX_RELEASE_HOST", "PATINA_MACOS_RELEASE_HOST",
                     "PATINA_ANDROID_MIXED_UI"):
        if variable in env:
            raise ValueError(f"Unset {variable}; only the {platform} package builder selects its release host")
    version = env.get("VERSION")
    manifest = Path(__file__).resolve().parents[1] / "crates/iptv-app/nsh.json"
    if version is not None and version != read_json(manifest).get("version"):
        raise ValueError("VERSION must match the stamped NSH manifest")
    return mode


def candidate_evidence(evidence, name, *, subject):
    manifest = read_json(evidence / "artifact.json")
    verify_metadata(manifest, name, screens=True)
    if set(manifest["features"]) != {"mixed-ui", "mixed-screens"}:
        raise ValueError(f"{subject} release candidate must have exactly the production screens features")
    bundle = evidence / "bundle.js"
    if bundle.is_symlink() or not bundle.is_file():
        raise ValueError(f"Missing regular {subject} candidate bundle")
    if sha256_file(bundle) != manifest.get("bundle_sha256"):
        raise ValueError(f"{subject} candidate bundle differs from build evidence")
    return manifest, bundle
