"""Check observations from a single synthetic player journey."""
import argparse
import array
import json
import math
from pathlib import Path
import subprocess
import sys
import wave

from fixture import BITS, FPS, HEIGHT, SECONDS, WIDTH


def require(ok, message):
    if not ok:
        raise ValueError(message)


def frame_number(pixels):
    require(len(pixels) == WIDTH * HEIGHT, "Expected one grayscale frame")
    number = 0
    for i in range(BITS):
        x = 80 + 48 * i
        contrast = pixels[162 * WIDTH + x] - pixels[198 * WIDTH + x]
        require(abs(contrast) > 130, f"Unreadable frame bit {i}")
        if contrast > 0:
            number |= 1 << i
    require(number < FPS * SECONDS, "Frame outside fixture")
    return number


def frame(path):
    image = subprocess.run(["ffmpeg", "-nostdin", "-loglevel", "error", "-f", "image2pipe",
                            "-i", "pipe:0", "-vf", f"scale={WIDTH}:{HEIGHT}", "-frames:v", "1",
                            "-pix_fmt", "gray", "-f", "rawvideo", "pipe:1"],
                           input=path.read_bytes(), stdout=subprocess.PIPE, timeout=15, check=True)
    return frame_number(image.stdout)


def tone(path, frequency):
    with wave.open(str(path), "rb") as wav:
        rate = wav.getframerate()
        require(wav.getsampwidth() == 2 and wav.getnchannels() == 1 and rate >= 8000,
                "Expected mono PCM16 WAV")
        samples = array.array("h", wav.readframes(rate))
    if sys.byteorder != "little":
        samples.byteswap()
    n = len(samples)
    require(n >= rate // 2, "Need at least 0.5 seconds of captured audio")
    energy = sum(x * x for x in samples)
    require(energy > n * 16**2, "Silent audio")
    step = 2 * math.pi * frequency / rate
    real = sum(x * math.cos(i * step) for i, x in enumerate(samples))
    imag = sum(x * math.sin(i * step) for i, x in enumerate(samples))
    fraction = 2 * (real**2 + imag**2) / (n * energy)
    require(fraction > 0.8, f"Expected dominant {frequency} Hz, got {fraction:.1%} power")
    return round(fraction, 3)


def pause(rows, times):
    require(len(rows) == 5, "Need playing, paused, held, resumed, advancing")
    require([r["icon"] for r in rows] == ["pause", "play", "play", "pause", "pause"],
            "Wrong transport icon")
    clock = [r["at"] for r in rows]
    require(all(math.isfinite(t) for t in clock), "Invalid time")
    require(all(a < b for a, b in zip(clock, clock[1:])), "Capture order")
    require(clock[2] - clock[1] >= 1 and times[1] == times[2], "Picture did not hold")
    require(rows[1]["progress"] == rows[2]["progress"], "Progress moved during pause")
    require(rows[4]["progress"] > rows[3]["progress"], "Progress never resumed")
    require(0 < times[1] - times[0] <= clock[1] - clock[0] + 0.3, "No initial playback")
    require(0 <= times[3] - times[2] <= min(1, clock[3] - clock[2] + 0.3), "Resume jumped")
    require(times[4] - times[3] >= 1 and
            abs(times[4] - times[3] - (clock[4] - clock[3])) <= 0.4, "No continuous resume")
    offset = times[0] - rows[0]["progress"]
    for row, t in zip(rows, times):
        require(0 <= row["progress"] <= SECONDS and
                abs(t - row["progress"] - offset) < 1, "Scrubber drift")


def tracks(rows, times, paths, root):
    require(len(rows) == 4, "Need default, two selected cues and next episode")
    require([r["audio"] for r in rows] == ["English", "Japanese", "Japanese", "English"],
            "Audio menu mismatch")
    require([r["subtitles"] for r in rows] == ["Off", "English", "English", "Off"],
            "Subtitle menu mismatch")
    require(rows[0]["cue"] is None and rows[3]["cue"] is None, "Unexpected captions")
    require(times[0] < times[1] < times[2] and rows[1]["cue"] < rows[2]["cue"], "Stale cues")
    for i in (1, 2):
        require(-0.1 <= times[i] - (rows[i]["cue"] - 1) <= 1.1, "Cue out of sync")
    require(rows[0]["episode"] == rows[1]["episode"] == rows[2]["episode"] and
            rows[3]["episode"] == rows[2]["episode"] + 1, "No next episode")
    prefix = "/series/generated-user/generated-pass/"
    ordered(paths, [prefix + str(r["episode"]) + ".mkv" for r in (rows[0], rows[3])])
    return [tone(root / rows[i]["wav"], hz) for i, hz in [(0, 440), (1, 880), (3, 440)]]


def ordered(paths, expected):
    stream = iter(paths)
    for path in expected:
        require(path in stream, f"Missing or out-of-order GET {path}")


def seek(rows, times, log):
    require(log[0]["archive"] is True, "No archive advertised")
    require(len(rows) == 3, "Need live, rewound and Go Live")
    require(rows[0]["live"] is True and rows[1]["live"] is False and rows[2]["live"] is True,
            "Live indicator mismatch")
    require(abs(times[0] - times[1] - 30) <= 1, "Picture did not rewind 30 seconds")
    require(rows[0]["utc"] < rows[1]["utc"] < rows[2]["utc"], "Capture order")
    require(times[2] > times[0], "Go Live did not advance")
    for r, t in zip(rows, times):
        require(abs(t - r["progress"]) <= 1, "Scrubber disagrees with source")
    paths = [event["path"] for event in log[1:]]
    ordered(paths, [f"/live/{int(times[0]):03}.ts", "/archive/ch0/index.m3u8",
                    f"/archive/{int(times[1]):03}.ts", "/ch0/index.m3u8",
                    f"/live/{int(times[2]):03}.ts"])
    for i in [0, 2]:
        edge = rows[i]["utc"] - log[0]["origin"]
        require(0 <= edge - times[i] <= 8, "Outside live window")


def check(rank, evidence):
    root = evidence.parent
    data = json.loads(evidence.read_text())
    rows = data["captures"]
    frames = [frame(root / r["png"]) for r in rows]
    times = [n / FPS for n in frames]
    result = dict(rank=rank, frames=frames)
    if rank == 3:
        pause(rows, times)
    else:
        log = [json.loads(line) for line in (root / data["requests"]).read_text().splitlines()]
        require(bool(log), "Missing fixture log")
        if rank == 12:
            result["tone_power"] = tracks(rows, times, [e["path"] for e in log[1:]], root)
        else:
            seek(rows, times, log)
    return result


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("rank", type=int, choices=(3, 12, 17))
    parser.add_argument("evidence", type=Path)
    args = parser.parse_args()
    try:
        print(json.dumps(check(args.rank, args.evidence)))
    except (OSError, ValueError, TypeError, KeyError, IndexError, EOFError,
            wave.Error, subprocess.SubprocessError) as exc:
        raise SystemExit(f"Rank {args.rank} failed or unproven: {exc}")
