"""Synthetic controls for checker and route logic. No player process."""
import array
from contextlib import redirect_stdout
import io
import json
import math
from pathlib import Path
import socket
import struct
import sys
import tempfile
from types import SimpleNamespace
import unittest
from unittest.mock import patch
import wave
import zlib

from check import check
from serve import Handler, byte_range, route


def png(n):
    def chunk(name, data):
        return struct.pack(">I", len(data)) + name + data + struct.pack(">I", zlib.crc32(name + data))

    pixels = bytearray(641 * 360)
    for bit in range(11):
        y = 144 if n & (1 << bit) else 180
        for row in range(y, y + 36):
            start = row * 641 + 57 + bit * 48
            pixels[start:start + 48] = b"\xff" * 48
    header = struct.pack(">IIBBBBB", 640, 360, 8, 0, 0, 0, 0)
    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", header) +
            chunk(b"IDAT", zlib.compress(pixels)) + chunk(b"IEND", b""))


def samples(path, hz):
    pcm = array.array("h", (int(1000 * math.sin(math.tau * hz * i / 8000)) for i in range(8000)))
    if sys.byteorder != "little":
        pcm.byteswap()
    with wave.open(str(path), "wb") as wav:
        wav.setparams((1, 2, 8000, 0, "NONE", ""))
        wav.writeframes(pcm.tobytes())


class Player(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)

    def observe(self, rank, frames, paths=(), archive=True, **fields):
        rows = []
        for i, n in enumerate(frames):
            path = self.root / f"{i}.png"
            path.write_bytes(png(n))
            rows.append(dict(png=path.name, **{k: v[i] for k, v in fields.items()}))
        log = [dict(origin=1000, archive=archive), *(dict(path=p) for p in paths)]
        (self.root / "requests").write_text("\n".join(map(json.dumps, log)))
        evidence = self.root / "observed.json"
        evidence.write_text(json.dumps(dict(captures=rows, requests="requests")))
        self.assertEqual(check(rank, evidence)["frames"], frames)

    def test_pause(self):
        fields = dict(at=[0, 1, 3, 3.3, 5.3], progress=[5, 6, 6, 6, 8],
                      icon=["pause", "play", "play", "pause", "pause"])
        self.observe(3, [100, 110, 110, 112, 132], **fields)
        with self.assertRaisesRegex(ValueError, "hold"):
            self.observe(3, [100, 110, 111, 112, 132], **fields)
        with self.assertRaisesRegex(ValueError, "jumped"):
            self.observe(3, [100, 110, 110, 150, 170], **fields)

    def test_tracks(self):
        paths = [f"/series/generated-user/generated-pass/{i}.mkv" for i in (101, 102)]
        for hz in (440, 880):
            samples(self.root / str(hz), hz)
        fields = dict(audio=["English", "Japanese", "Japanese", "English"],
                      subtitles=["Off", "English", "English", "Off"],
                      cue=[None, 8, 9, None], episode=[101, 101, 101, 102],
                      wav=["440", "880", None, "440"])
        self.observe(12, [30, 75, 85, 10], paths, **fields)
        fields["cue"][2] = 8
        with self.assertRaisesRegex(ValueError, "Stale"):
            self.observe(12, [30, 75, 85, 10], paths, **fields)
        fields["cue"][2] = 9
        fields["wav"][1] = "440"
        with self.assertRaisesRegex(ValueError, "880 Hz"):
            self.observe(12, [30, 75, 85, 10], paths, **fields)

    def test_seek(self):
        paths = ["/live/062.ts", "/archive/ch0/index.m3u8", "/archive/032.ts",
                 "/ch0/index.m3u8", "/live/069.ts"]
        fields = dict(live=[True, False, True], progress=[62, 32, 69], utc=[1065, 1067, 1072])
        self.observe(17, [620, 320, 690], paths, **fields)
        with self.assertRaisesRegex(ValueError, "No archive"):
            self.observe(17, [620, 320, 690], paths, archive=False, **fields)
        with self.assertRaisesRegex(ValueError, "GET /archive"):
            self.observe(17, [620, 320, 690], paths[:1] + paths[3:], **fields)
        with self.assertRaisesRegex(ValueError, "30 seconds"):
            self.observe(17, [620, 350, 690], paths, **fields)

    def test_http(self):
        server = SimpleNamespace(root=self.root, origin=1000, archive=True, base="http://127.0.0.1")
        (self.root / "episode.mkv").write_bytes(b"0123456789")
        (self.root / "032.ts").write_bytes(b"segment")
        log = io.StringIO()

        def request(path, extra=""):
            reader, writer = socket.socketpair()
            with reader, writer, redirect_stdout(log), patch("serve.time.time", return_value=1065):
                reader.settimeout(2)
                writer.settimeout(2)
                reader.sendall(f"GET {path} HTTP/1.0\r\n{extra}\r\n".encode())
                Handler(writer, ("127.0.0.1", 1), server)
                writer.shutdown(socket.SHUT_WR)
                with reader.makefile("rb") as response:
                    return response.read().split(b"\r\n\r\n", 1)

        header, data = request("/series/generated-user/generated-pass/101.mkv", "Range: bytes=3-6\r\n")
        self.assertIn(b"206 Partial Content", header)
        self.assertIn(b"Content-Range: bytes 3-6/10", header)
        self.assertEqual(data, b"3456")
        self.assertEqual(request("/archive/032.ts")[1], b"segment")
        self.assertEqual(json.loads(log.getvalue().splitlines()[-1])["path"], "/archive/032.ts")
        server.archive = False
        self.assertIn(b"404", request("/archive/032.ts")[0])
        self.assertIn(b"404", request("/episode.mkv")[0])

    def test_routes(self):
        def get(path, archive=True):
            return route(path, "http://127.0.0.1:1234", 1000, 1065, archive)
        path = "/archive/ch0/index.m3u8?utc=1032&duration=30"
        self.assertIn("catchup-source", get("/channels.m3u"))
        self.assertNotIn("catchup", get("/channels.m3u", False))
        self.assertIn("/live/064.ts", get("/ch0/index.m3u8"))
        self.assertNotIn("ENDLIST", get("/ch0/index.m3u8"))
        self.assertIn("/archive/032.ts", get(path))
        self.assertNotIn("/archive/062.ts", get(path))
        self.assertIn("ENDLIST", get(path))
        with self.assertRaises(ValueError):
            get(path, False)
        with self.assertRaises(ValueError):
            get("/archive/ch0/index.m3u8?utc=900&duration=120")
        self.assertEqual(byte_range("bytes=5-", 10), (5, 10))
        self.assertEqual(byte_range("bytes=2-6", 10), (2, 7))
        with self.assertRaises(ValueError):
            byte_range("bytes=10-", 10)


if __name__ == "__main__":
    unittest.main()
