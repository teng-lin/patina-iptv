"""Loopback-only generated live, catch-up and episode fixture."""
import argparse
from datetime import datetime, timezone
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
from pathlib import Path
import re
import time
from urllib.parse import parse_qs, urlsplit

from fixture import SECONDS


def playlist(start, stop, archive):
    if not 0 <= start < stop <= SECONDS:
        raise ValueError("Outside generated window")
    mode = "archive" if archive else "live"
    lines = ["#EXTM3U", "#EXT-X-VERSION:3", "#EXT-X-TARGETDURATION:1",
             f"#EXT-X-MEDIA-SEQUENCE:{start}"]
    for i in range(start, stop):
        lines.extend(["#EXTINF:1.000,", f"/{mode}/{i:03}.ts"])
    if archive:
        lines.append("#EXT-X-ENDLIST")
    return "\n".join(lines) + "\n"


def route(path, base, origin, now, archive):
    url = urlsplit(path)
    edge = now - origin
    if url.path == "/channels.m3u":
        source = base + "/archive/ch0/index.m3u8?utc={utc}&duration={duration}"
        attrs = f' catchup="default" catchup-days="1" catchup-source="{source}"' if archive else ""
        return (f'#EXTM3U url-tvg="{base}/guide.xml"\n#EXTINF:-1 tvg-id="clock"{attrs},'
                f'Generated Clock\n{base}/ch0/index.m3u8\n')
    if url.path == "/guide.xml":
        def utc(t):
            return datetime.fromtimestamp(t, timezone.utc).strftime("%Y%m%d%H%M%S +0000")
        return ('<tv><channel id="clock"><display-name>Generated Clock</display-name></channel>'
                f'<programme channel="clock" start="{utc(origin)}" stop="{utc(origin + SECONDS)}">'
                '<title>Generated Window</title></programme></tv>')
    if re.fullmatch(r"/ch[012]/index.m3u8", url.path):
        return playlist(edge - 8, edge, False)
    if archive and url.path == "/archive/ch0/index.m3u8":
        query = parse_qs(url.query)
        start = int(query["utc"][0]) - origin
        duration = int(query["duration"][0])
        return playlist(start, min(edge, start + duration), True)
    raise ValueError("No route or archive")


def byte_range(header, size):
    match = re.fullmatch(r"bytes=(\d+)-(\d*)", header)
    if not match:
        raise ValueError("Expected one explicit byte range")
    start = int(match[1])
    stop = min(size, int(match[2]) + 1) if match[2] else size
    if not 0 <= start < stop:
        raise ValueError("Invalid range")
    return start, stop


class Handler(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def do_HEAD(self):
        self.do_GET()

    def do_GET(self):
        server = self.server
        now = int(time.time())
        path = urlsplit(self.path).path
        segment = re.fullmatch(r"/(live|archive)/(\d{3})\.ts", path)
        episode = re.fullmatch(r"/series/generated-user/generated-pass/([12]0[1-4])\.mkv", path)
        if episode:
            data = (server.root / "episode.mkv").read_bytes()
            mime = "video/x-matroska"
        elif segment and (segment[1] == "live" or server.archive):
            if int(segment[2]) >= min(SECONDS, now - server.origin):
                return self.send_error(404)
            data = (server.root / (segment[2] + ".ts")).read_bytes()
            mime = "video/mp2t"
        else:
            try:
                data = route(self.path, server.base, server.origin, now, server.archive).encode()
            except (KeyError, ValueError):
                return self.send_error(404)
            mime = "application/xml" if path.endswith(".xml") else "application/vnd.apple.mpegurl"
        if "Range" in self.headers:
            try:
                start, stop = byte_range(self.headers["Range"], len(data))
            except ValueError:
                return self.send_error(416)
            self.send_response(206)
            self.send_header("Content-Range", f"bytes {start}-{stop - 1}/{len(data)}")
            data = data[start:stop]
        else:
            self.send_response(200)
        self.send_header("Accept-Ranges", "bytes")
        self.send_header("Cache-Control", "no-store")
        self.send_header("Content-Type", mime)
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        if self.command == "GET":
            self.wfile.write(data)
            print(json.dumps(dict(path=path, edge=now - server.origin)), flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    parser.add_argument("--no-archive", action="store_true")
    parser.add_argument("--port", type=int, default=0)
    args = parser.parse_args()
    with ThreadingHTTPServer(("127.0.0.1", args.port), Handler) as server:
        server.root = args.root
        server.archive = not args.no_archive
        server.origin = int(time.time()) - 65
        server.base = f"http://127.0.0.1:{server.server_port}"
        print(json.dumps(dict(base=server.base, origin=server.origin, archive=server.archive)), flush=True)
        server.serve_forever()
