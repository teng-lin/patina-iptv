#!/usr/bin/env python3
"""Check layer boundaries for every Patina dependency declared to Cargo."""

import json
from pathlib import Path
import re
import subprocess
import unittest

ROOT = Path(__file__).resolve().parents[2]
MANIFESTS = ("Cargo.toml", "fuzz/Cargo.toml")
LAYERS = {
    "iptv-core": "domain",
    "iptv-epg": "domain",
    "iptv-guide": "domain",
    "iptv-import": "domain",
    "iptv-library": "domain",
    "iptv-providers": "domain",
    "iptv-search": "domain",
    "iptv-settings": "domain",
    "iptv-cast": "adapters",
    "iptv-net": "adapters",
    "iptv-player-mpv": "adapters",
    "iptv-sqlcipher-init": "adapters",
    "iptv-store-sqlite": "adapters",
    "iptv-sync": "adapters",
    "iptv-tunnel": "adapters",
    "iptv-web": "adapters",
    "iptv-runtime": "application",
    "iptv-nav": "presentation",
    "iptv-presentation": "presentation",
    "iptv-app": "view",
    "nsh-tv": "view",
    "iptv-import-fuzz": "fuzz",
    "iptv-test-headless": "test",
}
ALLOWED = {
    "domain": {"domain"},
    "adapters": {"domain", "adapters"},
    "application": {"domain", "adapters"},
    "presentation": {"domain"},
    "view": {"domain", "adapters", "application", "presentation", "view"},
    "host": {"view", "domain", "adapters"},
    "fuzz": {"domain", "adapters"},
    "test": {"application"},
}
# The native player draws through NSH. The views and entry points reach NSH
# directly to assemble a platform host, and nsh-tv decodes its input.
NSH_USERS = {
    "iptv-player-mpv",
    "iptv-app",
    "nsh-tv",
    "iptv-test-headless",
}


def metadata(manifest):
    return json.loads(
        subprocess.check_output(
            ["cargo", "metadata", "--no-deps", "--locked", "--format-version", "1",
             "--manifest-path", ROOT / manifest],
            cwd=ROOT,
        )
    )


def headless_ledger_gate(package, dependency):
    """The one reach of the harness down into the domain layer: iptv-import's
    ledger of off-engine work in flight (`work_ledger`), for the audit report.
    It is optional, enabled only by `boundary-audit` (the test-support switch
    of the harness), with no extra features. That only `work_ledger` is used is
    checked on the harness's source by `test_headless_uses_only_the_work_ledger`.
    """
    activation = "dep:iptv-import"
    features = package["features"]

    def reaches(effect):
        # A weak `iptv-import?/x` adds `x` whenever something else activates it.
        return effect in {activation, "iptv-import"} or effect.startswith(("iptv-import/", "iptv-import?/"))

    return (
        dependency["kind"] is None
        and dependency["optional"]
        and not dependency.get("target")
        and not dependency.get("features")
        and activation in features.get("boundary-audit", ())
        # Only boundary-audit's own `dep:iptv-import` is exempt, not the rest of its list.
        and all(
            not reaches(effect)
            for feature, effects in features.items()
            for effect in effects
            if (feature, effect) != ("boundary-audit", activation)
        )
    )


def allowed(package, dependency):
    user, name = package["name"], dependency["name"]
    if name == "iptv-presentation":
        return user == "iptv-app"
    if user == "iptv-test-headless" and name == "iptv-import":
        return headless_ledger_gate(package, dependency)
    if name == "iptv-test-headless":
        return user == "iptv-app" and dependency.get("kind") == "dev"
    if name in LAYERS:
        return LAYERS[name] in ALLOWED[LAYERS[user]]
    if name.startswith("nsh-"):
        return user in NSH_USERS
    return not name.startswith("iptv-")


class LayerBoundaries(unittest.TestCase):
    def test_manifest_dependencies(self):
        packages = {}
        for manifest in MANIFESTS:
            workspace = metadata(manifest)
            members = set(workspace["workspace_members"])
            packages.update(
                (package["name"], package)
                for package in workspace["packages"]
                if package["id"] in members
            )
        self.assertEqual(set(packages), set(LAYERS))
        for user, package in packages.items():
            for dependency in package["dependencies"]:
                name = dependency["name"]
                kind = dependency["kind"] or "normal"
                target = dependency["target"] or "all targets"
                with self.subTest(user=user, name=name, kind=kind, target=target):
                    self.assertTrue(allowed(package, dependency),
                                    f"{user} cannot depend on {name} ({kind}, {target})")

    def test_headless_reaches_iptv_import_only_for_the_ledger_under_boundary_audit(self):
        package = {"name": "iptv-test-headless",
                   "features": {"boundary-audit": ["iptv-runtime/test-support", "dep:iptv-import"]}}
        dependency = {"name": "iptv-import", "rename": None, "optional": True,
                      "kind": None, "features": [], "target": None}
        self.assertTrue(allowed(package, dependency))
        for change in ({"optional": False}, {"kind": "dev"}, {"kind": "build"},
                       {"features": ["work-ledger"]}, {"target": "cfg(unix)"}):
            self.assertFalse(allowed(package, {**dependency, **change}), change)
        # Switched on by another feature, or not by boundary-audit at all.
        for other in ("dep:iptv-import", "iptv-import", "iptv-import/work-ledger", "iptv-import?/work-ledger"):
            self.assertFalse(allowed({**package, "features": {**package["features"], "other": [other]}},
                                     dependency), other)
        # boundary-audit itself forwards a feature (strong or weak) to the ledger dependency.
        for forwarded in ("iptv-import/work-ledger", "iptv-import?/work-ledger"):
            audit = [*package["features"]["boundary-audit"], forwarded]
            self.assertFalse(allowed({**package, "features": {"boundary-audit": audit}}, dependency),
                             forwarded)
        self.assertFalse(allowed({**package, "features": {"boundary-audit": []}}, dependency))

    _RUST_SKIP = re.compile(
        r"/\*.*?\*/"
        r"|//[^\n]*"
        r"|b?'(?:\\.|[^'\\\n])'"
        r'|r(#*)"[\s\S]*?"\1'
        r'|"(?:\\.|[^"\\])*"',
        re.DOTALL,
    )

    @classmethod
    def _forbidden_headless_iptv_import_refs(cls, text: str) -> list[str]:
        code_only = cls._RUST_SKIP.sub(" ", text)
        bad: list[str] = []
        for line in code_only.splitlines():
            for match in re.finditer(r"\biptv_import\b", line):
                tail = line[match.end():]
                if not re.match(r"::work_ledger(?![A-Za-z0-9_])", tail):
                    bad.append(line.strip())
        return bad

    def test_headless_uses_only_the_work_ledger(self):
        for source in sorted((ROOT / "crates/iptv-test-headless/src").rglob("*.rs")):
            bad = self._forbidden_headless_iptv_import_refs(source.read_text())
            self.assertEqual(
                bad,
                [],
                f"{source.name}: the harness may name only iptv_import::work_ledger",
            )
        # Positive and negative controls against the scanner itself.
        for allowed_src in (
            "use iptv_import::work_ledger;\n",
            "fn f<'a>(_x: &'a str) { use iptv_import::work_ledger; }\n",
        ):
            self.assertEqual(
                self._forbidden_headless_iptv_import_refs(allowed_src),
                [],
                f"scanner must allow {allowed_src!r}",
            )
        for forbidden in (
            "use iptv_import::work_ledger; use iptv_import::parser;\n",
            "use iptv_import::work_ledger_extra;\n",
            "/* iptv_import::work_ledger */ use iptv_import::parser;\n",
            'let url = "https://example.invalid/a"; use iptv_import::parser;\n',
            'let q = \'"\';\nuse iptv_import::parser;\nlet s = "x";\n',
            "fn f<'a>(_x: &'a str) { use iptv_import::parser; }\n",
        ):
            self.assertNotEqual(
                self._forbidden_headless_iptv_import_refs(forbidden),
                [],
                f"scanner must reject {forbidden!r}",
            )

    def test_iptv_web_is_adapters_only_and_cannot_depend_on_presentation(self):
        for dep_name in ("iptv-nav", "iptv-presentation"):
            dependency = {"name": dep_name, "rename": None, "optional": True, "kind": None}
            package = {"name": "iptv-web", "features": {"bridge": [f"dep:{dep_name}"]}}
            self.assertFalse(allowed(package, dependency), dep_name)
        for dep_name in ("iptv-core", "iptv-epg", "iptv-guide", "iptv-import", "iptv-providers", "iptv-search"):
            self.assertTrue(
                allowed({"name": "iptv-web"}, {"name": dep_name, "rename": None, "optional": False, "kind": None}),
                dep_name,
            )
        # Lower/application and view layers can depend on iptv-web without a default-features workaround.
        web_dep = {"name": "iptv-web", "rename": None, "uses_default_features": True, "features": []}
        for user in ("iptv-runtime", "iptv-app"):
            self.assertTrue(allowed({"name": user, "features": {}}, web_dep), user)

    def test_only_app_can_depend_on_presentation(self):
        dependency = {"name": "iptv-presentation", "rename": None, "optional": True, "kind": None}
        for user in set(LAYERS) - {"iptv-app"}:
            self.assertFalse(allowed({"name": user}, dependency), user)
        self.assertTrue(allowed({"name": "iptv-app"}, dependency))

    def test_renamed_target_dependency_cannot_cross_layers(self):
        runtime = {"name": "iptv-runtime"}
        dependency = {"name": "iptv-nav", "rename": "remote_keys",
                      "optional": True, "kind": "dev", "target": "cfg(windows)"}
        self.assertFalse(allowed(runtime, dependency))

    def test_test_headless_is_dev_only_for_app_and_never_depends_on_app(self):
        dev_dep = {"name": "iptv-test-headless", "rename": None, "optional": False, "kind": "dev"}
        normal_dep = {**dev_dep, "kind": None}
        self.assertTrue(allowed({"name": "iptv-app"}, dev_dep))
        self.assertFalse(allowed({"name": "iptv-app"}, normal_dep))
        self.assertFalse(allowed({"name": "iptv-runtime"}, dev_dep))
        app_dep = {"name": "iptv-app", "rename": None, "optional": False, "kind": None}
        self.assertFalse(allowed({"name": "iptv-test-headless"}, app_dep))


if __name__ == "__main__":
    unittest.main()
