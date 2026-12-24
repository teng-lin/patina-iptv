"""Synthetic W100 controls. No device, timing or soak data."""
from contextlib import redirect_stdout
import hashlib
import io
import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import check

APP = "a" * 40
FIXTURE = "b" * 40


class Summary(unittest.TestCase):
    def setUp(self):
        self.directory = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.records = {}
        for wave, (kind, checks) in check.WAVES.items():
            raw = f"synthetic control {wave}\n".encode()
            (self.directory / f"{wave}.log").write_bytes(raw)
            record = dict(schema="w100-v1", wave=wave, kind=kind, app_revision=APP,
                          fixture_revision=FIXTURE, plugins=check.pins(),
                          log_sha256=hashlib.sha256(raw).hexdigest(),
                          checks=dict.fromkeys(checks.split(), True))
            if wave == "w87":
                record["wheel"] = dict.fromkeys(("default", "cinema", "uhf"), "cursor")
            if wave == "w90":
                record["cycles"] = 1000
            self.records[wave] = record
            self.write(wave)

    def write(self, name, **changes):
        (self.directory / f"{name}.json").write_text(json.dumps({**self.records[name], **changes}))

    def summary(self):
        return check.summary(self.directory, APP, FIXTURE)

    def blocked(self, wave):
        result = self.summary()
        self.assertFalse(result["complete"])
        self.assertEqual([w for w, row in result["waves"].items() if row["status"] != "pass"], [wave])
        return result["waves"][wave]

    def test_all_waves_required_and_stable(self):
        result = self.summary()
        self.assertTrue(result["complete"])
        self.assertEqual(set(result["waves"]), {f"w{i}" for i in range(87, 100)})
        self.assertEqual(result, self.summary())
        for wave in self.records:
            with self.subTest(wave=wave):
                (self.directory / f"{wave}.json").unlink()
                self.assertEqual(self.blocked(wave)["status"], "missing")
                self.write(wave)

    def test_identity(self):
        for wave in self.records:
            for key, value in dict(app_revision=FIXTURE, fixture_revision=APP, plugins={},
                                   wave="w100", schema="old").items():
                with self.subTest(wave=wave, key=key):
                    self.write(wave, **{key: value})
                    self.blocked(wave)
            self.write(wave)
        for revision in ("", "abc1234", "g" * 40):
            with self.assertRaises(ValueError):
                check.summary(self.directory, APP, revision)

    def test_wheel(self):
        for mode in ("pixels", "dispatch", None):
            wheel = dict(self.records["w87"]["wheel"], default=mode)
            self.write("w87", wheel=wheel)
            self.blocked("w87")
        self.write("w87", wheel=wheel | {"default": "pixels"})
        self.assertEqual(self.blocked("w87")["wheel_comparison"], "incomparable")
        self.write("w87", wheel=dict.fromkeys(wheel, "dispatch"))
        self.blocked("w87")

    def test_no_substitution(self):
        for wave, kind in (("w90", "smoke"), ("w91", "tv"), ("w92", "headless")):
            self.write(wave, kind=kind)
            self.blocked(wave)
            self.write(wave)
        for cycles in (True, 0, 999, 1000.0):
            self.write("w90", cycles=cycles)
            self.blocked("w90")

    def test_required_observations(self):
        for wave, key in (("w87", "paired_timing"), ("w87", "wheel_up"), ("w90", "clear_commands"),
                          ("w91", "physical_device"), ("w92", "physical_device"), ("w94", "playback")):
            checks = self.records[wave]["checks"].copy()
            del checks[key]
            self.write(wave, checks=checks)
            self.assertIn(key, self.blocked(wave)["reason"])
            self.write(wave)

    def test_failed_or_missing_checks(self):
        for wave, record in self.records.items():
            for checks in ({}, dict.fromkeys(record["checks"], 1), dict.fromkeys(record["checks"], False)):
                self.write(wave, checks=checks)
                self.blocked(wave)
            self.write(wave)

    def test_device_log_reuse(self):
        (self.directory / "w92.log").write_bytes((self.directory / "w91.log").read_bytes())
        self.write("w92", log_sha256=self.records["w91"]["log_sha256"])
        report = self.summary()
        self.assertFalse(report["complete"])
        for name in ("w91", "w92"):
            self.assertEqual(report["waves"][name]["status"], "blocked")

    def test_cli(self):
        args = ["check.py", "--summary", str(self.directory), "--revision", APP, "--fixture-revision", FIXTURE]
        # Simulate only the namespace guard. Receipts and logs use real bytes.
        self.enterContext(patch.object(Path, "read_text", return_value="header\nheader\nlo: 0"))
        with patch("sys.argv", args), patch.object(check, "clean") as clean:
            with redirect_stdout(io.StringIO()) as out:
                check.main()
            self.assertEqual(json.loads(out.getvalue()), self.summary())
            self.assertEqual(clean.call_count, 2)
            clean.assert_called_with(APP)
            (self.directory / "w90.json").unlink()
            with redirect_stdout(io.StringIO()) as out, self.assertRaises(SystemExit) as exit_status:
                check.main()
            self.assertEqual(exit_status.exception.code, 1)
            self.assertEqual(json.loads(out.getvalue())["waves"]["w90"]["status"], "missing")

    def test_tampered_or_malformed(self):
        path = self.directory / "w91.json"
        original = path.read_text()
        for raw in ("{", "null", original.replace("{", '{"wave":"w91",', 1)):
            path.write_text(raw)
            self.blocked("w91")
        self.write("w91")
        log = self.directory / "w91.log"
        log.write_bytes(b"replaced")
        self.blocked("w91")
        log.unlink()
        self.blocked("w91")


if __name__ == "__main__":
    unittest.main()
