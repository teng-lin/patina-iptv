"""Build synthetic player media. No player or account is required."""
import argparse
from pathlib import Path
import subprocess

SECONDS = 180
FPS = 10
WIDTH = 640
HEIGHT = 360
BITS = 11


def stamp(t):
    return f"00:{t // 60:02}:{t % 60:02}"


def video():
    # High-contrast bars encode the source frame and its complement. Keep the
    # centre strip clear of transport chrome and subtitles.
    filters = [f"color=c=0x233c58:s={WIDTH}x{HEIGHT}:r={FPS}:d={SECONDS}"]
    for bit in range(BITS):
        value = f"mod(floor(n/{2**bit}),2)"
        for y, enabled in [(144, value), (180, f"1-{value}")]:
            box = f"drawbox=x={56 + 48 * bit}:y={y}:w=48:h=36"
            filters += [box + ":c=black:t=fill", box + f":c=white:t=fill:enable='{enabled}'"]
    return ",".join(filters)


def build(out):
    out.mkdir()
    cues = "".join(f"{i + 1}\n{stamp(i)},000 --> {stamp(i)},999\nEnglish dialogue {i + 1}\n\n"
                   for i in range(SECONDS))
    (out / "cues.srt").write_text(cues)

    def encode(*args):
        subprocess.run(["ffmpeg", "-nostdin", "-loglevel", "error", "-n", *args],
                       cwd=out, check=True, timeout=120)

    encode("-f", "lavfi", "-i", video(),
           "-f", "lavfi", "-i", f"sine=frequency=440:duration={SECONDS}",
           "-f", "lavfi", "-i", f"sine=frequency=880:duration={SECONDS}",
           "-i", "cues.srt", "-map", "0:v", "-map", "1:a", "-map", "2:a", "-map", "3:s",
           "-c:v", "libx264", "-threads", "2", "-preset", "ultrafast", "-g", str(FPS),
           "-sc_threshold", "0", "-c:a", "aac", "-b:a", "64k", "-c:s", "srt",
           "-metadata:s:a:0", "language=eng", "-metadata:s:a:0", "title=English",
           "-metadata:s:a:1", "language=jpn", "-metadata:s:a:1", "title=Japanese",
           "-metadata:s:s:0", "language=eng", "-metadata:s:s:0", "title=English",
           "-disposition:a:0", "default", "-disposition:a:1", "0", "-disposition:s:0", "0",
           "-fflags", "+bitexact", "episode.mkv")
    encode("-i", "episode.mkv", "-map", "0:v", "-map", "0:a:0", "-c", "copy",
           "-f", "hls", "-hls_time", "1", "-hls_list_size", "0",
           "-hls_segment_filename", "%03d.ts", "all.m3u8")
    if sorted(out.glob("*.ts")) != [out / f"{i:03}.ts" for i in range(SECONDS)]:
        raise ValueError("Expected one segment per second")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("out", type=Path)
    build(parser.parse_args().out)
