"""Serve an invented playlist and schedule to this computer, for trying a guide in the app."""
import contextlib
from datetime import datetime, timedelta, timezone
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import threading

NAMES = ("Cedar", "Glasshouse", "Summit", "Kite", "Tidal", "Orbit", "Meridian")
SHOWS = ("Open Water", "Workshop", "Night Train", "City Finals", "The Long Road Home", "Deep Field")
CHANNELS = 24


def playlist():
    # Patina refuses private addresses inside a playlist. The schedule link is given
    # separately, and .test names never lead anywhere.
    lines = ["#EXTM3U"]
    for n in range(CHANNELS):
        group = "Made-up A" if n < CHANNELS // 2 else "Made-up B"
        lines += [f'#EXTINF:-1 tvg-id="made-up-{n}" group-title="{group}",{NAMES[n % len(NAMES)]} {n + 1}',
                  f"https://stream.example.test/{n}.m3u8"]
    return "\n".join(lines) + "\n"


def schedule(now):
    start = now.astimezone(timezone.utc).replace(minute=0, second=0, microsecond=0) - timedelta(hours=2)
    channels = [f'<channel id="made-up-{n}"><display-name>{NAMES[n % len(NAMES)]} {n + 1}</display-name></channel>'
                for n in range(CHANNELS)]
    programmes = []
    for n in range(CHANNELS):
        length = timedelta(minutes=(30, 60, 90)[n % 3])
        at, count = start, 0
        while at < start + timedelta(hours=26):
            programmes.append(f'<programme channel="made-up-{n}" start="{at:%Y%m%d%H%M%S} +0000" '
                              f'stop="{at + length:%Y%m%d%H%M%S} +0000"><title>{SHOWS[(n + count) % len(SHOWS)]}'
                              "</title></programme>")
            at, count = at + length, count + 1
    return '<?xml version="1.0" encoding="UTF-8"?>\n<tv>' + "".join(channels + programmes) + "</tv>\n"


@contextlib.contextmanager
def serve(now=None):
    """Yield the playlist and schedule links. Only this computer can open it, and only while this runs."""
    pages = {}

    class Handler(BaseHTTPRequestHandler):
        def do_GET(self):
            body = pages.get(self.path)
            self.send_response(200 if body else 404)
            self.send_header("Content-Length", str(len(body or b"")))
            self.end_headers()
            self.wfile.write(body or b"")

        def log_message(self, *args):
            pass

    with ThreadingHTTPServer(("127.0.0.1", 0), Handler) as server:
        base = f"http://127.0.0.1:{server.server_port}"
        pages["/tv.m3u"] = playlist().encode()
        pages["/schedule.xml"] = schedule(now or datetime.now(timezone.utc)).encode()
        thread = threading.Thread(target=server.serve_forever, daemon=True)
        thread.start()
        try:
            yield base + "/tv.m3u", base + "/schedule.xml"
        finally:
            server.shutdown()
            thread.join()
