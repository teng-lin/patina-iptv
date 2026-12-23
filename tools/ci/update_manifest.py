"""The signed release manifest, `update.json`, and its minisign signature.

The manifest describes one release: every supported viewer download with its
length and SHA-256, the Android version code, and a short plain-text summary
for devices that cannot open the release page. `update.json.minisig` signs it
with a key used for nothing else; its trusted comment names the purpose and
the version, so a signature cannot be moved to another release or file.

The public keys are in tools/ci/update-manifest-keys.txt, which the app also
compiles in. While that file holds no key, no manifest is published and the
app keeps its GitHub release check, so nothing changes before key setup.

Standard library only. Ed25519 follows RFC 8032 section 6. It is not constant
time, which is acceptable for a short-lived release runner with no observer.
"""
import base64
import datetime
import hashlib
import json
from pathlib import Path
import re

import changelog_sections
import update_packages

ROOT = Path(__file__).resolve().parents[2]
KEYS = ROOT / "tools/ci/update-manifest-keys.txt"
MANIFEST = "update.json"
SIGNATURE = MANIFEST + ".minisig"
PURPOSE = "patina-update-manifest"
SCHEMA = 1
SUMMARY_LIMIT = 600
MAX_MANIFEST = 64 * 1024
VERSION = re.compile(r"(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)(?:-alpha\.[1-9][0-9]*|-beta\.([1-9][0-9]*))?")


def trusted_comment(version):
    return f"{PURPOSE} v{SCHEMA} {version}"


# --- Ed25519 (RFC 8032, section 6) ------------------------------------------

_P = 2**255 - 19
_L = 2**252 + 27742317777372353535851937790883648493
_D = -121665 * pow(121666, _P - 2, _P) % _P
_I = pow(2, (_P - 1) // 4, _P)


def _inverse(x):
    return pow(x, _P - 2, _P)


def _add(a, b):
    x1, y1, z1, t1 = a
    x2, y2, z2, t2 = b
    a_ = (y1 - x1) * (y2 - x2) % _P
    b_ = (y1 + x1) * (y2 + x2) % _P
    c = t1 * 2 * _D * t2 % _P
    d = z1 * 2 * z2 % _P
    e, f, g, h = b_ - a_, d - c, d + c, b_ + a_
    return (e * f % _P, g * h % _P, f * g % _P, e * h % _P)


def _multiply(scalar, point):
    result = (0, 1, 1, 0)
    while scalar:
        if scalar & 1:
            result = _add(result, point)
        point = _add(point, point)
        scalar >>= 1
    return result


def _equal(a, b):
    return ((a[0] * b[2] - b[0] * a[2]) % _P == 0) and ((a[1] * b[2] - b[1] * a[2]) % _P == 0)


def _recover_x(y, sign):
    if y >= _P:
        return None
    x2 = (y * y - 1) * _inverse(_D * y * y + 1)
    if x2 == 0:
        return None if sign else 0
    x = pow(x2, (_P + 3) // 8, _P)
    if (x * x - x2) % _P:
        x = x * _I % _P
    if (x * x - x2) % _P:
        return None
    if (x & 1) != sign:
        x = _P - x
    return x


_GY = 4 * _inverse(5) % _P
_G = (_recover_x(_GY, 0), _GY, 1, _recover_x(_GY, 0) * _GY % _P)


def _compress(point):
    z = _inverse(point[2])
    x, y = point[0] * z % _P, point[1] * z % _P
    return int.to_bytes(y | ((x & 1) << 255), 32, "little")


def _decompress(data):
    if len(data) != 32:
        return None
    y = int.from_bytes(data, "little")
    sign = y >> 255
    y &= (1 << 255) - 1
    x = _recover_x(y, sign)
    return None if x is None else (x, y, 1, x * y % _P)


def _sha512_int(*parts):
    return int.from_bytes(hashlib.sha512(b"".join(parts)).digest(), "little")


def _expand(seed):
    digest = hashlib.sha512(seed).digest()
    scalar = int.from_bytes(digest[:32], "little")
    scalar &= (1 << 254) - 8
    scalar |= 1 << 254
    return scalar, digest[32:]


def ed25519_public(seed):
    return _compress(_multiply(_expand(seed)[0], _G))


def ed25519_sign(seed, message):
    scalar, prefix = _expand(seed)
    public = _compress(_multiply(scalar, _G))
    r = _sha512_int(prefix, message) % _L
    big_r = _compress(_multiply(r, _G))
    s = (r + _sha512_int(big_r, public, message) * scalar) % _L
    return big_r + int.to_bytes(s, 32, "little")


def ed25519_verify(public, message, signature):
    if len(public) != 32 or len(signature) != 64:
        return False
    a = _decompress(public)
    r = _decompress(signature[:32])
    s = int.from_bytes(signature[32:], "little")
    if a is None or r is None or s >= _L:
        return False
    h = _sha512_int(signature[:32], public, message) % _L
    return _equal(_multiply(s, _G), _add(r, _multiply(h, a)))


# --- minisign formats ---------------------------------------------------------

class SignatureError(ValueError):
    pass


def _b64(text, length, what):
    try:
        data = base64.b64decode(text.strip(), validate=True)
    except ValueError as error:
        raise SignatureError(f"{what} is not base64") from error
    if len(data) != length:
        raise SignatureError(f"{what} has the wrong length")
    return data


def public_key_line(key_id, public):
    return base64.b64encode(b"Ed" + key_id + public).decode()


def parse_public_key(line):
    data = _b64(line, 42, "public key")
    if data[:2] != b"Ed":
        raise SignatureError("public key is not an Ed25519 minisign key")
    return data[2:10], data[10:]


def read_keys(path=KEYS):
    """The listed public keys as (key id, public key), current first. Lines
    starting with `#` and blank lines are ignored."""
    keys = []
    for line in Path(path).read_text().splitlines():
        line = line.strip()
        if line and not line.startswith("#"):
            keys.append(parse_public_key(line))
    if len(keys) > 2 or len({key_id for key_id, _ in keys}) != len(keys):
        raise SignatureError(f"{path} lists at most two distinct keys: the current one and its successor")
    return keys


def secret_key_text(key_id, seed):
    """An unencrypted minisign secret key, the format `minisign -G -W` writes."""
    # minisign 0.12 leaves the checksum of an unencrypted key zeroed.
    data = b"Ed" + b"\0\0" + b"B2" + bytes(32) + bytes(16) + key_id + seed + ed25519_public(seed) + bytes(32)
    return "untrusted comment: minisign encrypted secret key\n" + base64.b64encode(data).decode() + "\n"


def parse_secret_key(text):
    """(key id, seed) from an unencrypted minisign secret key file's contents."""
    lines = [line for line in text.strip().splitlines() if line.strip()]
    if not lines:
        raise SignatureError("the secret key is empty")
    if lines[0].startswith("untrusted comment:"):
        lines = lines[1:]
    if len(lines) != 1:
        raise SignatureError("the secret key must be one minisign key")
    data = _b64(lines[0], 158, "secret key")
    if data[:2] != b"Ed" or data[4:6] != b"B2":
        raise SignatureError("the secret key is not an Ed25519 minisign key")
    if data[2:4] != b"\0\0":
        raise SignatureError("the secret key is password-protected: export it with `minisign -C -s KEY` "
                             "and an empty password")
    key_id, secret, checksum = data[54:62], data[62:126], data[126:158]
    # minisign 0.12 zeroes the checksum of an unencrypted key; the public
    # half below is what proves the key is intact.
    if checksum != bytes(32) and hashlib.blake2b(b"Ed" + key_id + secret, digest_size=32).digest() != checksum:
        raise SignatureError("the secret key checksum does not match")
    seed = secret[:32]
    if ed25519_public(seed) != secret[32:]:
        raise SignatureError("the secret key's public half does not match")
    return key_id, seed


def sign(manifest_bytes, key_id, seed, comment):
    if "\n" in comment or "\r" in comment:
        raise SignatureError("a trusted comment is one line")
    digest = hashlib.blake2b(manifest_bytes, digest_size=64).digest()
    signature = ed25519_sign(seed, digest)
    global_signature = ed25519_sign(seed, signature + comment.encode())
    return ("untrusted comment: Patina update manifest signature\n"
            + base64.b64encode(b"ED" + key_id + signature).decode() + "\n"
            + f"trusted comment: {comment}\n"
            + base64.b64encode(global_signature).decode() + "\n")


def verify(manifest_bytes, signature_text, keys):
    """The trusted comment of a valid prehashed signature by one of `keys`."""
    lines = signature_text.splitlines()
    if (len(lines) != 4 or not lines[0].startswith("untrusted comment:")
            or not lines[2].startswith("trusted comment: ")):
        raise SignatureError("not a minisign signature")
    data = _b64(lines[1], 74, "signature")
    if data[:2] != b"ED":
        raise SignatureError("only prehashed (ED) minisign signatures are accepted")
    matching = [public for key_id, public in keys if key_id == data[2:10]]
    if not matching:
        raise SignatureError("signed by a key that is not listed")
    digest = hashlib.blake2b(manifest_bytes, digest_size=64).digest()
    if not ed25519_verify(matching[0], digest, data[10:]):
        raise SignatureError("the signature does not match the manifest")
    comment = lines[2][len("trusted comment: "):]
    if not ed25519_verify(matching[0], data[10:] + comment.encode(), _b64(lines[3], 64, "global signature")):
        raise SignatureError("the trusted comment is not signed")
    return comment


def check_signed(manifest_bytes, signature_text, keys):
    """The manifest, once its signature and exact trusted comment verify."""
    comment = verify(manifest_bytes, signature_text, keys)
    manifest = validate(json.loads(manifest_bytes))
    if comment != trusted_comment(manifest["version"]):
        raise SignatureError(f"trusted comment {comment!r} does not name this manifest")
    return manifest


# --- The release record ------------------------------------------------------

def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def packages(directory, repository, tag, signed):
    """Every supported viewer download in `directory`. `signed(platform)` says
    whether the macOS or Windows package is platform-signed."""
    version = tag.removeprefix("v")
    base = f"https://github.com/{repository}/releases"
    found = []
    for platform, kind, suffix, architectures, minimum in update_packages.formats():
        asset = Path(directory) / f"Patina-{version}-{suffix}"
        if not asset.is_file():
            continue
        entry = {
            "platform": platform, "format": kind, "architectures": architectures,
            "minimum": minimum, "url": f"{base}/download/{tag}/{asset.name}",
            "length": asset.stat().st_size, "sha256": digest(asset),
        }
        if platform == "android":
            entry.update(versionCode=android_version_code(version), signing="apk")
        elif platform in ("macos", "windows"):
            entry["signing"] = "signed" if signed(platform) else "preview"
        found.append(entry)
    if not found:
        raise ValueError(f"{tag} contains no supported Android or desktop downloads")
    return found


def android_version_code(version):
    import importlib.util
    spec = importlib.util.spec_from_file_location("release_version", Path(__file__).with_name("version.py"))
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module.android_version_code(version)


def summary(changelog, version, required=False):
    """The plain text of CHANGELOG.md's exact section for `version`, at most
    SUMMARY_LIMIT characters. Markdown links keep their text only; HTML
    comments (the release-notes citations and skip records) are dropped.
    A beta needs its own section too: `## [Unreleased]` is never used. With
    `required`, a missing section or one without entries is an error, and
    two sections for one version always are."""
    parsed = changelog_sections.Changelog(changelog)
    section = parsed.section(version)
    if required and not parsed.has_entries(section):
        raise ValueError(f"CHANGELOG.md has no [{version}] section with entries")
    text = parsed.visible(section, code=False) if section else ""
    text = "\n".join(line.rstrip() for line in text.splitlines()).strip()
    text = re.sub(r"!?\[([^\]]*)\]\([^)]*\)", r"\1", text)
    text = re.sub(r"^#{3,6}\s*", "", text, flags=re.M)
    text = re.sub(r"^(\s*)[-*]\s+", r"\1• ", text, flags=re.M)
    text = text.replace("**", "").replace("`", "")
    text = re.sub(r"\n{3,}", "\n\n", text)
    if len(text) > SUMMARY_LIMIT:
        cut = text[:SUMMARY_LIMIT - 1]
        cut = cut[:cut.rfind(" ")] if " " in cut[SUMMARY_LIMIT // 2:] else cut
        text = cut.rstrip() + "…"
    return text


def manifest(directory, repository, tag, commit, signed, released, summary_text):
    version = tag.removeprefix("v")
    if tag != f"v{version}" or not VERSION.fullmatch(version):
        raise ValueError("expected a vMAJOR.MINOR.PATCH release tag")
    android_version_code(version)
    base = f"https://github.com/{repository}/releases"
    return validate({
        "schema": SCHEMA, "purpose": PURPOSE, "source": "github-release", "version": version, "tag": tag,
        "commit": commit, "released": released, "notes": f"{base}/tag/{tag}", "summary": summary_text,
        "packages": packages(directory, repository, tag, signed),
    }, repository)


def encode(value):
    data = (json.dumps(value, indent=2, sort_keys=True, ensure_ascii=False) + "\n").encode()
    if len(data) > MAX_MANIFEST:
        raise ValueError(f"update.json is {len(data)} bytes; the app reads at most {MAX_MANIFEST}")
    return data


PACKAGE_SUFFIXES = {(platform, kind): suffix for platform, kind, suffix, _, _ in update_packages.formats()}


def validate(value, repository=None):
    """Refuse anything the app would refuse, so a bad manifest fails in CI."""
    if not isinstance(value, dict):
        raise ValueError("a manifest is a JSON object")
    if (type(value.get("schema")) is not int or value["schema"] != SCHEMA or value.get("purpose") != PURPOSE
            or value.get("source") != "github-release"):
        raise ValueError("unsupported manifest")
    version = value.get("version")
    if not isinstance(version, str) or not VERSION.fullmatch(version):
        raise ValueError(f"invalid numeric release version {version!r}")
    android_version_code(version)
    if value.get("tag") != f"v{version}" or not re.fullmatch("[0-9a-f]{40}", str(value.get("commit"))):
        raise ValueError("inconsistent release identity")
    released = value.get("released")
    try:
        if not isinstance(released, str) or datetime.date.fromisoformat(released).isoformat() != released:
            raise ValueError
    except ValueError:
        raise ValueError("released must be a YYYY-MM-DD date") from None
    text = value.get("summary")
    if not isinstance(text, str) or len(text) > SUMMARY_LIMIT:
        raise ValueError(f"summary must be text of at most {SUMMARY_LIMIT} characters")
    match = re.fullmatch(r"https://github\.com/([^/]+/[^/]+)/releases/tag/v" + re.escape(version), str(value.get("notes")))
    if match is None or (repository is not None and match[1] != repository):
        raise ValueError("release notes belong to a different release")
    base = f"https://github.com/{match[1]}/releases"
    if not isinstance(value.get("packages"), list) or not value["packages"]:
        raise ValueError("a manifest lists at least one package")
    seen = set()
    for package in value["packages"]:
        key = (package.get("platform"), package.get("format"))
        suffix = PACKAGE_SUFFIXES.get(key)
        if (suffix is None or package.get("url") != f"{base}/download/v{version}/Patina-{version}-{suffix}"
                or type(package.get("length")) is not int or not 0 < package["length"] <= 2_147_483_648
                or not re.fullmatch("[0-9a-f]{64}", str(package.get("sha256")))):
            raise ValueError(f"invalid release asset for {key}")
        architectures, minimum = package.get("architectures"), package.get("minimum")
        if (not isinstance(architectures, list) or not architectures
                or not all(isinstance(arch, str) and arch for arch in architectures)
                or len(set(architectures)) != len(architectures)
                or not isinstance(minimum, dict) or not minimum):
            raise ValueError(f"missing or invalid compatibility metadata for {key}")
        if key[0] == "android":
            if (type(minimum.get("androidApi")) is not int or minimum["androidApi"] < 1
                    or package.get("signing") != "apk" or type(package.get("versionCode")) is not int
                    or package["versionCode"] != android_version_code(version)):
                raise ValueError("invalid Android release metadata")
        else:
            required = {key[0]}
            if key[0] == "linux":
                required = {"glibc"} if key[1] == "appimage" else {"glibc", "gtk"}
            if (not required.issubset(minimum)
                    or not all(isinstance(floor, str) and re.fullmatch(r"[0-9]+(?:\.[0-9]+)*", floor)
                               for floor in minimum.values())):
                raise ValueError(f"invalid desktop requirements for {key}")
            if key[0] in ("macos", "windows") and package.get("signing") not in ("signed", "preview"):
                raise ValueError(f"missing desktop signing state for {key}")
        if key in seen:
            raise ValueError(f"duplicate package {key}")
        seen.add(key)
    return value
