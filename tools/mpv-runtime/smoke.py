"""Exercise the exact Windows libmpv DLL with generated MPEG-TS and local HLS and DASH."""

import argparse
from concurrent.futures import ThreadPoolExecutor
import array
import ctypes as C
from datetime import datetime, timedelta, timezone
import functools
import hashlib
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
import math
from pathlib import Path
import subprocess
import sys
import tempfile
import threading
import time
import xml.etree.ElementTree as ET


WIDTH, HEIGHT, FPS, SECONDS = 160, 96, 25, 8


class RenderParam(C.Structure):
    _fields_ = [("type", C.c_int), ("data", C.c_void_p)]


class Event(C.Structure):
    _fields_ = [("event_id", C.c_int), ("error", C.c_int), ("reply_userdata", C.c_uint64), ("data", C.c_void_p)]


class EndFile(C.Structure):
    _fields_ = [("reason", C.c_int), ("error", C.c_int)]


def generate(ffmpeg, directory):
    video, audio = directory / "generated.rgb", directory / "generated.pcm"
    with video.open("wb") as stream:
        for frame in range(FPS * SECONDS):
            # Moving, colorful bands: no external fixture or encoder filter required.
            stream.write(bytes(channel for y in range(HEIGHT) for x in range(WIDTH)
                               for channel in ((x * 3 + frame * 9) % 256,
                                               (y * 5 + frame * 13) % 256,
                                               50 + (x + y + frame * 7) % 200)))
    samples = array.array("h", (int(5000 * math.sin(2 * math.pi * 440 * i / 48000))
                              for i in range(48000 * SECONDS)))
    if sys.byteorder != "little":
        samples.byteswap()
    audio.write_bytes(samples.tobytes())

    def run(arguments):
        result = subprocess.run([str(ffmpeg), "-hide_banner", "-loglevel", "error", "-nostdin", "-y", *arguments],
                                cwd=directory, capture_output=True, text=True, timeout=120)
        if result.returncode:
            raise RuntimeError(f"Synthetic ffmpeg generation failed: {result.stderr[-4000:]}")

    run(["-f", "rawvideo", "-pixel_format", "rgb24", "-video_size", f"{WIDTH}x{HEIGHT}",
         "-framerate", str(FPS), "-i", str(video), "-f", "s16le", "-ar", "48000", "-ac", "1", "-i", str(audio),
         "-t", str(SECONDS), "-c:v", "mpeg2video", "-pix_fmt", "yuv420p", "-g", str(FPS), "-bf", "0",
         "-c:a", "mp2", "-b:a", "128k", "-f", "mpegts", "generated.ts"])
    run(["-i", "generated.ts", "-map", "0", "-c", "copy", "-f", "hls", "-hls_time", "1",
         "-hls_list_size", "0", "-hls_playlist_type", "vod", "-hls_segment_filename", "segment-%03d.ts", "generated.m3u8"])
    if not (directory / "generated.m3u8").read_text().startswith("#EXTM3U"):
        raise RuntimeError("ffmpeg did not generate an HLS playlist")
    # The retained FFmpeg has a H.264 decoder but no software H.264 encoder.
    # Use generated color bands and create the AAC tone with that FFmpeg.
    run(["-i", str(Path(__file__).with_name("smoke-h264.mp4")), "-f", "s16le", "-ar", "48000",
         "-ac", "1", "-i", str(audio), "-c:v", "copy", "-c:a", "aac", "dash-source.mp4"])
    run(["-i", "dash-source.mp4", "-map", "0", "-c", "copy", "-f", "dash", "-seg_duration", "1",
         "-adaptation_sets", "id=0,streams=v id=1,streams=a", "generated.mpd"])


class Runtime:
    def __init__(self, path):
        self.dll = C.CDLL(str(path.resolve()))
        signatures = {
            "mpv_create": (C.c_void_p, []),
            "mpv_initialize": (C.c_int, [C.c_void_p]),
            "mpv_terminate_destroy": (None, [C.c_void_p]),
            "mpv_set_property_string": (C.c_int, [C.c_void_p, C.c_char_p, C.c_char_p]),
            "mpv_set_option_string": (C.c_int, [C.c_void_p, C.c_char_p, C.c_char_p]),
            "mpv_command": (C.c_int, [C.c_void_p, C.POINTER(C.c_char_p)]),
            "mpv_get_property": (C.c_int, [C.c_void_p, C.c_char_p, C.c_int, C.c_void_p]),
            "mpv_get_property_string": (C.c_void_p, [C.c_void_p, C.c_char_p]),
            "mpv_free": (None, [C.c_void_p]),
            "mpv_wait_event": (C.POINTER(Event), [C.c_void_p, C.c_double]),
            "mpv_render_context_create": (C.c_int, [C.POINTER(C.c_void_p), C.c_void_p, C.POINTER(RenderParam)]),
            "mpv_render_context_update": (C.c_uint64, [C.c_void_p]),
            "mpv_render_context_render": (C.c_int, [C.c_void_p, C.POINTER(RenderParam)]),
            "mpv_render_context_free": (None, [C.c_void_p]),
        }
        for name, (result, arguments) in signatures.items():
            function = getattr(self.dll, name)
            function.restype, function.argtypes = result, arguments

    @staticmethod
    def check(result, operation):
        if result < 0:
            raise RuntimeError(f"{operation} failed with libmpv error {result}")

    def text(self, handle, name):
        pointer = self.dll.mpv_get_property_string(handle, name.encode())
        if not pointer:
            return None
        try:
            return C.string_at(pointer).decode("utf-8", errors="replace")
        finally:
            self.dll.mpv_free(pointer)

    def position(self, handle):
        value = C.c_double()
        if self.dll.mpv_get_property(handle, b"time-pos", 5, C.byref(value)) < 0:
            return None
        return value.value

    def play(self, url, *, progress=1.0, timeout=30, relay_prefix=None, seek_to=None):
        handle, context = self.dll.mpv_create(), C.c_void_p()
        if not handle:
            raise RuntimeError("mpv_create returned null")
        try:
            options = {"config": "no", "load-scripts": "no", "input-default-bindings": "no",
                               "input-terminal": "no", "terminal": "no", "vo": "libmpv", "ao": "null",
                               "hwdec": "no", "idle": "yes", "keep-open": "yes", "audio-display": "no"}
            if relay_prefix:
                options.update({"demuxer": "lavf", "demuxer-lavf-propagate-opts": "yes",
                                "demuxer-lavf-o": f"patina_http_prefix={relay_prefix}",
                                "stream-lavf-o": f"patina_http_prefix={relay_prefix}"})
            for key, value in options.items():
                result = self.dll.mpv_set_option_string(handle, key.encode(), value.encode())
                # Builds without Lua/JavaScript expose no load-scripts option.
                if key != 'load-scripts' or result != -5:
                    self.check(result, key)
            self.check(self.dll.mpv_initialize(handle), "initialize")
            api = C.create_string_buffer(b"sw")
            parameters = (RenderParam * 2)(RenderParam(1, C.cast(api, C.c_void_p)), RenderParam(0, None))
            self.check(self.dll.mpv_render_context_create(C.byref(context), handle, parameters), "software render context")
            arguments = (C.c_char_p * 4)(b"loadfile", url.encode(), b"replace", None)
            self.check(self.dll.mpv_command(handle, arguments), "load synthetic media")
            stride = C.c_size_t((WIDTH * 4 + 63) & ~63)
            memory = C.create_string_buffer(stride.value * HEIGHT + 63)
            pixels = (C.addressof(memory) + 63) & ~63
            dimensions = (C.c_int * 2)(WIDTH, HEIGHT)
            format_name = C.create_string_buffer(b"bgr0")
            block = C.c_int(0)
            render = (RenderParam * 6)(
                RenderParam(17, C.cast(dimensions, C.c_void_p)),
                RenderParam(18, C.cast(format_name, C.c_void_p)),
                RenderParam(19, C.cast(C.byref(stride), C.c_void_p)),
                RenderParam(20, pixels), RenderParam(12, C.cast(C.byref(block), C.c_void_p)), RenderParam(0, None))
            positions, frames, tracks = [], set(), set()
            deadline = time.monotonic() + timeout
            seeking = False
            saw_seek = False
            while time.monotonic() < deadline:
                while True:
                    event = self.dll.mpv_wait_event(handle, 0).contents
                    if event.event_id == 0:
                        break
                    if event.error < 0:
                        raise RuntimeError(f"libmpv event failed: {event.error}")
                    if seeking and event.event_id == 20:
                        saw_seek = True
                    if seeking and saw_seek and event.event_id == 21:
                        position = self.position(handle)
                        if position is None or abs(position - seek_to) > 0.15:
                            raise RuntimeError(f"DASH seek landed at {position}, expected {seek_to}")
                        self.check(self.dll.mpv_set_property_string(handle, b"pause", b"no"), "resume after seek")
                        seeking = False
                        seek_to = None
                        frames.clear()
                    if event.event_id == 7 and event.data:
                        ending = C.cast(event.data, C.POINTER(EndFile)).contents
                        if ending.error < 0:
                            raise RuntimeError(f"Synthetic playback failed: {ending.error}")
                if self.dll.mpv_render_context_update(context) & 1:
                    self.check(self.dll.mpv_render_context_render(context, render), "software frame render")
                    frame = C.string_at(pixels, stride.value * HEIGHT)
                    # Ignore the unused fourth byte of each bgr0 pixel.
                    if max(frame[0::4]) > 20 or max(frame[1::4]) > 20 or max(frame[2::4]) > 20:
                        frames.add(hashlib.sha256(frame[0::4] + frame[1::4] + frame[2::4]).hexdigest())
                position = self.position(handle)
                if position is not None:
                    if seek_to is not None:
                        if not seeking and frames:
                            self.check(self.dll.mpv_set_property_string(handle, b"pause", b"yes"), "pause before seek")
                            seek = (C.c_char_p * 4)(b"seek", str(seek_to).encode(), b"absolute+exact", None)
                            self.check(self.dll.mpv_command(handle, seek), "seek in synthetic media")
                            seeking = True
                    else:
                        positions.append(position)
                count = self.text(handle, "track-list/count")
                if count:
                    tracks = {self.text(handle, f"track-list/{index}/type") for index in range(int(count))}
                audio_ready = self.text(handle, "audio-params/samplerate") == "48000"
                if len(frames) >= 3 and positions and max(positions) - min(positions) >= progress and {"audio", "video"} <= tracks and audio_ready:
                    return {"distinct_nonblack_frames": len(frames), "advanced_seconds": round(max(positions) - min(positions), 2), "tracks": sorted(tracks)}
                time.sleep(0.01)
            raise RuntimeError(f"Playback did not produce advancing video/audio: frames={len(frames)}, positions={positions[-3:]}, tracks={tracks}")
        finally:
            if context:
                self.dll.mpv_render_context_free(context)
            self.dll.mpv_terminate_destroy(handle)


def check_dash(runtime, base, requests):
    # Multiple mpv handles share libxml2's process-wide state.
    with ThreadPoolExecutor(max_workers=2) as players:
        tasks = [players.submit(runtime.play, f"{base}/generated.mpd", relay_prefix=f"{base}/") for _ in range(2)]
        results = [task.result() for task in tasks]
    seek_result = runtime.play(f"{base}/generated.mpd", relay_prefix=f"{base}/", seek_to=4)
    if requests.count("/generated.mpd") < 2 or not any(path.endswith(".m4s") for path in requests):
        raise RuntimeError("DASH playback did not request its manifest and segments")
    print(f"PASS concurrent generated.mpd: {results}, seek: {seek_result}")


def check_live_dash(runtime, ffmpeg, directory):
    """Serve a rotating MPD over pre-encoded media, with a real live clock."""
    output = directory / "live"
    output.mkdir()
    command = [
        str(ffmpeg), "-hide_banner", "-loglevel", "error", "-nostdin",
        "-stream_loop", "-1", "-i", "../dash-source.mp4", "-t", "56",
        "-map", "0", "-c", "copy", "-f", "dash", "-seg_duration", "2",
        "-adaptation_sets", "id=0,streams=v id=1,streams=a", "source.mpd",
    ]
    generated = subprocess.run(command, cwd=output, capture_output=True, text=True, timeout=60)
    if generated.returncode:
        raise RuntimeError("Synthetic live DASH encoding failed: " + generated.stderr[-4000:])

    # Pre-encode so HTTP cannot race the encoder replacing an open manifest
    # on Windows. The server still advertises only a moving media window.
    namespace = "urn:mpeg:dash:schema:mpd:2011"
    ET.register_namespace("", namespace)
    tag = "{" + namespace + "}"
    tree = ET.parse(output / "source.mpd").getroot()
    templates = tree.findall(".//" + tag + "SegmentTemplate")
    if len(templates) != 2:
        raise RuntimeError("Synthetic live DASH lacks separate audio and video templates")
    streams = []
    for template in templates:
        timeline = template.find(tag + "SegmentTimeline")
        if timeline is None:
            raise RuntimeError("Synthetic live DASH lacks a segment timeline")
        points, current = [], 0
        for segment in timeline:
            current = int(segment.get("t", current))
            duration = int(segment.attrib["d"])
            for _ in range(int(segment.get("r", "0")) + 1):
                points.append((current, duration))
                current += duration
        streams.append((int(template.attrib["timescale"]), int(template.get("startNumber", "1")), points))
    tree.attrib.pop("mediaPresentationDuration", None)
    tree.set("type", "dynamic")
    tree.set("minimumUpdatePeriod", "PT2S")
    tree.set("timeShiftBufferDepth", "PT16S")
    start_offset = 9
    epoch = datetime.now(timezone.utc) - timedelta(seconds=start_offset)
    tree.set("availabilityStartTime", epoch.isoformat(timespec="seconds"))
    source = ET.tostring(tree, encoding="utf-8")
    start_time = time.monotonic() - start_offset
    requests = []

    def snapshot():
        mpd = ET.fromstring(source)
        elapsed = time.monotonic() - start_time
        for template, (scale, first_number, points) in zip(mpd.findall(".//" + tag + "SegmentTemplate"), streams):
            end = sum((position + length) <= elapsed * scale for position, length in points)
            first = max(0, end - 8)
            template.set("startNumber", str(first_number + first))
            timeline = template.find(tag + "SegmentTimeline")
            timeline.clear()
            for position, length in points[first:end]:
                ET.SubElement(timeline, tag + "S", t=str(position), d=str(length))
        return ET.tostring(mpd, encoding="utf-8", xml_declaration=True)

    class LiveHandler(SimpleHTTPRequestHandler):
        def do_GET(self):
            requests.append(self.path)
            if self.path == "/index.mpd":
                body = snapshot()
                self.send_response(200)
                self.send_header("Content-Type", "application/dash+xml")
                self.send_header("Content-Length", str(len(body)))
                self.end_headers()
                self.wfile.write(body)
            else:
                super().do_GET()

        def log_message(self, *_):
            pass

    server = ThreadingHTTPServer(("127.0.0.1", 0), functools.partial(LiveHandler, directory=str(output)))
    thread = threading.Thread(target=server.serve_forever, daemon=True)
    thread.start()
    started = time.monotonic()
    try:
        base = f"http://127.0.0.1:{server.server_port}"
        media = runtime.play(f"{base}/index.mpd", progress=30, timeout=45, relay_prefix=f"{base}/")
        seconds = time.monotonic() - started
        polls = requests.count("/index.mpd")
        if not 2 <= polls <= math.ceil(seconds / 2) + 2:
            raise RuntimeError(f"Rolling DASH fetched {polls} MPDs in {seconds:.1f} s")
        print(f"PASS live DASH: {media}, {polls} manifest requests in {seconds:.1f} s")
    except RuntimeError as error:
        raise RuntimeError(f"{error}; last synthetic requests: {requests[-18:]}") from error
    finally:
        server.shutdown()
        server.server_close()
        thread.join(timeout=5)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--dll", type=Path, required=True)
    parser.add_argument("--ffmpeg", type=Path, required=True)
    args = parser.parse_args()
    if sys.platform != "win32":
        raise RuntimeError("This smoke test loads the Windows DLL and must run on Windows")
    runtime = Runtime(args.dll)
    with tempfile.TemporaryDirectory(prefix="patina-synthetic-mpv-") as temporary:
        directory = Path(temporary)
        generate(args.ffmpeg.resolve(), directory)
        requests = []

        class Handler(SimpleHTTPRequestHandler):
            def do_GET(self):
                requests.append(self.path)
                super().do_GET()

            def log_message(self, *_):
                pass

        server = ThreadingHTTPServer(("127.0.0.1", 0), functools.partial(Handler, directory=str(directory)))
        thread = threading.Thread(target=server.serve_forever, daemon=True)
        thread.start()
        try:
            base = f"http://127.0.0.1:{server.server_port}"
            for filename in ("generated.ts", "generated.m3u8"):
                result = runtime.play(f"{base}/{filename}")
                print(f"PASS {filename}: {result}")
            if "/generated.m3u8" not in requests or not any(path.startswith("/segment-") for path in requests):
                raise RuntimeError("HLS playback did not request its playlist and segments")
            check_dash(runtime, base, requests)
            check_live_dash(runtime, args.ffmpeg.resolve(), directory)
        finally:
            server.shutdown()
            server.server_close()
            thread.join(timeout=5)


if __name__ == "__main__":
    try:
        main()
    except Exception as error:
        print(f"FAIL: {error}", file=sys.stderr)
        sys.exit(1)
