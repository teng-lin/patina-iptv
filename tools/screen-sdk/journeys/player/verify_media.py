"""Optional owner-run codec preflight. Decodes only the generated fixture."""
import argparse
import json
from pathlib import Path
import subprocess
import tempfile

from check import frame, require, tone
from fixture import FPS, SECONDS


def verify(root):
    with tempfile.TemporaryDirectory() as tmp:
        def decode(name, second, *args):
            seek = ["-ss", str(second)] if second else []
            subprocess.run(["ffmpeg", "-nostdin", "-loglevel", "error", "-y",
                            *seek, "-i", root / name, *args],
                           cwd=tmp, timeout=20, check=True)

        png = Path(tmp) / "probe.png"
        wav = Path(tmp) / "probe.wav"
        results = {}
        for name, second, expected in [("episode.mkv", 62, 62), ("episode.mkv", 32, 32),
                                       ("032.ts", 0, 32), ("062.ts", 0, 62)]:
            decode(name, second, "-frames:v", "1", png)
            n = frame(png)
            require(abs(n - expected * FPS) <= 1, f"Wrong source frame {n} for {name}")
            results[f"{name}@{second}"] = n
        for i, hz in enumerate([440, 880]):
            decode("episode.mkv", 10, "-map", f"0:a:{i}", "-t", "1", "-ac", "1", wav)
            results[f"{hz}Hz"] = tone(wav, hz)
        cues = Path(tmp) / "probe.srt"
        decode("episode.mkv", 0, "-map", "0:s:0", cues)
        require(cues.read_text().splitlines()[2::4] ==
                [f"English dialogue {i}" for i in range(1, SECONDS + 1)], "Unexpected cues")
        print(json.dumps(results))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    verify(parser.parse_args().root.resolve())
