"""Run each desktop scenario in isolation, alternating the first engine."""
import os
import pathlib
import re
import statistics
import subprocess
import sys
import time

binary, bundle, count = sys.argv[1:]
cases = {
    "settings": "secondary_window_opens_settings_and_syncs_preferences_independently",
    "channels": "window_full_screen_resizing_and_display_scale_keep_the_stream_and_the_channel",
}
logs = pathlib.Path("target/pilot-results")
logs.mkdir(parents=True, exist_ok=True)
samples = {}
for cycle in range(int(count)):
    for case, name in cases.items():
        for mode in ("rust", "mixed")[::(-1) ** cycle]:
            env = os.environ.copy()
            env["PATINA_PILOT_CONTROL"] = "1"
            env.pop("PATINA_MIXED_BUNDLE", None)
            if mode == "mixed":
                env["PATINA_MIXED_BUNDLE"] = bundle
            path = logs / f"{cycle}-{case}-{mode}.log"
            with path.open("w") as output:
                start = time.monotonic()
                process = subprocess.Popen(
                    [binary, "--exact", "desktop_workflows::" + name,
                     "--nocapture", "--test-threads=1"],
                    stdout=output, stderr=subprocess.STDOUT, env=env,
                )
                _, status, usage = os.wait4(process.pid, 0)
                process.returncode = os.waitstatus_to_exitcode(status)
                elapsed = time.monotonic() - start
            text = path.read_text()
            values = {k: int(v) / 1000 for k, v in re.findall(r"PILOT (\w+) (\d+)", text)}
            expected = {"guide", "settings"} if case == "settings" else {"guide", "list", "wheel"}
            if status or set(values) != expected:
                raise SystemExit(f"failed or missing measurement in {path}")
            values["total_ms"] = elapsed * 1000
            values["peak_MiB"] = usage.ru_maxrss / (1024**2 if sys.platform == "darwin" else 1024)
            for key, value in values.items():
                samples.setdefault((case, key, mode), []).append(value)
            print(path, flush=True)
for name, data in sorted(samples.items()):
    print(*name, "median/min/max", *(round(x, 2) for x in (statistics.median(data), min(data), max(data))))
