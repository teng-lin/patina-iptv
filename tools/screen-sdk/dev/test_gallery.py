"""Offline gallery tests. Run python3 test_gallery.py beside gallery.py."""
import hashlib
import importlib.util
import io
import json
import os
from pathlib import Path
import runpy
import ssl
import stat
import sys
import tempfile
import unittest
from unittest.mock import call, patch
import urllib.error
import zipfile

SCRIPT = Path(__file__).with_name("gallery.py")
spec = importlib.util.spec_from_file_location("gallery", SCRIPT)
gallery = importlib.util.module_from_spec(spec)
spec.loader.exec_module(gallery)

CODE = b"export const title = 'Test';\n"
REQUEST = "Gallery-cinema.js"
TAG = "guides-v0.2.0-alpha.1"
RELEASE = gallery.RELEASES + TAG + "/"


def digest(data):
    return hashlib.sha256(data).hexdigest()


def zipped(files, compression=zipfile.ZIP_DEFLATED):
    data = io.BytesIO()
    with zipfile.ZipFile(data, "w", compression) as archive:
        for name, content in files.items():
            archive.writestr(name, content)
    return data.getvalue()


class GalleryTests(unittest.TestCase):
    def setUp(self):
        self.data = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.root = self.data / "iptv-rs" / "guide-gallery"
        self.target = self.root / (digest(CODE) + ".js")
        self.manifest = {"id": "lab.cinema", "api": 5, "sha256": digest(CODE)}
        self.item = dict(self.manifest, name="Test-News", file="guide.zip", bytes=len(CODE))
        self.catalog = {"schema": 1, "sdk": "sha256:test", "plugins": [self.item]}
        self.members = {"Plugin.js": CODE, "manifest.json": json.dumps(self.manifest)}
        self.enterContext(patch.object(gallery, "URL", "https://gallery.invalid/example.zip"))
        self.enterContext(patch.object(gallery, "ARTIFACT", None))
        self.fetch = self.enterContext(patch("urllib.request.urlopen"))
        self.enterContext(patch.object(gallery, "CATALOG", None))
        self.package(zipped(self.members))

    def package(self, package):
        # Re-pin both envelopes so member tests reach the intended check.
        self.zip_bytes = package
        self.item["bytes"] = len(package)
        self.item["archiveSha256"] = digest(package)
        self.artifact(zipped({self.item["file"]: package}))

    def artifact(self, data):
        gallery.ARTIFACT = digest(data)
        self.fetch.return_value = io.BytesIO(data)

    def publish(self, **changes):
        """Pin a release catalog that agrees with the embedded one, plus changes."""
        source = {"release": TAG, "provenance": {"commit": "0" * 40}, **self.catalog, **changes}
        data = json.dumps(source).encode()
        gallery.CATALOG = (TAG, len(data), digest(data))
        return data

    def serve(self, request=REQUEST):
        return gallery.serve(request, self.catalog, self.root)

    def index(self, request="Gallery-index.js"):
        source = self.serve(request).partition(b"export const release")[0]
        prefix = b"export const entries = "
        self.assertTrue(source.startswith(prefix) and source.endswith(b";"))
        return json.loads(source[len(prefix):-1])

    def rejected(self, error):
        with self.assertRaises(error):
            self.serve()
        self.assertFalse(self.target.exists())
        self.assertEqual(list(self.root.glob("*")), [])

    def test_cache_only_never_downloads_or_opens_a_pipe(self):
        self.root.mkdir(parents=True)
        os.mkfifo(self.target)
        with self.assertRaises(ValueError):
            self.serve("Gallery-cached-cinema.js")
        self.target.unlink()
        self.target.symlink_to(self.root / "missing")
        with self.assertRaises(ValueError):
            self.serve("Gallery-cached-cinema.js")
        self.fetch.assert_not_called()

    def test_install_then_offline_cache_hit(self):
        self.assertEqual(self.serve(), CODE)
        self.fetch.assert_called_once_with(gallery.URL, timeout=20)
        self.assertTrue(self.fetch.return_value.closed)
        self.assertEqual(list(self.root.iterdir()), [self.target])
        self.assertEqual(self.target.read_bytes(), CODE)
        self.assertEqual(stat.S_IMODE(self.root.stat().st_mode), 0o700)
        self.assertEqual(stat.S_IMODE(self.target.stat().st_mode), 0o600)
        self.fetch.side_effect = AssertionError("cache hit fetched data")
        self.assertEqual(self.serve(), CODE)

    def test_only_cinema_and_uhf_are_enabled_even_with_cached_presets(self):
        self.catalog = json.loads(SCRIPT.with_name("gallery.json").read_bytes())
        self.assertEqual([row["id"] for row in self.index()], ["cinema", "uhf"])
        with patch.object(gallery, "cached", return_value=CODE) as cache:
            for item in self.catalog["plugins"]:
                if item["id"] in ("lab.cinema", "lab.uhf"):
                    continue
                for prefix in ("Gallery-", "Gallery-cached-", "Gallery-remove-", "Gallery-update-"):
                    with self.subTest(item=item["id"], prefix=prefix), self.assertRaises(KeyError):
                        self.serve(prefix + item["id"][4:] + ".js")
            cache.assert_not_called()
        self.fetch.assert_not_called()

    def test_index_verifies_each_entry_without_installing(self):
        other = dict(self.item, id="lab.uhf", name="Other", sha256=digest(b"other"))
        self.catalog["plugins"].append(other)
        rows = [{"id": "cinema", "title": "Test + Pressroom", "installed": False,
                 "updateAvailable": False, "rollbackAvailable": False},
                {"id": "uhf", "title": "Other", "installed": False,
                 "updateAvailable": False, "rollbackAvailable": False}]
        self.assertEqual(self.index(), rows)
        self.assertFalse(self.root.exists())
        self.root.mkdir(parents=True)
        self.target.write_bytes(CODE)
        rows[0]["installed"] = True
        self.assertEqual(self.index(), rows)
        self.target.write_bytes(b"bad")
        rows[0]["installed"] = False
        self.assertEqual(self.index(), rows)
        self.fetch.assert_not_called()

    def previous(self):
        old = b"export const title = 'Earlier';"
        self.item["previousSha256"] = digest(old)
        self.root.mkdir(parents=True)
        path = self.root / (digest(old) + ".js")
        path.write_bytes(old)
        return path, old

    def test_previous_pin_restores_offline_then_updates_once(self):
        path, old = self.previous()
        self.assertTrue(self.index()[0]["installed"])
        self.assertTrue(self.index()[0]["updateAvailable"])
        self.assertEqual(self.serve("Gallery-cached-cinema.js"), old)
        self.assertEqual(self.serve(), old)
        self.fetch.assert_not_called()
        self.assertEqual(self.serve("Gallery-update-cinema.js"), CODE)
        self.assertEqual(self.serve("Gallery-cached-cinema.js"), CODE)
        self.assertFalse(self.index()[0]["updateAvailable"])
        self.assertEqual(path.read_bytes(), old)
        with self.assertRaises(ValueError):
            self.serve("Gallery-update-cinema.js")
        self.fetch.assert_called_once()

    def test_failed_update_preserves_verified_previous(self):
        path, old = self.previous()
        cases = [(TimeoutError(), TimeoutError), (io.BytesIO(b"bad artifact"), ValueError),
                 (self.fetch.return_value, PermissionError)]
        for response, error in cases:
            self.fetch.side_effect = [response]
            with patch.object(Path, "replace", side_effect=PermissionError), self.assertRaises(error):
                self.serve("Gallery-update-cinema.js")
            self.assertEqual(list(self.root.iterdir()), [path])
            self.assertEqual(self.serve("Gallery-cached-cinema.js"), old)
            self.assertTrue(self.index()[0]["updateAvailable"])

    def test_remove_during_download_cancels_update(self):
        self.previous()

        def remove_before_reply(*args, **kwargs):
            self.serve("Gallery-remove-cinema.js")
            return self.fetch.return_value

        self.fetch.side_effect = remove_before_reply
        with self.assertRaises(ValueError):
            self.serve("Gallery-update-cinema.js")
        self.assertFalse(self.index()[0]["installed"])

    def test_rollback_restores_previous_offline_until_updated_again(self):
        path, old = self.previous()
        self.item.update(version="0.2.0", previousVersion="0.1.0")
        self.assertEqual(self.index()[0]["installedVersion"], "0.1.0")
        self.assertNotIn("previousVersion", self.index()[0])
        self.serve("Gallery-update-cinema.js")
        self.fetch.side_effect = AssertionError("rollback fetched data")
        row = self.index()[0]
        self.assertEqual((row["installedVersion"], row["version"], row["previousVersion"]),
                         ("0.2.0", "0.2.0", "0.1.0"))
        self.assertTrue(row["rollbackAvailable"])

        self.assertEqual(self.serve("Gallery-rollback-cinema.js"), old)
        self.assertEqual(list(self.root.iterdir()), [path])
        for request in ("Gallery-cached-cinema.js", REQUEST):
            self.assertEqual(self.serve(request), old)
        row = self.index()[0]
        self.assertEqual((row["installed"], row["installedVersion"]), (True, "0.1.0"))
        self.assertEqual((row["updateAvailable"], row["rollbackAvailable"]), (True, False))
        with self.assertRaises(ValueError):
            self.serve("Gallery-rollback-cinema.js")
        self.assertEqual(path.read_bytes(), old)

        self.fetch.side_effect = None
        self.artifact(zipped({"guide.zip": self.zip_bytes}))
        self.assertEqual(self.serve("Gallery-update-cinema.js"), CODE)
        self.assertTrue(self.index()[0]["rollbackAvailable"])

    def test_refused_rollback_keeps_the_current_guide(self):
        with self.assertRaises(ValueError):
            self.serve("Gallery-rollback-cinema.js")
        self.assertFalse(self.root.exists())
        path, _ = self.previous()
        self.target.write_bytes(CODE)
        path.write_bytes(b"damaged")
        for pinned in (True, False):
            if not pinned:
                del self.item["previousSha256"]
            with self.subTest(pinned=pinned), self.assertRaises(ValueError):
                self.serve("Gallery-rollback-cinema.js")
            self.assertFalse(self.index()[0]["rollbackAvailable"])
            self.assertEqual(self.serve("Gallery-cached-cinema.js"), CODE)
        self.fetch.assert_not_called()

    def test_failed_rollback_does_not_report_success(self):
        path, _ = self.previous()
        self.target.write_bytes(CODE)
        with patch.object(Path, "unlink", side_effect=PermissionError), self.assertRaises(PermissionError):
            self.serve("Gallery-rollback-cinema.js")
        self.assertTrue(path.exists())
        self.assertEqual(self.serve("Gallery-cached-cinema.js"), CODE)

    def test_update_rejects_external_asset_and_ambiguous_digest(self):
        path, old = self.previous()
        for change in ({"file": "https://example.invalid/other.zip"},
                       {"previousSha256": self.item["sha256"]}, {"api": 4}):
            with patch.dict(self.item, change), self.assertRaises(ValueError):
                self.serve("Gallery-update-cinema.js")
        self.assertEqual(path.read_bytes(), old)
        self.fetch.assert_not_called()

    def test_remove_is_scoped_offline_and_repeatable(self):
        path, _ = self.previous()
        self.target.write_bytes(CODE)
        other = self.root / (digest(b"other") + ".js")
        other.write_bytes(b"other")
        self.catalog["plugins"].append(dict(self.manifest, id="lab.uhf", name="UHF",
                                            sha256=digest(b"other")))
        for _ in range(2):
            self.assertEqual(self.serve("Gallery-remove-cinema.js"), b"export const removed = true;")
            self.assertFalse(self.index()[0]["installed"])
            self.assertFalse(path.exists())
            self.assertFalse(self.target.exists())
            self.assertEqual(self.serve("Gallery-cached-uhf.js"), b"other")
        self.fetch.assert_not_called()

    def test_unpinned_old_cache_cannot_authorize_update_or_restore(self):
        path, old = self.previous()
        del self.item["previousSha256"]
        for prefix in ("cached", "update"):
            with self.assertRaises(ValueError):
                self.serve(f"Gallery-{prefix}-cinema.js")
        self.serve("Gallery-remove-cinema.js")
        self.assertEqual(path.read_bytes(), old)
        self.fetch.assert_not_called()

    def test_update_cannot_publish_invalid_module_bytes(self):
        path, old = self.previous()
        for code in (b"\xff", b"x" * (gallery.MAX_BYTES + 1)):
            self.item["sha256"] = digest(code)
            manifest = dict(self.manifest, sha256=digest(code))
            self.package(zipped({"Plugin.js": code, "manifest.json": json.dumps(manifest)}))
            with self.assertRaises(ValueError):
                self.serve("Gallery-update-cinema.js")
            self.assertEqual(path.read_bytes(), old)
            self.assertEqual(list(self.root.iterdir()), [path])

    def test_remove_failure_does_not_report_success(self):
        path, old = self.previous()
        with patch.object(Path, "unlink", side_effect=PermissionError), self.assertRaises(PermissionError):
            self.serve("Gallery-remove-cinema.js")
        self.assertEqual(path.read_bytes(), old)
        self.fetch.assert_not_called()

    def test_unverified_previous_neither_restores_nor_updates(self):
        path, _ = self.previous()
        path.write_bytes(b"unknown")
        for prefix in ("cached", "update"):
            with self.assertRaises(ValueError):
                self.serve(f"Gallery-{prefix}-cinema.js")
        self.assertFalse(self.index()[0]["installed"])
        self.assertFalse(self.index()[0]["updateAvailable"])
        self.fetch.assert_not_called()

    def test_remove_never_follows_links_or_accepts_path_pins(self):
        path, old = self.previous()
        outside = self.data / "outside.js"
        outside.write_bytes(old)
        path.unlink()
        path.symlink_to(outside)
        self.serve("Gallery-remove-cinema.js")
        self.assertEqual(outside.read_bytes(), old)
        for key in ("sha256", "previousSha256"):
            with patch.dict(self.item, {key: "../../outside"}), self.assertRaises(ValueError):
                self.serve("Gallery-remove-cinema.js")
            self.assertEqual(outside.read_bytes(), old)
        self.fetch.assert_not_called()

    def test_parent_redirect_during_fetch_cannot_create_cache_elsewhere(self):
        outside = self.data / "outside"
        outside.mkdir()

        def redirect(*args, **kwargs):
            self.root.parent.symlink_to(outside)
            return self.fetch.return_value

        self.fetch.side_effect = redirect
        with self.assertRaises(ValueError):
            self.serve()
        self.assertEqual(list(outside.iterdir()), [])

    def test_unsafe_gallery_parent_rejects_mutations(self):
        outside = self.data / "outside"
        outside.mkdir()
        (self.data / "iptv-rs").symlink_to(outside)
        for name in (REQUEST, "Gallery-remove-cinema.js", "Gallery-update-cinema.js"):
            with self.assertRaises(ValueError):
                self.serve(name)
        self.assertEqual(list(outside.iterdir()), [])
        self.fetch.assert_not_called()

    def test_release_first_then_cache(self):
        self.publish()
        self.fetch.return_value = io.BytesIO(self.zip_bytes)
        self.assertEqual(self.serve(), CODE)
        self.assertEqual(self.serve(), CODE)
        self.fetch.assert_called_once_with(
            "https://github.com/teng-lin/patina-plugins/releases/download/"
            "guides-v0.2.0-alpha.1/guide.zip", timeout=6)
        self.assertTrue(self.fetch.return_value.closed)

    def test_release_unavailable_uses_pinned_artifact(self):
        self.publish()
        for failure in (TimeoutError(), urllib.error.URLError("unreachable"),
                        urllib.error.HTTPError(RELEASE, 404, "missing", {}, None),
                        urllib.error.HTTPError(RELEASE, 503, "offline", {}, None)):
            with self.subTest(failure=failure):
                self.package(self.zip_bytes)
                self.fetch.reset_mock()
                self.fetch.side_effect = [failure, self.fetch.return_value]
                self.assertEqual(gallery.download(self.item), CODE)
                self.assertEqual(self.fetch.call_args_list, [
                    call(RELEASE + "guide.zip", timeout=6), call(gallery.URL, timeout=20)])

    def test_release_unavailable_still_checks_artifact(self):
        self.publish()
        self.fetch.side_effect = [TimeoutError(), io.BytesIO(b"wrong artifact")]
        self.rejected(ValueError)
        self.assertEqual(self.fetch.call_count, 2)

    def test_release_bad_body_never_falls_back(self):
        self.publish()
        for body in (b"", self.zip_bytes[:-1], b"!" + self.zip_bytes[1:], self.zip_bytes + b"extra"):
            with self.subTest(length=len(body)):
                self.fetch.reset_mock()
                response = io.BytesIO(body)
                self.fetch.side_effect = [response, self.fetch.return_value]
                with patch.object(response, "read", wraps=response.read) as read:
                    self.rejected(ValueError)
                    read.assert_called_once_with(len(self.zip_bytes) + 1)
                self.fetch.assert_called_once()

    def test_release_interrupted_body_never_falls_back(self):
        self.publish()
        response = io.BytesIO()
        self.fetch.side_effect = [response, self.fetch.return_value]
        with patch.object(response, "read", side_effect=TimeoutError):
            self.rejected(TimeoutError)
        self.assertTrue(response.closed)
        self.fetch.assert_called_once()

    def test_release_bad_member_never_falls_back(self):
        self.publish()
        self.package(zipped({**self.members, "Plugin.js": CODE + b"changed"}))
        self.fetch.return_value = io.BytesIO(self.zip_bytes)
        self.rejected(ValueError)
        self.fetch.assert_called_once()

    def test_release_certificate_failure_is_terminal(self):
        self.publish()
        self.fetch.side_effect = urllib.error.URLError(ssl.SSLCertVerificationError())
        self.rejected(urllib.error.URLError)
        self.fetch.assert_called_once()

    def test_release_invalid_pin_never_fetches(self):
        self.publish()
        for change in ({"file": "../test.zip"}, {"bytes": gallery.MAX_BYTES + 1}):
            with patch.dict(self.item, change):
                self.rejected(ValueError)
        self.fetch.assert_not_called()

    def test_check_confirms_the_pinned_release_without_installing(self):
        self.item.update(version="0.2.0-alpha.1", previousSha256=digest(b"old"), previousVersion="0.1.0")
        published = {k: v for k, v in self.item.items() if not k.startswith("previous")}
        hidden = dict(published, id="lab.harbor")
        data = self.publish(plugins=[published, hidden])
        self.fetch.return_value = io.BytesIO(data)
        source = self.serve("Gallery-check.js")
        self.assertTrue(source.endswith(b'export const release = "0.2.0-alpha.1";'))
        self.fetch.assert_called_once_with(
            "https://github.com/teng-lin/patina-plugins/releases/download/"
            "guides-v0.2.0-alpha.1/guides.json", timeout=6)
        self.assertTrue(self.fetch.return_value.closed)
        self.assertFalse(self.root.exists())
        # The index stays offline, with or without a published release.
        self.assertEqual(self.serve("Gallery-index.js"), source)
        self.fetch.assert_called_once()

    def test_check_rejects_a_release_that_differs_from_the_embedded_pins(self):
        newer = dict(self.item, sha256=digest(b"newer"))
        extra = dict(self.item, id="lab.uhf")
        for changes in ({"plugins": [newer]}, {"plugins": []}, {"plugins": [self.item, extra]},
                        {"plugins": [self.item, newer]}, {"release": "guides-v0.3.0"},
                        {"sdk": "sha256:other"}, {"schema": 2},
                        {"plugins": [dict(self.item, version="9.0.0")]}):
            with self.subTest(changes=changes):
                self.fetch.return_value = io.BytesIO(self.publish(**changes))
                with self.assertRaises(ValueError):
                    self.serve("Gallery-check.js")
        self.assertEqual(self.fetch.call_count, 8)
        self.assertFalse(self.root.exists())

    def test_failed_check_never_affects_installed_guides(self):
        path, old = self.previous()
        data = self.publish()
        for reply, error in ((TimeoutError(), TimeoutError), (urllib.error.URLError("offline"), OSError),
                             (io.BytesIO(data[:-1]), ValueError), (io.BytesIO(data + b" "), ValueError),
                             (io.BytesIO(b"!" + data[1:]), ValueError)):
            self.fetch.side_effect = [reply]
            with self.subTest(reply=reply), self.assertRaises(error):
                self.serve("Gallery-check.js")
            self.assertEqual(self.serve("Gallery-cached-cinema.js"), old)
            self.assertTrue(self.index()[0]["updateAvailable"])
        self.assertEqual(list(self.root.iterdir()), [path])

    def test_check_reads_no_more_than_the_pinned_size(self):
        data = self.publish()
        response = io.BytesIO(data + b"x" * 100_000)
        self.fetch.return_value = response
        received = []

        def read1(size):
            received.append(io.BytesIO.read1(response, size))
            return received[-1]

        with patch.object(response, "read1", side_effect=read1), self.assertRaises(ValueError):
            self.serve("Gallery-check.js")
        self.assertEqual(sum(map(len, received)), len(data) + 1)

    def test_check_bounds_a_reply_that_keeps_trickling(self):
        data = self.publish()
        response = io.BytesIO(data)
        clock = iter(range(0, 1000, 5))
        self.fetch.return_value = response
        with patch.object(response, "read1", side_effect=lambda _: response.read(1)), \
                patch.object(gallery.time, "monotonic", side_effect=lambda: next(clock)), \
                self.assertRaises(TimeoutError):
            self.serve("Gallery-check.js")
        self.assertEqual(response.closed, True)
        self.assertEqual(next(clock), gallery.CATALOG_SECONDS + 5)

    def test_check_is_off_without_a_pin_and_refuses_a_moving_one(self):
        with self.assertRaises(ValueError):
            self.serve("Gallery-check.js")
        self.assertNotIn(b"release", self.serve("Gallery-index.js"))
        size, sha = self.publish_pin()
        for pin in (("latest", size, sha), ("main", size, sha), ("guides-v1", size, sha),
                    (TAG + "/../latest", size, sha), (TAG + "\n", size, sha),
                    (TAG, gallery.MAX_CATALOG + 1, sha), (TAG, 0, sha), (TAG, size, "")):
            gallery.CATALOG = pin
            for request in ("Gallery-check.js", REQUEST):
                with self.subTest(pin=pin, request=request), self.assertRaises(ValueError):
                    self.serve(request)
        self.fetch.assert_not_called()

    def publish_pin(self):
        self.publish()
        return gallery.CATALOG[1:]

    def test_shipped_pins_are_valid(self):
        # A malformed source pin would hide the whole gallery, even offline.
        module = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(module)
        module.release()
        catalog = json.loads(SCRIPT.with_name("gallery.json").read_bytes())
        for item in catalog["plugins"]:
            module.pins(item)
        for key in ("version", "previousVersion"):
            with self.subTest(key=key), self.assertRaises(ValueError):
                module.pins(dict(self.item, **{key: "latest"}))

    def test_outer_digest(self):
        gallery.ARTIFACT = digest(b"another artifact")
        self.rejected(ValueError)

    def test_archive_digest(self):
        self.item["archiveSha256"] = digest(b"another package")
        self.rejected(ValueError)

    def test_plugin_digest(self):
        self.package(zipped({**self.members, "Plugin.js": CODE + b"changed"}))
        self.rejected(ValueError)

    def test_corrupt_zip_member_crc(self):
        package = zipped(self.members, zipfile.ZIP_STORED)
        self.assertEqual(package.count(CODE), 1)
        self.package(package.replace(CODE, b"!" + CODE[1:]))
        self.rejected(zipfile.BadZipFile)

    def test_manifest_must_match_catalog_exactly(self):
        for change in ({"id": "lab.other"}, {"api": 4}, {"sha256": digest(b"other")},
                       {"extra": True}):
            with self.subTest(change=change):
                manifest = json.dumps({**self.manifest, **change})
                self.package(zipped({**self.members, "manifest.json": manifest}))
                self.rejected(ValueError)

    def test_missing_or_invalid_members(self):
        for name in self.members:
            with self.subTest(missing=name):
                members = self.members.copy()
                members.pop(name)
                self.package(zipped(members))
                self.rejected(KeyError)
        self.package(zipped({**self.members, "manifest.json": "{"}))
        self.rejected(ValueError)

    def test_malformed_archives_and_missing_package(self):
        self.artifact(b"invalid zip")
        self.rejected(zipfile.BadZipFile)
        self.artifact(zipped({"different.zip": zipped(self.members)}))
        self.rejected(KeyError)
        self.package(b"invalid zip")
        self.rejected(zipfile.BadZipFile)

    def test_download_read_is_bounded(self):
        with patch.object(gallery, "MAX_BYTES", 16):
            self.rejected(ValueError)

    def test_unknown_and_malformed_requests_never_fetch(self):
        for name in ("Gallery-missing.js", "Gallery-../cinema.js", "Gallery-cinemaXjs",
                     REQUEST + "\n", "Plugin.js", "Gallery-INDEX.js"):
            with self.subTest(name=name), self.assertRaises((ValueError, KeyError)):
                self.serve(name)
        self.fetch.assert_not_called()
        self.assertFalse(self.root.exists())

    def test_corrupt_cache_fails_offline_then_recovers(self):
        self.root.mkdir(parents=True)
        self.target.write_bytes(b"damaged")
        self.fetch.side_effect = TimeoutError
        with self.assertRaises(TimeoutError):
            self.serve()
        self.assertFalse(self.index()[0]["installed"])
        self.fetch.side_effect = None
        self.assertEqual(self.serve(), CODE)
        self.assertEqual(self.target.read_bytes(), CODE)
        self.assertTrue(self.index()[0]["installed"])

    def test_failed_publication_leaves_no_partial_install(self):
        with patch.object(Path, "replace", side_effect=PermissionError):
            self.rejected(PermissionError)
        self.assertFalse(self.index()[0]["installed"])

    def test_script_returns_only_verified_bytes_from_xdg_cache(self):
        self.root.mkdir(parents=True)
        self.target.write_bytes(CODE)
        output = io.BytesIO()
        self.fetch.side_effect = AssertionError("unexpected download")
        with patch.dict(os.environ, XDG_DATA_HOME=str(self.data)), \
                patch.object(sys, "argv", [str(SCRIPT), REQUEST, json.dumps(self.catalog)]), \
                patch.object(sys, "stdout") as stdout:
            stdout.buffer = output
            runpy.run_path(str(SCRIPT), run_name="__main__")
        self.assertEqual(output.getvalue(), CODE)
        self.fetch.assert_not_called()


if __name__ == "__main__":
    unittest.main()
