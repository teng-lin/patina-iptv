import os
from pathlib import Path
import subprocess
import tempfile
import unittest

from native_css import compile_css, stage


class NativeCSS(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.entry = self.root / "Plugin.tsx"
        self.out = self.root / "App.tsx"
        self.sheet = self.root / "styles.css"
        self.entry.write_text('import styles from "./styles.css";\nimport { mount, View } from "nsh";\n'
                              'function App(){return <View testID="card" style={styles.card}/>} mount(App);\n')
        self.sheet.write_text("/* Static card */ .card { width: 176px; height: 44px; background-color: #C8DDEB; }")

    def test_reject_instead_of_ignoring_rules(self):
        for css in ("", "@import 'a';", ".a:hover {opacity: 1}", ".a{color: red}",
                    ".a{gap:1px;gap:2px}", ".a{gap:1px}.a{gap:0}", ".a{width:calc(20%)}",
                    ".a{height:1px} trailing", ".a{opacity:1.1}", ".__proto__{gap:0}"):
            with self.subTest(css=css), self.assertRaises(ValueError):
                compile_css(css)

    def test_requires_local_file(self):
        self.sheet.unlink()
        self.sheet.symlink_to(self.entry)
        with self.assertRaises(ValueError):
            stage(self.entry, self.out)
        self.assertFalse(self.out.exists())

    def test_side_effect_import_gives_migration(self):
        self.entry.write_text('import "./styles.css";')
        with self.assertRaisesRegex(ValueError, "import styles from"):
            stage(self.entry, self.out)

    def test_plain_tsx_preserved(self):
        data = b'// import styles from "./styles.css";\r\n'
        self.entry.write_bytes(data)
        stage(self.entry, self.out)
        self.assertEqual(self.out.read_bytes(), data)

    @unittest.skipUnless(os.environ.get("NSH_TSC"), "requires pinned offline NSH")
    def test_native_card(self):
        self.root = self.root / "staged"
        self.root.mkdir()
        self.out = self.root / "App.tsx"
        (self.root / "tsconfig.json").write_text((Path(__file__).parent / "starter/tsconfig.json").read_text())
        stage(self.entry, self.out)
        (self.root / "App.test.tsx").write_text("""
import { expect, open, test } from "nsh/test";
for (const platform of ["linux", "android", "ios"] as const) {
  test(platform + " CSS card", async () => {
    const app = await open("./App.tsx", { platform, width: 640, height: 480 });
    expect(app.layout("id:card")?.width).toBe(176);
    expect(app.layout("id:card")?.height).toBe(44);
    expect(app.viewStyle("id:card")?.backgroundColor).toBe("#c8ddebff");
  });
}
""")
        cli = os.environ.get("NSH_CLI", "nsh")
        for args in (["check", "App.tsx", "--tsc", os.environ["NSH_TSC"]], ["test", "App.test.tsx"]):
            subprocess.run([cli, *args], cwd=self.root, check=True, timeout=60)
