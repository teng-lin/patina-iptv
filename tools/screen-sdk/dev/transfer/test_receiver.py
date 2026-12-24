import http.client
import io
import json
from pathlib import Path
from types import SimpleNamespace
import tempfile
import threading
import unittest
from unittest.mock import Mock, patch
import warnings
import zipfile

import receiver as r

CODE = b"// inert synthetic fixture"
MANIFEST = {"id": "lab.cinema", "api": 5, "sha256": r.digest(CODE)}
FILES = [("manifest.json", json.dumps(MANIFEST)), ("Plugin.js", CODE)]
HOST = "127.0.0.1:8080"


def package(files):
    data = io.BytesIO()
    with warnings.catch_warnings(), zipfile.ZipFile(data, "w", zipfile.ZIP_DEFLATED) as z:
        warnings.simplefilter("ignore", UserWarning)
        for name, value in files:
            z.writestr(name, value)
    return data.getvalue()


class Memory:
    def __init__(self, raw):
        self.reader = io.BytesIO(raw)
        self.output = bytearray()

    def makefile(self, *args):
        return self.reader

    def sendall(self, data):
        self.output.extend(data)


class Transfer(unittest.TestCase):
    def setUp(self):
        self.parent = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.root = self.parent / "cache"
        self.approve = Mock(return_value=True)
        self.raw = package(FILES)
        self.item = dict(MANIFEST, file="cinema.zip", archiveSha256=r.digest(self.raw), bytes=len(self.raw))
        self.catalog = {"schema": 1, "plugins": [self.item]}
        self.pair = r.Pair(self.catalog, self.root, self.approve)
        self.target = self.root / (r.digest(CODE) + ".js")

    def request(self, status, *, route="POST /transfer", body=None, origin=HOST,
                peer="127.0.0.1", host=HOST, extra="", length=None, token=None, mime="application/zip"):
        body = self.raw if body is None else body
        head = (f"{route} HTTP/1.1\r\nHost: {host}\r\nOrigin: http://{origin}\r\n"
                f"Content-Type: {mime}\r\nX-Pair: {token or self.pair.code}\r\n"
                f"Content-Length: {len(body) if length is None else length}\r\n{extra}\r\n")
        conn = Memory(head.encode() + body)
        r.Handler(conn, (peer, 1234), SimpleNamespace(authority=HOST, pair=self.pair))
        self.assertEqual(int(conn.output.split()[1]), status, conn.output[:120])
        self.assertNotIn(self.pair.code.encode(), conn.output)
        return conn.output

    def test_browser_and_replay(self):
        page = self.request(200, route="GET /", body=b"")
        self.assertIn(b"X-Pair", page)
        self.assertIn(b"no-store", page)
        self.request(201)
        self.request(403)
        self.approve.assert_called_once_with(self.item)
        self.assertEqual(self.target.read_bytes(), CODE)
        self.assertEqual(self.target.stat().st_mode & 0o777, 0o600)
        self.assertEqual(self.root.stat().st_mode & 0o777, 0o700)
        self.assertEqual(list(self.root.iterdir()), [self.target])

    def test_checked_in_catalog_and_settings_keys(self):
        ids = {item["id"] for item in r.load_catalog()["plugins"]}
        self.assertEqual(r.ENABLED, {"lab.cinema": "cinema", "lab.uhf": "uhf"})
        self.assertTrue(ids.issuperset(r.ENABLED))

    def test_qr_has_url_only_and_is_optional(self):
        url = "http://" + HOST + "/"
        with patch.object(r.subprocess, "run", side_effect=FileNotFoundError) as encoder, \
                patch("builtins.print") as display:
            r.show_address(url)
        self.assertEqual(encoder.call_args.args[0], ["qrencode", "-t", "ANSIUTF8", url])
        self.assertIn(url, display.call_args.args)

    def test_disabled_even_with_matching_archive_pin(self):
        self.item["id"] = "lab.harbor"
        with patch.object(r.zipfile, "ZipFile") as parser:
            self.request(403)
            parser.assert_not_called()
        self.approve.assert_not_called()

    def test_expiry_during_approval(self):
        def expire(item):
            self.pair.expires = 0
            return True

        self.approve.side_effect = expire
        self.request(403)
        self.approve.assert_called_once()
        self.assertIsNone(self.pair.selection)
        self.assertFalse(self.root.exists())

    def test_loopback_suggestion_only(self):
        self.pair.root = None
        with r.Receiver(self.pair) as server:
            self.assertEqual(server.server_address[0], "127.0.0.1")
            server.timeout = 10
            worker = threading.Thread(target=server.handle_request)
            worker.start()
            conn = http.client.HTTPConnection(server.authority, timeout=10)
            try:
                conn.request("POST", "/transfer", self.raw, {
                    "Origin": "http://" + server.authority,
                    "Content-Type": "application/zip", "X-Pair": self.pair.code,
                })
                self.assertEqual(conn.getresponse().status, 201)
            finally:
                conn.close()
                worker.join()
        self.assertEqual(self.pair.selection, "cinema")
        self.approve.assert_called_once_with(self.item)
        self.assertFalse(self.root.exists())

    def test_decline_consumes_pair(self):
        self.approve.return_value = False
        self.request(403)
        self.approve.return_value = True
        self.request(403)
        self.approve.assert_called_once()
        self.assertFalse(self.root.exists())

    def test_wrong_token_and_expiry(self):
        self.pair.code = "123456789abc"
        self.request(403, token="000000000000")
        with patch.object(r.time, "monotonic", return_value=self.pair.expires):
            self.request(403)
        self.approve.assert_not_called()
        self.assertFalse(self.root.exists())

    def test_pair_expires_during_transfer(self):
        with patch.object(r.time, "monotonic", side_effect=[0, self.pair.expires]):
            self.request(403)
        self.approve.assert_not_called()

    def test_envelope_refusals(self):
        for opts in (dict(origin="else.invalid"), dict(host="else.invalid"), dict(peer="192.0.2.8"),
                     dict(route="POST /transfer?url=ignored"), dict(mime="text/plain"),
                     dict(extra="Transfer-Encoding: chunked\r\n"), dict(extra="Content-Length: 1\r\n"),
                     dict(extra="Host: invalid\r\n"), dict(extra="Origin: http://invalid\r\n"),
                     dict(extra="X-Pair: 111111111111\r\n"), dict(extra="Expect: 100-continue\r\n"),
                     dict(length="1e3"), dict(length="-1"), dict(length="0")):
            with self.subTest(opts=opts):
                self.request(403, **opts)
        self.approve.assert_not_called()
        self.assertFalse(self.root.exists())

    def test_guess_limit(self):
        self.pair.code = "abcdef123456"
        for _ in range(5):
            self.request(403, token="000000000000")
        self.assertFalse(self.pair.live())
        self.request(403)
        self.approve.assert_not_called()

    def test_catalog_change_requires_review(self):
        path = self.parent / "synthetic.json"
        raw = json.dumps(self.catalog).encode()
        path.write_bytes(raw)
        with patch.object(r, "CATALOG", path), patch.object(r, "CATALOG_PIN", r.digest(raw)):
            self.assertEqual(r.load_catalog(), self.catalog)
            path.write_bytes(raw + b" ")
            with self.assertRaises(ValueError):
                r.load_catalog()

    def test_private_cache_required(self):
        self.root.mkdir()
        self.root.chmod(0o755)
        self.request(403)
        self.assertFalse(self.target.exists())

    def test_truncated(self):
        self.request(403, length=len(self.raw) + 1)
        self.request(403)
        self.approve.assert_not_called()

    def test_limit_before_read(self):
        stream = Mock()
        self.assertFalse(self.pair.accept(self.pair.code, stream, r.LIMIT + 1))
        stream.read.assert_not_called()
        self.approve.assert_not_called()

    def test_unreviewed_never_parsed(self):
        with patch.object(r.zipfile, "ZipFile") as parser:
            self.request(403, body=self.raw + b"x")
            parser.assert_not_called()
        self.request(403)
        self.approve.assert_not_called()

    def test_repinned_bad_members(self):
        link = zipfile.ZipInfo("Plugin.js")
        link.external_attr = 0o120777 << 16
        for files in (FILES[:1], FILES + [("../bad", b"")], FILES + FILES[:1],
                      [FILES[0], (link, CODE)], [FILES[0], ("Plugin.js", b"x" * (r.LIMIT + 1))],
                      [FILES[0], ("Plugin.js", b"x" * len(CODE))],
                      [("manifest.json", json.dumps(dict(MANIFEST, api=6))), FILES[1]],
                      [("manifest.json", '{"api":5,' + json.dumps(MANIFEST)[1:]), FILES[1]]):
            raw = package(files)
            self.item["archiveSha256"] = r.digest(raw)
            with self.assertRaises(ValueError):
                r.verify(raw, self.catalog)
        self.assertFalse(self.root.exists())

    def test_wrong_size_and_ambiguous_pin(self):
        self.item["bytes"] += 1
        with self.assertRaises(ValueError):
            r.verify(self.raw, self.catalog)
        self.item["bytes"] -= 1
        self.catalog["plugins"].append(self.item)
        with self.assertRaises(ValueError):
            r.verify(self.raw, self.catalog)

    def test_cache_symlink(self):
        self.root.symlink_to(self.parent)
        self.request(403)
        self.assertFalse((self.parent / self.target.name).exists())

    def test_existing_target_link_is_replaced(self):
        self.root.mkdir(mode=0o700)
        other = self.parent / "other"
        other.write_bytes(b"unchanged")
        self.target.symlink_to(other)
        self.request(201)
        self.assertEqual(other.read_bytes(), b"unchanged")
        self.assertFalse(self.target.is_symlink())

    def test_no_partial_replacement(self):
        self.root.mkdir(mode=0o700)
        self.target.write_bytes(b"old")
        with patch.object(Path, "replace", side_effect=OSError):
            self.request(403)
        self.assertEqual(self.target.read_bytes(), b"old")
        self.assertEqual(list(self.root.iterdir()), [self.target])

    def test_explicit_local_decision(self):
        with patch("builtins.print"), patch.object(r.termios, "tcflush"):
            for answer in ("", "yes", "lab.other", "lab.cinema"):
                with patch("builtins.input", return_value=answer):
                    self.assertEqual(r.approve(self.item), answer == "lab.cinema")


if __name__ == "__main__":
    unittest.main()
