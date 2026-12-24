#!/usr/bin/env python3
"""The bundled guides, their pins and the version each is offered as must agree.

crates/iptv-app/bundled_guides.rs checks the same, but only in a build that embeds the UI,
so without this a wrong version first fails in a release build.
"""
import hashlib
import json
from pathlib import Path
import re
import shutil
import tempfile
import unittest

MIXED = Path(__file__).resolve().parents[2] / "mixed"
OFFER = re.compile(r'\{ id: "([^"]+)", title: "([^"]+)", version: "([^"]+)", load: \(\) => import\("\./guides/([^"]+)\.js"\) \}')


def problems(mixed):
    pins = json.loads((mixed / "guides/guides.json").read_text(encoding="utf-8"))["guides"]
    text = (mixed / "BundledGuides.ts").read_text(encoding="utf-8")
    offers = {guide: (title, version, file) for guide, title, version, file in OFFER.findall(text)}
    found = []
    if len(OFFER.findall(text)) != text.count("import(") or sorted(offers) != sorted(pin["id"] for pin in pins):
        found.append(f"BundledGuides.ts offers {sorted(offers)}, but guides.json pins {sorted(pin['id'] for pin in pins)}")
    for pin in pins:
        actual = hashlib.sha256((mixed / f"guides/{pin['id']}.js").read_bytes()).hexdigest()
        if pin["sha256"] != actual:
            found.append(f"guides.json pins {pin['id']} as {pin['sha256']}, but the file is {actual}")
        expected = (pin["title"], actual[:12], pin["id"])
        if pin["id"] in offers and offers[pin["id"]] != expected:
            found.append(f"BundledGuides.ts must offer {pin['id']} as {expected}, not {offers[pin['id']]}")
    return found


class BundledGuidesTest(unittest.TestCase):
    def test_every_guide_is_offered_as_the_pinned_build(self):
        self.assertEqual(problems(MIXED), [])

    def test_each_mismatch_is_reported(self):
        def swap(name, old, new):
            def change(mixed):
                path = mixed / name
                text = path.read_text(encoding="utf-8")
                self.assertIn(old, text)
                path.write_text(text.replace(old, new, 1), encoding="utf-8")
            return change

        def edit_guide(mixed):
            with (mixed / "guides/uhf.js").open("ab") as file:
                file.write(b"\n")

        versions = {guide: version for guide, _, version, _ in OFFER.findall((MIXED / "BundledGuides.ts").read_text(encoding="utf-8"))}
        for name, change, expected in (
            ("an old version", swap("BundledGuides.ts", versions["uhf"], "f86bc3df5632"), "must offer uhf"),
            ("another guide's version", swap("BundledGuides.ts", versions["uhf"], versions["cinema"]), "must offer uhf"),
            ("another guide's file", swap("BundledGuides.ts", "guides/uhf.js", "guides/cinema.js"), "must offer uhf"),
            ("a guide that is not offered", swap("BundledGuides.ts", '{ id: "uhf"', '{ id: "other"'), "but guides.json pins"),
            ("an edited guide", edit_guide, "but the file is"),
        ):
            with self.subTest(name), tempfile.TemporaryDirectory() as root:
                mixed = Path(root)
                shutil.copytree(MIXED / "guides", mixed / "guides")
                shutil.copy2(MIXED / "BundledGuides.ts", mixed)
                change(mixed)
                self.assertIn(expected, "\n".join(problems(mixed)))


if __name__ == "__main__":
    unittest.main()
