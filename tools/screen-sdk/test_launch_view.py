"""Synthetic tests: the "app" is a tiny script that records what it was given."""
import hashlib
import json
import os
from pathlib import Path
import signal
import subprocess
import sys
import tempfile
import unittest

LAUNCHER = Path(__file__).with_name("launch_view.py")
GOOD = b"const api = 3;\nfunction render() { return null; }\nexport { api, render };\n"
GOOD4 = b"const api = 4;\nconst screens = { movies: (f) => null };\nexport { api, screens };\n"
GOOD5 = b"const api = 5;\nconst views = { movies: (f) => null };\nexport { api, views };\n"
FAKE = '''import json, os, stat, sys
from pathlib import Path
out = Path(sys.argv[1])
env = {k: v for k, v in os.environ.items() if k.startswith("PATINA_")}
path = env.get("PATINA_LOCAL_VIEW") or env.get("PATINA_TEST_SPORTS_PLUGIN")
seen = {"env": env, "args": sys.argv[2:], "path": path}
if os.environ.get("PATINA_PROVIDER_ORIGIN"):
    seen["proxy"] = [os.environ.get(k) for k in ("HTTP_PROXY", "all_proxy", "GIO_USE_PROXY_RESOLVER", "GIO_USE_VFS")]
if path:
    if os.environ.get("FAKE_EDIT"):
        Path(os.environ["FAKE_EDIT"]).write_text("changed after launch")
    seen["js"] = Path(path).read_text()
    seen["modes"] = [stat.S_IMODE(os.stat(p).st_mode) for p in (path, os.path.dirname(path))]
out.write_text(json.dumps(seen))
if os.environ.get("FAKE_WAIT"):
    import time
    print("ready", flush=True)
    time.sleep(30)
sys.exit(int(os.environ.get("FAKE_EXIT", "0")))
'''
STALE = {"PATINA_TRUST_LOCAL_VIEW": "1", "PATINA_LOCAL_VIEW": "/stale/Plugin.js",
         "PATINA_TEST_SPORTS_PLUGIN": "/stale/test.js", "PATINA_SPORTS_GEOMETRY": "list",
         "PATINA_SPORTS_SPOTLIGHT": "0", "PATINA_SPORTS_HUB": "1",
         "PATINA_VIEW_CHOICE_FILE": "/stale/choice", "PATINA_VIEW_CATALOG_FILE": "/stale/catalog"}
LAB = {"PATINA_LAB_SLOTS": "1", "PATINA_MIXED_BUNDLE": "/synthetic/ui.js"}


class LauncherTest(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.staging = self.root / "tmp"
        self.staging.mkdir()
        self.fake, self.out = self.root / "fake.py", self.root / "seen.json"
        self.fake.write_text(FAKE)
        self.package = self.root / "package"
        self.package.mkdir()
        self.write()

    def write(self, js=GOOD, **changes):
        self.digest = hashlib.sha256(js).hexdigest()
        (self.package / "Plugin.js").write_bytes(js)
        manifest = {"api": 3, "id": "demo.view", "sha256": self.digest, **changes}
        (self.package / "manifest.json").write_text(json.dumps(manifest))

    def environment(self, extra):
        base = {k: v for k, v in os.environ.items() if not k.startswith(("PATINA_", "FAKE_"))}
        return {**base, "TMPDIR": str(self.staging), **extra}

    def argv(self, *own, args=()):
        return [sys.executable, str(LAUNCHER), *own, "--", sys.executable, str(self.fake), str(self.out), *args]

    def launch(self, *own, args=(), **extra):
        self.out.unlink(missing_ok=True)
        self.result = subprocess.run(self.argv(*own, args=args), env=self.environment(extra),
                                     capture_output=True, text=True, timeout=20)
        self.assertEqual(list(self.staging.iterdir()), [], "staged copy left behind")
        return json.loads(self.out.read_text()) if self.out.exists() else None

    def trusted(self, *own, digest=None, package=None, **extra):
        return self.launch("--package", str(package or self.package), "--expect-sha256",
                           digest or self.digest, "--trust-local", *own, **extra)

    def assertRefused(self, seen, reason):
        self.assertIsNone(seen, "the app was launched")
        self.assertEqual(self.result.returncode, 125, self.result.stderr)
        self.assertIn(reason, self.result.stderr)

    @unittest.skipUnless(sys.platform == "linux", "desktop lab")
    def test_lan_permissions_are_explicit(self):
        origin = "https://10.0.0.5:8443"
        seen = self.trusted("--allow-lan-origin", origin, PATINA_PROVIDER_ORIGIN=origin)
        self.assertEqual(seen["env"]["PATINA_PROVIDER_LAN"], origin)
        self.assertNotIn("PATINA_PROVIDER_LAN", self.trusted(PATINA_PROVIDER_LAN=origin)["env"])
        for invalid in ("https://library.invalid", "http://10.0.0.5", "https://169.254.169.254",
                        "https://127.0.0.1", "https://192.168.1.1:443"):
            self.assertRefused(self.trusted("--allow-lan-origin", invalid, PATINA_PROVIDER_ORIGIN=invalid), "LAN")
        self.assertRefused(self.trusted("--allow-lan-origin", origin, PATINA_PROVIDER_ORIGIN=origin+"1"), "LAN")

    @unittest.skipUnless(sys.platform == "linux", "private desktop staging")
    def test_credentials_are_private_and_bound_to_the_approved_package(self):
        origin = "https://library.invalid"
        grant = {"origin": origin, "sha256": self.digest, "id": "demo.view",
                 "header": "Authorization", "value": "Bearer fixture"}
        path = self.root / "secret"
        args = ("--credential-file", str(path))
        for change in ({"origin": "https://other.invalid"}, {"id": "other"}, {"sha256": "0" * 64},
                       {"header": "Host"}, {"value": "a\r\nb"}, {"extra": ""}):
            path.write_text(json.dumps(grant | change))
            path.chmod(0o600)
            self.assertRefused(self.trusted(*args, PATINA_PROVIDER_ORIGIN=origin), "credential")
        path.write_text(json.dumps(grant))
        path.chmod(0o644)
        self.assertRefused(self.trusted(*args, PATINA_PROVIDER_ORIGIN=origin), "credential")
        path.chmod(0o600)
        link = self.root / "link"
        link.symlink_to(path)
        self.assertRefused(self.trusted(args[0], str(link), PATINA_PROVIDER_ORIGIN=origin), "credential")
        seen = self.trusted(*args, PATINA_PROVIDER_ORIGIN=origin)
        self.assertEqual(seen["env"]["PATINA_PROVIDER_AUTH"], "1")
        self.assertNotIn("Bearer fixture", str(seen) + self.result.stderr)
        self.assertNotIn("PATINA_PROVIDER_AUTH", self.trusted(PATINA_PROVIDER_AUTH="1")["env"])

    def test_trusted_view_replaces_every_inherited_override(self):
        seen = self.trusted(**STALE)
        self.assertEqual(seen["env"], {"PATINA_TRUST_LOCAL_VIEW": "1", "PATINA_LOCAL_VIEW": seen["path"]})
        self.assertEqual(seen["js"].encode(), GOOD)
        self.assertEqual(seen["modes"], [0o400, 0o700])
        self.assertEqual(Path(seen["path"]).name, "Plugin.js")
        self.assertFalse(Path(seen["path"]).is_relative_to(self.package))

    @unittest.skipUnless(sys.platform == "linux", "desktop provider lab")
    def test_local_relay_cannot_inherit_proxy_destinations(self):
        seen = self.trusted(PATINA_PROVIDER_ORIGIN="https://media.invalid",
                            HTTP_PROXY="http://proxy.invalid", all_proxy="http://proxy.invalid")
        self.assertEqual(seen["proxy"], [None, None, "dummy", "local"])
        self.assertEqual(Path(seen["path"]).parent.parent, Path("/dev/shm"))
        self.assertFalse(Path(seen["path"]).parent.exists())

    def test_app_reads_the_snapshot_after_the_package_changes(self):
        source = self.package / "Plugin.js"
        self.assertEqual(self.trusted(FAKE_EDIT=str(source))["js"].encode(), GOOD)
        self.assertEqual(source.read_text(), "changed after launch")
        self.assertRefused(self.trusted(), "does not match its manifest")

    def test_builtin_rollback_ignores_a_broken_package_and_overrides(self):
        self.trusted()
        (self.package / "Plugin.js").write_text("broken")
        self.assertRefused(self.trusted(), "does not match its manifest")
        self.assertEqual(self.launch("--builtin", **STALE)["env"], {})
        self.assertEqual(self.result.returncode, 0)

    def test_headless_uses_only_the_test_variable(self):
        seen = self.trusted("--headless", **STALE, **LAB)
        self.assertEqual(seen["env"], {**LAB, "PATINA_TEST_SPORTS_PLUGIN": seen["path"]})
        self.assertEqual(self.launch("--builtin", "--headless", **STALE, **LAB)["env"], LAB)
        for missing in LAB:
            kept = {key: value for key, value in LAB.items() if key != missing}
            self.assertRefused(self.trusted("--headless", **kept), "--headless needs")

    def test_no_trust_or_no_approval_refuses(self):
        package = ("--package", str(self.package))
        self.assertRefused(self.launch(*package, "--expect-sha256", self.digest), "--trust-local")
        self.assertRefused(self.launch(*package, "--trust-local"), "--expect-sha256")
        inherited = self.launch(*package, "--expect-sha256", self.digest, PATINA_TRUST_LOCAL_VIEW="1")
        self.assertRefused(inherited, "--trust-local")
        self.assertRefused(self.launch("--builtin", "--trust-local"), "--builtin takes")

    def test_tampering(self):
        approved = self.digest
        (self.package / "Plugin.js").write_bytes(GOOD + b"//")
        self.assertRefused(self.trusted(), "does not match its manifest")
        self.write(GOOD + b"//")  # The attacker also fixes the manifest.
        self.assertRefused(self.trusted(digest=approved), "not the approved build")
        self.assertRefused(self.trusted(digest="abc"), "64 lowercase hex")

    def test_wrong_api_in_manifest(self):
        for api in (1, 2, 7, 3.0, 4.0, 5.0, True, "3", None):
            with self.subTest(api=api):
                self.write(api=api)
                self.assertRefused(self.trusted(), "needs api 3, 4, 5 or 6")

    def test_exports(self):
        for js in (b"export const api = 3; export function render() {}",
                   b"var a=3;function b(){let a=0;return a}export{a as api,b as render};"):
            with self.subTest(js=js):
                self.write(js)
                self.assertIsNotNone(self.trusted(), self.result.stderr)
        for js in (GOOD.replace(b"3", b"2"), GOOD.replace(b"3", b"3.5"), GOOD.replace(b"3", b"version()"),
                   b"const api = 3; export { api };", b"export const render = 1;", b"", b"\xff" + GOOD):
            with self.subTest(js=js):
                self.write(js)
                self.assertRefused(self.trusted(), "Plugin.js")

    def test_api_4_launches_like_api_3(self):
        self.write(GOOD4, api=4)
        seen = self.trusted()
        self.assertEqual(seen["js"].encode(), GOOD4)
        self.assertEqual(self.trusted("--headless", **LAB)["js"].encode(), GOOD4)
        self.assertRefused(self.trusted(digest=hashlib.sha256(GOOD).hexdigest()), "not the approved build")
        self.assertRefused(self.launch("--package", str(self.package), "--expect-sha256", self.digest), "--trust-local")
        self.assertEqual(self.launch("--builtin", **STALE)["env"], {})

    def test_api_5_launches_like_api_3_and_4(self):
        self.write(GOOD5, api=5)
        seen = self.trusted()
        self.assertEqual(seen["js"].encode(), GOOD5)
        self.assertEqual(self.trusted("--headless", **LAB)["js"].encode(), GOOD5)
        self.assertRefused(self.trusted(digest=hashlib.sha256(GOOD4).hexdigest()), "not the approved build")
        self.assertRefused(self.launch("--package", str(self.package), "--expect-sha256", self.digest), "--trust-local")
        self.assertEqual(self.launch("--builtin", **STALE)["env"], {})

    def test_manifest_and_code_must_agree(self):
        for api, js, reason in ((4, GOOD, "export api and screens"), (3, GOOD4, "export api and render"),
                                (5, GOOD, "export api and views"), (5, GOOD4, "export api and views"),
                                (4, GOOD5, "export api and screens"), (3, GOOD5, "export api and render"),
                                (5, GOOD5.replace(b"5", b"4"), "literal api = 5"),
                                (4, GOOD4.replace(b"4", b"3"), "literal api = 4"),
                                (3, GOOD.replace(b"3", b"4"), "literal api = 3")):
            with self.subTest(api=api, js=js):
                self.write(js, api=api)
                self.assertRefused(self.trusted(), reason)

    def test_api_4_screens_shapes(self):
        for js in (b"export const api = 4; export const screens = {};",
                   b"var a=4,$=Object.freeze({guide:b});export{a as api,$ as screens};"):
            with self.subTest(js=js):
                self.write(js, api=4)
                self.assertIsNotNone(self.trusted(), self.result.stderr)
        for value in (b"1", b"[]", b"() => {}", b"null"):
            with self.subTest(value=value):
                self.write(GOOD4.replace(b"{ movies: (f) => null }", value), api=4)
                self.assertRefused(self.trusted(), "screens as an object")

    def test_api_6_destinations_need_a_single_literal_registry(self):
        module = b"export const api = 6; export const destinations = { songs: {} };"
        self.write(module, api=6)
        self.assertEqual(self.trusted("--headless", **LAB)["js"].encode(), module)
        self.assertEqual(self.pack(module).returncode, 0)
        for bad in (module.replace(b"{ songs: {} }", b"[]"), module + GOOD5, module.replace(b"6", b"5")):
            with self.subTest(bad=bad):
                self.assertEqual(self.pack(bad, out="invalid").returncode, 125)

    def test_api_5_views_shapes(self):
        for js in (b"export const api = 5; export const views = {};",
                   b"var a=5,$=Object.freeze({movies:b,shows:c,guide:d,recordings:e});export{a as api,$ as views};"):
            with self.subTest(js=js):
                self.write(js, api=5)
                self.assertIsNotNone(self.trusted(), self.result.stderr)
        for value in (b"1", b"[]", b"() => {}", b"null"):
            with self.subTest(value=value):
                self.write(GOOD5.replace(b"{ movies: (f) => null }", value), api=5)
                self.assertRefused(self.trusted(), "views as an object")

    def pack(self, js=GOOD4, *own, name="Plugin.js", view="demo.view", out="new"):
        folder = self.root / "out"
        folder.mkdir(exist_ok=True)
        (folder / name).write_bytes(js)
        self.made = self.root / out
        self.result = subprocess.run([sys.executable, str(LAUNCHER), "--pack", str(folder / name), "--id", view,
                                      "--out", str(self.made), *own], capture_output=True, text=True, timeout=20)
        return self.result

    def test_pack_then_launch(self):
        for api, js in ((3, GOOD), (4, GOOD4), (5, GOOD5)):
            with self.subTest(api=api):
                self.assertEqual(self.pack(js, out=f"new{api}").returncode, 0, self.result.stderr)
                digest = self.result.stdout.strip()
                self.assertEqual(digest, hashlib.sha256(js).hexdigest())
                self.assertEqual({p.name for p in self.made.iterdir()}, {"Plugin.js", "manifest.json"})
                self.assertEqual(json.loads((self.made / "manifest.json").read_text()),
                                 {"api": api, "id": "demo.view", "sha256": digest})
                self.assertEqual(self.trusted(package=self.made, digest=digest)["js"].encode(), js)

    def test_pack_never_touches_an_existing_path(self):
        before = {p.name: p.read_bytes() for p in self.package.iterdir()}
        self.assertEqual(self.pack(out="package").returncode, 125)
        self.assertIn("already exists", self.result.stderr)
        self.assertEqual({p.name: p.read_bytes() for p in self.package.iterdir()}, before)
        (self.root / "dangling").symlink_to(self.root / "nowhere")
        self.assertEqual(self.pack(out="dangling").returncode, 125)
        self.assertFalse((self.root / "nowhere").exists())
        self.assertEqual(self.pack(out="missing/new").returncode, 125)

    def test_pack_refuses_unusable_input_and_creates_nothing(self):
        cases = ((b"const api = 0;\nexport { api };", "placeholder"),
                 (GOOD + GOOD4, "not multiple"),
                 (GOOD4 + GOOD5, "not multiple"),
                 (GOOD + GOOD5, "not multiple"),
                 (GOOD5.replace(b"5", b"4"), "literal api = 5"),
                 (GOOD4.replace(b"4", b"3"), "literal api = 4"),
                 (GOOD.replace(b"3", b"2"), "literal api = 3"),
                 (b'import { x } from "./shared.js";\n' + GOOD4, "./shared.js"),
                 (b'import"./a.js";' + GOOD5, "./a.js"),
                 (GOOD5 + b'__nsh_import("Other.js", []);', "split point"),
                 (b"\xff" + GOOD4, "UTF-8"), (b"", "placeholder"),
                 (GOOD4 + b" " * (5 * 1024 * 1024), "larger than"))
        for js, reason in cases:
            with self.subTest(reason=reason):
                self.assertEqual(self.pack(js).returncode, 125)
                self.assertIn(reason, self.result.stderr)
                self.assertEqual(self.result.stdout, "")
                self.assertFalse(self.made.exists())
        for changes, reason in (({"name": "Plugin.tsx"}, "nsh build --split"), ({"view": "Bad Id"}, "id is not valid")):
            self.assertEqual(self.pack(**changes).returncode, 125)
            self.assertIn(reason, self.result.stderr)
            self.assertFalse(self.made.exists())

    def test_pack_accepts_nsh_imports_and_quoted_text(self):
        js = (b'import { text } from "nsh:rt";\nimport{View}from"nsh";\n' + GOOD4
              + b"const label = \"Music from './home'\";\n")
        self.assertEqual(self.pack(js).returncode, 0, self.result.stderr)

    def test_pack_options_do_not_mix_with_launching(self):
        for own in (("--trust-local",), ("--headless",), ("--expect-sha256", "a" * 64), ("--", "true"), ("--",)):
            with self.subTest(own=own):
                self.assertEqual(self.pack(GOOD4, *own).returncode, 2)
                self.assertFalse(self.made.exists())
        self.assertIsNone(self.launch("--builtin", "--out", "x"))
        self.assertEqual(self.result.returncode, 2)

    def test_invalid_manifest(self):
        for name in ("", "../x", "a/b", "a..b", "Upper", ".hidden", "a\n", "a" * 65, 7, None):
            with self.subTest(id=name):
                self.write(id=name)
                self.assertRefused(self.trusted(), "id is not valid")
        self.write(extra=1)
        self.assertRefused(self.trusted(), "exactly api, id and sha256")
        for text in ("[]", "{", '{"api":2,"api":3,"id":"a","sha256":"b"}', "[" * 60000, " " * 65537):
            with self.subTest(text=text[:40]):
                (self.package / "manifest.json").write_text(text)
                self.assertRefused(self.trusted(), "manifest.json")

    def test_links_and_special_files(self):
        link = self.root / "link"
        link.symlink_to(self.package)
        for package in (link, f"{link}/"):
            self.assertRefused(self.trusted(package=package), "links are not allowed")
        for name in ("Plugin.js", "manifest.json"):
            with self.subTest(name=name):
                path, moved = self.package / name, self.root / name
                path.rename(moved)
                path.symlink_to(moved)
                self.assertRefused(self.trusted(), "links are not allowed")
                path.unlink()
                os.mkfifo(path)
                self.assertRefused(self.trusted(), "not a regular file")
                path.unlink()
                moved.rename(path)
        (self.package / "extra.js").symlink_to(self.fake)
        self.assertRefused(self.trusted(), "exactly manifest.json and Plugin.js")

    def test_size_limit(self):
        limit = 5 * 1024 * 1024
        self.write(GOOD + b" " * (limit - len(GOOD)))
        self.assertIsNotNone(self.trusted(), self.result.stderr)
        self.write(GOOD + b" " * (limit + 1 - len(GOOD)))
        self.assertRefused(self.trusted(), "larger than")

    def test_command_is_passed_without_a_shell(self):
        args = ("$(touch pwned)", "a b", "--builtin", "--", "*")
        self.assertEqual(self.launch("--builtin", args=args)["args"], list(args))
        self.launch("--builtin", FAKE_EXIT="7")
        self.assertEqual(self.result.returncode, 7)
        missing = subprocess.run([sys.executable, str(LAUNCHER), "--builtin", "--", str(self.root / "none")],
                                 capture_output=True, timeout=20)
        self.assertEqual(missing.returncode, 125)

    def test_stop_reaches_the_app_and_removes_the_snapshot(self):
        argv = self.argv("--package", str(self.package), "--expect-sha256", self.digest, "--trust-local")
        with subprocess.Popen(argv, env=self.environment({"FAKE_WAIT": "1"}), text=True,
                              stdout=subprocess.PIPE, stderr=subprocess.DEVNULL) as process:
            self.assertEqual(process.stdout.readline(), "ready\n")
            self.assertEqual(len(list(self.staging.iterdir())), 1)
            process.send_signal(signal.SIGTERM)
            self.assertEqual(process.wait(timeout=20), 128 + signal.SIGTERM)
        self.assertEqual(list(self.staging.iterdir()), [])


if __name__ == "__main__":
    unittest.main()
