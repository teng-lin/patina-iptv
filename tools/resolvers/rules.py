"""Offline, declarative resolver hints. Only the host can authorize a tune.

Pass an explicit file path. Installation requires an existing private directory
and never replaces a file. Invalid documents raise ValueError, I/O raises OSError.
"""

from contextlib import contextmanager
import json
import os
from pathlib import Path
import re
import stat


_MAX_BYTES = 64 * 1024
_IDENTITY = ("kind", "scope", "group", "channel")
_FIELDS = {*_IDENTITY, "target"}
_URL = re.compile(r"://|(?:^|\s)(?://|www\.|(?:https?|file|data|javascript|mailto|rtsp):)", re.I)

# TeamKeyNamespace and FixtureTeamNamespace in iptv-core/src/sports/leagues.rs.
# Validate syntax here. The host must still resolve the exact directory entry.
FIXTURES = {
    "mlb": "baseball:mlb",
    "ncaaf": "football:college-football",
    "nhl": "hockey:nhl",
    "premier-league": "soccer:premier-league",
}


def _team(scope: str, target: str) -> bool:
    if scope in ("nba", "nfl"):
        return bool(re.fullmatch(scope + r":[a-z0-9]+(?:-[a-z0-9]+)*", target))
    if scope in FIXTURES:
        prefix = f"fixture:espn:{FIXTURES[scope]}:"
        return target.startswith(prefix) and bool(re.fullmatch("[0-9]+", target[len(prefix):]))
    return False


def _encode(data: dict) -> bytes:
    return json.dumps(data, ensure_ascii=False, separators=(",", ":")).encode("utf-8")


def validate(data: object) -> dict:
    """Check the complete v1 document without normalizing or dropping expired rows."""
    if type(data) is not dict or data.keys() != {"version", "rules"}:
        raise ValueError("expected version and rules")
    if type(data["version"]) is not int or data["version"] != 1:
        raise ValueError("expected resolver version 1")
    rows = data["rules"]
    if type(rows) is not list or not 1 <= len(rows) <= 128:
        raise ValueError("expected 1 to 128 rules")
    seen = set()
    for row in rows:
        if type(row) is not dict or row.keys() - {"expires"} != _FIELDS:
            raise ValueError("missing or unexpected rule field")
        for field in _FIELDS:
            value = row[field]
            if (type(value) is not str or not value or value != value.strip()
                    or len(value.encode("utf-8")) > 128
                    or re.search(r"[\x00-\x1f\x7f-\x9f]", value) or _URL.search(value)):
                raise ValueError(f"invalid {field}")
        if row["kind"] == "sport":
            if not _team(row["scope"], row["target"]):
                raise ValueError("expected canonical team key for league")
        elif row["kind"] not in ("news", "movie"):
            raise ValueError("unknown resolver kind")
        if "expires" in row:
            expiry = row["expires"]
            if type(expiry) is not int or not 0 < expiry < 2**63:
                raise ValueError("expected positive Unix seconds")
        identity = tuple(row[field] for field in _IDENTITY)
        if identity in seen:
            raise ValueError("duplicate resolver rule")
        seen.add(identity)
    if len(_encode(data)) > _MAX_BYTES:
        raise ValueError("resolver exceeds 64 KiB")
    return data


def active(data: dict, now: int) -> list[dict]:
    """Return hints still valid at the supplied Unix second."""
    return [row for row in validate(data)["rules"]
            if "expires" not in row or now < row["expires"]]


def _unique(pairs: list) -> dict:
    obj = dict(pairs)
    if len(obj) != len(pairs):
        raise ValueError("duplicate JSON field")
    return obj


@contextmanager
def _parent(path: Path, *, private=False):
    # Pin each component before resolving the next, including during publication.
    flags = os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW
    fd = os.open(path.anchor or ".", flags)
    try:
        for part in path.parent.parts[bool(path.anchor):]:
            child = os.open(part, flags, dir_fd=fd)
            os.close(fd)
            fd = child
        if private:
            info = os.fstat(fd)
            if info.st_uid != os.geteuid() or info.st_mode & 0o077:
                raise ValueError("expected a private profile directory owned by this user")
        yield fd
    finally:
        os.close(fd)


def _regular(parent: int, name: str):
    info = os.stat(name, dir_fd=parent, follow_symlinks=False)
    if not stat.S_ISREG(info.st_mode) or info.st_nlink != 1:
        raise ValueError("expected a regular file with a single link")


def load(path: Path, *, installed=False) -> dict:
    """Read bounded UTF-8 JSON from a source or installed file."""
    with _parent(path, private=installed) as parent:
        _regular(parent, path.name)
        flags = os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK
        with os.fdopen(os.open(path.name, flags, dir_fd=parent), "rb") as source:
            info = os.fstat(source.fileno())
            if not stat.S_ISREG(info.st_mode) or info.st_nlink != 1:
                raise ValueError("unsafe resolver file")
            raw = source.read(_MAX_BYTES + 1)
    if len(raw) > _MAX_BYTES:
        raise ValueError("resolver exceeds 64 KiB")
    try:
        return validate(json.loads(raw.decode("utf-8"), object_pairs_hook=_unique))
    except RecursionError as exc:
        raise ValueError("excessive JSON nesting") from exc


def install(path: Path, data: dict) -> None:
    """Create a private resolvers.json, failing if already present.

    Write under the final name, without a temporary link. A killed install
    leaves either the whole package or a prefix that neither Patina nor load()
    accepts. remove() clears both.
    """
    if path.name != "resolvers.json":
        raise ValueError("expected resolvers.json")
    raw = _encode(validate(data))
    with _parent(path, private=True) as parent:
        flags = os.O_WRONLY | os.O_CREAT | os.O_EXCL | os.O_NOFOLLOW
        fd = os.open(path.name, flags, 0o600, dir_fd=parent)
        try:
            with os.fdopen(fd, "wb") as output:
                output.write(raw)
                output.flush()
                os.fsync(output.fileno())
        except BaseException:
            os.unlink(path.name, dir_fd=parent)
            raise


def remove(path: Path) -> None:
    """Disable the installed hints without following links."""
    if path.name != "resolvers.json":
        raise ValueError("expected resolvers.json")
    with _parent(path, private=True) as parent:
        _regular(parent, path.name)
        os.unlink(path.name, dir_fd=parent)
