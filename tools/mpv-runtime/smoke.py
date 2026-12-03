"""Exercise the exact Windows libmpv DLL with generated MPEG-TS and local HLS and DASH."""

import argparse
from concurrent.futures import ThreadPoolExecutor
import array
import ctypes as C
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


def check_live_dash(runtime, base, requests, ffmpeg, directory):
    """Exercise the served MPD across multiple real publication windows."""
    output = directory / "live"
    output.mkdir()
    command = [
        str(ffmpeg), "-hide_banner", "-loglevel", "error", "-nostdin",
        "-stream_loop", "-1", "-re", "-i", "../dash-source.mp4", "-t", "55",
        "-map", "0", "-c", "copy",
        "-f", "dash", "-seg_duration", "2", "-window_size", "8", "-extra_window_size", "10",
        "-adaptation_sets", "id=0,streams=v id=1,streams=a",
        "index.mpd",
    ]
    with tempfile.TemporaryFile() as encoder_errors:
        # FFmpeg's DASH muxer finds the output directory using '/', even
        # on Windows. Use a plain filename in the fixture directory.
        encoder = subprocess.Popen(command, cwd=output, stdout=subprocess.DEVNULL, stderr=encoder_errors)
        try:
            deadline = time.monotonic() + 20
            while len(list(output.glob("chunk-stream0-*.m4s"))) < 4:
                if time.monotonic() >= deadline or encoder.poll() is not None:
                    encoder_errors.seek(0)
                    raise RuntimeError("Rolling DASH encoder did not publish segments: " + encoder_errors.read(2048).decode())
                time.sleep(0.1)
            manifest = (output / "index.mpd").read_text()
            if 'type="dynamic"' not in manifest or 'minimumUpdatePeriod="PT2S"' not in manifest:
                raise RuntimeError("Unexpected rolling DASH fixture profile")
            minimum = time.monotonic()
            before = requests.count("/live/index.mpd")
            media = runtime.play(f"{base}/live/index.mpd", progress=30, timeout=45, relay_prefix=f"{base}/")
            seconds = time.monotonic() - minimum
            polls = requests.count("/live/index.mpd") - before
            if not 2 <= polls <= math.ceil(seconds / 2) + 2:
                raise RuntimeError(f"Rolling DASH fetched {polls} MPDs in {seconds:.1f} s")
            print(f"PASS live DASH: {media}, {polls} manifest requests in {seconds:.1f} s")
        finally:
            if encoder.poll() is None:
                encoder.terminate()
            encoder.wait(timeout=10)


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
            check_live_dash(runtime, base, requests, args.ffmpeg.resolve(), directory)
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
