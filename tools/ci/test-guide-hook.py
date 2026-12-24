"""Exercise the pre-push protocol without installing hooks or contacting a remote."""

import os
from pathlib import Path
import subprocess
import tempfile
import unittest

HOOK = Path(__file__).resolve().parent / "hooks/pre-push"
DEVELOP = "refs/remotes/origin/develop/0.3.0"


class GuideHook(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name) / "checkout"
        self.root.mkdir()
        self.env = {k: v for k, v in os.environ.items() if not k.startswith("GIT_")}
        self.env.update(HOME=temp.name, XDG_CONFIG_HOME=temp.name, GIT_CONFIG_NOSYSTEM="1")
        self.git("init", "-q")
        self.gate = self.root / "tools/ci/guide_gate.py"
        self.gate.parent.mkdir(parents=True)
        self.gate.write_text(
            "import os, sys\n"
            "assert not sys.stdin.read()\n"
            "print(*sys.argv[1:])\n"
            "sys.exit(int(os.getenv('GATE_EXIT', '0')))\n"
        )
        self.git("add", ".")
        tree = self.git("write-tree")

        def revision(name, *parents):
            return self.git("-c", "user.name=Test", "-c", "user.email=test@example.invalid",
                            "commit-tree", tree, "-m", name, *parents)

        self.base = revision("common")
        self.old = revision("old", "-p", self.base)
        self.head = revision("tip", "-p", self.old)
        self.develop = revision("upstream", "-p", self.base)
        self.git("update-ref", "HEAD", self.head)
        self.zero = "0" * len(self.head)
        self.update = f"HEAD {self.head} refs/heads/other {self.old}\n"
        self.new = f"refs/heads/local {self.head} refs/heads/new {self.zero}\n"

    def git(self, *args):
        return subprocess.check_output(["git", *args], cwd=self.root, env=self.env, text=True, timeout=15).strip()

    def check_hook(self, records, status=0, output=""):
        result = subprocess.run([HOOK, "origin", "unused"], cwd=self.root, env=self.env,
                                input=records, text=True, capture_output=True, timeout=30)
        self.assertEqual(result.returncode, status, result.stderr)
        self.assertEqual(result.stdout, output)

    def test_multiple_destinations(self):
        self.git("update-ref", DEVELOP, self.develop)
        self.check_hook(self.update + self.new, output=(
            f"--base {self.old} --head {self.head}\n"
            f"--base {self.base} --head {self.head}\n"
        ))

    def test_skips(self):
        self.gate.unlink()
        self.check_hook("")
        self.check_hook(f"(delete) {self.zero} refs/heads/gone {self.old}\n"
                        f"HEAD {self.old} refs/tags/v1 {self.zero}\n")

    def test_missing_upstream_and_wrong_head(self):
        self.check_hook(self.new, 1)
        self.check_hook(self.update.replace(self.head, self.base), 1)
        self.check_hook(self.update.replace(self.old, "f" * len(self.old)), 1)
        self.check_hook(self.update.replace(self.old, "invalid"), 1)
        self.check_hook("bad record\n", 1)

    def test_dirty(self):
        self.git("config", "status.showUntrackedFiles", "no")
        (self.root / "extra").touch()
        self.check_hook(self.update, 1)
        self.git("add", "extra")
        self.check_hook(self.update, 1)
        self.git("reset", "-q", "--hard")
        self.gate.write_text("raise SystemExit(0)")
        self.check_hook(self.update, 1)

    def test_gate_failure_stops_push(self):
        self.env["GATE_EXIT"] = "7"
        self.check_hook(self.update + self.new, 7, f"--base {self.old} --head {self.head}\n")


if __name__ == "__main__":
    unittest.main()
