#!/usr/bin/env python3
"""Tests module_digest.py on generated modules; Integration builds them with the pinned nsh."""
import json
import os
import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
TOOL = HERE / "module_digest.py"
NSH_CLI = shutil.which(os.environ.get("NSH_CLI") or
                      (str(Path(os.environ["NSH_RUNTIME"]) / "release/nsh") if os.environ.get("NSH_RUNTIME") else "nsh"))
MANIFEST = {"name": "sample-sdk", "version": "0.1.0", "exports": {"sample-sdk": "index.ts"}}
SOURCES = {
    "nsh.json": json.dumps(MANIFEST),
    "index.ts": 'export { hello } from "./lib/hello";\nexport type { T } from "./types";\n',
    "lib/hello.ts": 'import { signal } from "nsh";\nconst s = signal(1);\nexport const hello = () => "SYNTHETIC" + s();\n',
    "types.ts": "export type T = { a: number };\n",
    "README.md": "Synthetic.\n",
}
APP = ('import { hello } from "sample-sdk";\nimport { Text } from "nsh";\n'
       "export default function App() { return <Text>{hello()}</Text>; }\n")


class Case(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.module, self.app = self.root / "sample-sdk", self.root / "app"
        for path, text in SOURCES.items():
            self.put(path, text)
        self.app.mkdir()
        self.lock()

    def put(self, path, text):
        file = self.module / path
        file.parent.mkdir(parents=True, exist_ok=True)
        file.write_bytes(text if isinstance(text, bytes) else text.encode())

    def lock(self, **changes):
        package = {"name": "sample-sdk", "version": "0.1.0", "path": "../sample-sdk",
                   "exports": {"sample-sdk": "index.ts"}, **changes}
        (self.app / "nsh.lock").write_text(json.dumps({"version": 2, "packages": [package]}))

    def run_tool(self, *args, code=0, says=""):
        done = subprocess.run([sys.executable, "-B", TOOL, *map(str, args)], capture_output=True, text=True, timeout=120)
        self.assertEqual(done.returncode, code, done.stderr)
        self.assertNotIn("Traceback", done.stderr)
        self.assertIn(says, done.stderr)
        return done.stdout

    def refused(self, says, path=None, text=None):
        """A bad file is refused, and the module is good again once it is gone."""
        if path:
            before = (self.module / path).read_bytes() if (self.module / path).exists() else None
            self.put(path, text)
        self.run_tool("digest", self.module, code=2, says=says)
        if path:
            self.put(path, before) if before is not None else (self.module / path).unlink()
            self.run_tool("digest", self.module)


class Digest(Case):
    def test_known_value(self):
        # A fixed value catches any platform or version that hashes differently.
        self.assertEqual(self.run_tool("digest", self.module), "sha256:d4f8365029b5a3949696d186828a70ab668b67567accc1ba639afcad65faea36\n")

    def test_expected_digest(self):
        good = self.run_tool("digest", self.module).strip()
        self.assertEqual(self.run_tool("digest", self.module, "--expect", good).strip(), good)
        self.assertEqual(self.run_tool("digest", self.module, "--expect", "", code=1, says="expected"), "")
        self.put("types.ts", SOURCES["types.ts"] + "\n")
        self.assertEqual(self.run_tool("digest", self.module, "--expect", good, code=1, says="expected"), "")

    def test_ignores_location_modes_and_times(self):
        copy = self.root / "elsewhere"
        shutil.copytree(self.module, copy)
        for file in copy.rglob("*.ts"):
            file.chmod(0o755)
            os.utime(file, (1, 1))
        self.assertEqual(self.run_tool("digest", copy), self.run_tool("digest", self.module))

    def test_every_mutation_is_reported(self):
        self.run_tool("write", self.app)
        self.run_tool("check", self.app)
        for path in SOURCES:
            original = (self.module / path).read_bytes()
            self.put(path, original + b"\n")
            self.run_tool("check", self.app, code=1, says=f"changed {path}")
            self.put(path, original)
        self.put("extra.ts", "export {};\n")
        self.run_tool("check", self.app, code=1, says="added extra.ts")
        (self.module / "extra.ts").unlink()
        (self.module / "README.md").rename(self.module / "NOTES.md")
        self.run_tool("check", self.app, code=1, says="added NOTES.md, removed README.md")

    def test_edited_or_missing_record(self):
        self.run_tool("check", self.app, code=2, says="missing")
        self.run_tool("write", self.app)
        record = self.app / "nsh.sources.json"
        good = json.loads(record.read_text())
        bad = json.loads(record.read_text())
        bad["modules"]["sample-sdk"]["digest"] = "sha256:" + "0" * 64
        record.write_text(json.dumps(bad))
        self.run_tool("check", self.app, code=1, says="digest differs")
        record.write_text(json.dumps({"version": 1, "modules": {}}))
        self.run_tool("check", self.app, code=1, says="not recorded")
        good["modules"]["gone-sdk"] = good["modules"]["sample-sdk"]
        record.write_text(json.dumps(good))
        self.run_tool("check", self.app, code=1, says="gone-sdk: recorded but not in nsh.lock")

    def test_invalid_write_keeps_the_record(self):
        self.run_tool("write", self.app)
        before = (self.app / "nsh.sources.json").read_bytes()
        self.put("lib/hello.ts", 'import "left-pad";\n')
        self.run_tool("write", self.app, code=2)
        self.assertEqual((self.app / "nsh.sources.json").read_bytes(), before)

    def test_invalid_paths(self):
        for name in ("a b.ts", "-x.ts", ".hidden.ts", "con.ts", "caf\u00e9.ts", "a\nb.ts", "a\\b.ts"):
            self.refused("not a portable path", name, "export {};\n")
        for name in ("tsconfig.json", "package.json", "native.rs", "x.js", "lib/nsh.json"):
            self.refused("not part of a pure-TS module", name, "{}")
        self.refused("CR line endings", "types.ts", "export {};\r\n")
        self.refused("not UTF-8", "types.ts", b"\xff")
        (self.module / "empty").mkdir()
        self.refused("empty directory")

    def test_case_only_difference(self):
        self.put("Types.ts", "export {};\n")
        if len(list(self.module.glob("[Tt]ypes.ts"))) < 2:
            self.skipTest("file system ignores case")
        self.refused("only in case")

    def test_symlinks(self):
        outside = self.root / "outside.ts"
        outside.write_text("export {};\n")
        for target in (outside, self.root, self.module / "types.ts"):
            (self.module / "link.ts").symlink_to(target)
            self.refused("symlink")
            (self.module / "link.ts").unlink()
        (self.root / "alias").symlink_to(self.module)
        self.run_tool("digest", self.root / "alias", code=2, says="not a module directory")
        self.run_tool("digest", self.root / "absent", code=2, says="not a module directory")

    def test_lock_paths(self):
        for path in ("/tmp/x", "C:/x", "..\\sample-sdk", "", None):
            self.lock(path=path)
            self.run_tool("write", self.app, code=2, says="relative path")
        self.lock(path="../absent")
        self.run_tool("write", self.app, code=2, says="not a module directory")
        self.lock(module="native")
        self.run_tool("write", self.app, code=2, says="not a pure-TS module")
        self.lock(version="9.9.9")
        self.run_tool("write", self.app, code=2, says="differ from its nsh.json")

    def test_hidden_dependencies(self):
        for code in ('import "left-pad";', 'import x from "left-pad";', 'export * from "nsh/test";',
                     'import type { X } from "react";', 'import/* */"left-pad";', 'import // x\n "left-pad";',
                     'import x from "nsh:native";', 'import x from "node:fs";', 'import x from "../../outside";',
                     'import x from "./absent";', 'import x from "/etc/x";', 'await import("left-pad");',
                     'const x = require("left-pad");', 'import x from "\\x6eode:fs";', 'import x from "./types.json";'):
            self.refused("is not nsh, nsh/base or a file of this module", "lib/hello.ts", code)
        for code in ("import(name);", "import(`left-pad`);", 'import("./ty" + "pes");', "require(name);"):
            self.refused("computed path", "lib/hello.ts", code)
        for code in ('/// <reference path="../../x.d.ts" />', "import.meta.url;", 'require.resolve("x");'):
            self.refused("can hide a dependency", "lib/hello.ts", code)

    def test_allowed_imports(self):
        self.put("lib/hello.ts", 'import { a } from "nsh/base";\nimport type { T } from "../types";\n'
                 'import t from "../types.js";\n// import { hello } from "sample-sdk"\nconst important = Array.from("x");\n')
        self.run_tool("digest", self.module)

    def test_manifest(self):
        for says, change in (("dependencies", {"dependencies": {"x": "^1"}}), ("rust not allowed", {"rust": "ext"}),
                             ("not under", {"exports": {"other": "index.ts"}}),
                             ("not a source file", {"exports": {"sample-sdk": "../outside.ts"}}),
                             ("needs exports", {"exports": {}}), ("needs a name", {"name": "../x"})):
            self.refused(says, "nsh.json", json.dumps({**MANIFEST, **change}))
        self.refused("duplicate key", "nsh.json", '{"name":"a","name":"b"}')


@unittest.skipUnless(NSH_CLI, "needs the pinned nsh")
class Integration(Case):
    def setUp(self):
        super().setUp()
        (self.app / "nsh.lock").unlink()
        (self.app / "nsh.json").write_text('{"name":"sample","id":"com.example.sample"}')
        (self.app / "App.tsx").write_text(APP)
        self.nsh("add", "--path", "../sample-sdk")

    def nsh(self, *args):
        env = {**os.environ, "NSH_HOME": str(self.root / "home")}
        done = subprocess.run([str(Path(NSH_CLI).resolve()), *args], cwd=self.app, env=env, capture_output=True, text=True, timeout=120)
        self.assertEqual(done.returncode, 0, done.stderr)

    def build(self):
        self.nsh("build", "App.tsx", "-o", "out")
        return self.app / "out/bundle.js.map"

    def test_lock_misses_a_change_that_the_record_catches(self):
        self.run_tool("write", self.app)
        lock, source_map = (self.app / "nsh.lock").read_bytes(), self.build()
        first = (self.app / "out/bundle.js").read_bytes()
        self.run_tool("check", self.app, "--map", source_map)
        self.put("lib/hello.ts", SOURCES["lib/hello.ts"].replace("SYNTHETIC", "MUTATED"))
        self.build()
        self.assertEqual((self.app / "nsh.lock").read_bytes(), lock)
        self.assertNotEqual((self.app / "out/bundle.js").read_bytes(), first)
        self.run_tool("check", self.app, code=1, says="changed lib/hello.ts")

    def test_bundle_from_other_sources(self):
        source_map = self.build()
        self.put("lib/hello.ts", SOURCES["lib/hello.ts"].replace("SYNTHETIC", "MUTATED"))
        self.run_tool("write", self.app)
        self.run_tool("check", self.app)
        self.run_tool("check", self.app, "--map", source_map, code=1, says="compiled from a different lib/hello.ts")

    def test_bundle_with_an_outside_file(self):
        (self.root / "outside.ts").write_text('export const hidden = () => "HIDDEN" + Date.now();\n')
        (self.app / "App.tsx").write_text(APP.replace("{hello()}", "{hello()}{hidden()}")
                                          + 'import { hidden } from "../outside";\n')
        self.run_tool("write", self.app)
        self.run_tool("check", self.app, "--map", self.build(), code=1, says="from outside the app")

    def test_bundle_without_the_module(self):
        (self.app / "App.tsx").write_text('import { Text } from "nsh";\nexport default () => <Text>x</Text>;\n')
        self.run_tool("write", self.app)
        self.run_tool("check", self.app, "--map", self.build(), code=1, says="no source of it is in the bundle")


if __name__ == "__main__":
    unittest.main()
