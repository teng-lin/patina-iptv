#!/usr/bin/env python3
"""Checks how tools/performance/android-cadence.py reads what
tools/perf-android-cadence.sh collects: merged latency polls and their
coverage, the presented-gap histogram, the active display mode, queued
frames, the codec's drop warnings and the PatinaVideo counters."""

import importlib.util
import os
from pathlib import Path
import subprocess
import tempfile
import unittest

spec = importlib.util.spec_from_file_location(
    "android_cadence", Path(__file__).resolve().parents[1] / "performance" / "android-cadence.py"
)
cadence = importlib.util.module_from_spec(spec)
spec.loader.exec_module(cadence)

PERIOD = 33_366_666  # 29.97 Hz
START = 1_000_000_000_000


def presents(count, every=1, first=START):
    """`count` frames presented one each `every` refreshes."""
    return [first + i * every * PERIOD for i in range(count)]


def latency(times, polls_at, ring=128, pending_last=False):
    """The latency polls a device would print for frames presented at
    `times`, polled at `polls_at`: each holds the newest `ring` frames
    presented by then (zero rows first while it is not full)."""
    out = []
    for at in polls_at:
        shown = [t for t in times if t <= at][-ring:]
        rows = ["0\t0\t0"] * (ring - len(shown))
        for i, t in enumerate(shown):
            actual = cadence.PENDING if pending_last and i == len(shown) - 1 else t
            rows.append(f"{t - 5_000_000}\t{actual}\t{t - 20_000_000}")
        out += [f"@ {at}", str(PERIOD)] + rows
    return "\n".join(out) + "\n"


MODE = ("    mActiveSfDisplayMode=DisplayMode{{id={id}, width=3840, height=2160, xDpi=80.608, yDpi=80.682, "
        "refreshRate={hz}, appVsyncOffsetNanos=1000000, presentationDeadlineNanos=33366666, "
        "supportedHdrTypes=[], group=10}}\n")


def measure(text):
    merged, uncovered, window = cadence.presented(cadence.polls(text))
    return merged, uncovered, window, cadence.cadence(merged, uncovered, PERIOD, window)


def every_half_second(first_s, last_s):
    return [START + round(k * 500_000_000) for k in range(2 * first_s, 2 * last_s + 1)]


class Display(unittest.TestCase):
    def test_the_active_mode_before_and_after_android_15(self):
        self.assertEqual(cadence.display_mode(MODE.format(id=299, hz="29.97003")), (299, 3840, 2160, 29.97003))
        api36 = ("    mActiveSfDisplayMode=DisplayMode{id=0, width=1920, height=1080, xDpi=320.0, yDpi=320.0, "
                 "peakRefreshRate=59.94006, vsyncRate=119.88012, appVsyncOffsetNanos=1000000, "
                 "presentationDeadlineNanos=16666666, supportedHdrTypes=[], group=0}\n")
        self.assertEqual(cadence.display_mode(api36), (0, 1920, 1080, 59.94006))


class Latency(unittest.TestCase):
    def test_overlapping_polls_cover_the_run_and_count_each_frame_once(self):
        times = presents(600)  # 20 s at 29.97 Hz, every refresh
        merged, uncovered, window, result = measure(latency(times, every_half_second(1, 20)))
        self.assertEqual(merged, [t for t in times if window[0] < t <= window[1]])
        self.assertEqual(uncovered, [])
        self.assertEqual(result["coverage"], 1.0)
        self.assertEqual(result["gaps_refreshes"], {1: len(merged) - 1})
        self.assertAlmostEqual(result["presented_per_s"], 29.97, delta=0.1)

    def test_what_the_first_poll_holds_is_history(self):
        # The stream stopped before the polling: the ring's frames are old,
        # and nothing was presented in the 60 s polled.
        merged, uncovered, window, result = measure(latency(presents(100), every_half_second(4, 64)))
        self.assertEqual((merged, uncovered), ([], []))
        self.assertEqual((result["coverage"], result["presented_per_s"], result["span_s"]), (1.0, 0.0, 60.0))
        self.assertEqual(result["longest_wait_s"], 60.0)

    def test_a_stream_stalled_when_the_polling_starts_is_counted_when_it_resumes(self):
        # Frames up to 3.3 s, a stall, then 30 frames from 10 s.
        times = presents(100) + presents(30, first=START + 10_000_000_000)
        polls_at = every_half_second(5, 15)
        text = latency(times, polls_at)
        marks = (f"{(START + 4_900_000_000) / 1e9:.3f}  1  1 I PatinaCadence: cadence-1 start\n"
                 f"{(START + 15_100_000_000) / 1e9:.3f}  1  1 I PatinaCadence: cadence-1 end\n")
        window = cadence.window_of(marks)
        self.assertEqual(window, (START + 4_900_000_000, START + 15_100_000_000))
        merged, uncovered, _ = cadence.presented(cadence.polls(text), window)
        self.assertEqual(merged, times[100:])
        result = cadence.cadence(merged, uncovered, PERIOD, window)
        self.assertEqual(result["coverage"], 1.0)
        self.assertAlmostEqual(result["longest_wait_s"], 5.1, places=2)
        self.assertAlmostEqual(result["presented_per_s"], 30 / 10.2, places=3)

    def test_polls_too_far_apart_leave_a_gap_out(self):
        times = presents(1200)  # 40 s
        # A 128-frame ring holds 4.3 s; a 10 s pause between polls loses frames.
        merged, uncovered, _, result = measure(latency(times, every_half_second(1, 10) + every_half_second(20, 39)))
        self.assertEqual(len(uncovered), 1)
        self.assertLess(result["coverage"], 0.95)
        self.assertGreater(result["coverage"], 0.6)
        # The lost stretch is no gap of the stream.
        self.assertEqual(set(result["gaps_refreshes"]), {1})
        self.assertAlmostEqual(result["presented_per_s"], 29.97, delta=0.3)

    def test_a_pending_present_is_taken_from_the_next_poll(self):
        times = presents(100)
        text = latency(times, [START + 2_000_000_000], pending_last=True) + latency(times, [START + 3_400_000_000])
        merged, _, window, _ = measure(text)
        self.assertEqual(merged, [t for t in times if window[0] < t <= window[1]])
        self.assertIn(times[60], merged, "the frame pending in the first poll")

    def test_a_lost_stretch_after_a_pending_present_is_still_uncovered(self):
        times = presents(1200)
        # The first poll's newest present is still pending, and the next poll
        # comes after the ring has rolled over.
        text = latency(times, [START + 5_000_000_000], pending_last=True) + latency(times, [START + 30_000_000_000])
        _, uncovered, _, result = measure(text)
        self.assertEqual(len(uncovered), 1)
        self.assertLess(result["coverage"], 0.5)
        self.assertEqual(set(result["gaps_refreshes"]), {1})

    def test_a_gap_whose_end_is_still_pending_waits_for_it(self):
        times = presents(1200)
        text = (latency(times, [START + 5_000_000_000]) + latency(times[:900], [START + 30_000_000_000], ring=1, pending_last=True)
                + latency(times, [START + 30_400_000_000]))
        _, uncovered, _, result = measure(text)
        self.assertEqual(len(uncovered), 1)
        self.assertLess(result["coverage"], 0.2)

    def test_every_other_refresh_and_a_dropped_frame(self):
        times = presents(100, every=2)
        del times[50]
        _, _, _, result = measure(latency(times, every_half_second(1, 7)))
        self.assertEqual(result["gaps_refreshes"], {2: sum(result["gaps_refreshes"].values()) - 1, 4: 1})


class Collected(unittest.TestCase):
    def test_probe_selects_the_oldest_video_layer_with_or_without_a_display_suffix(self):
        package = "com.hantekllc.iptvrs.validation"
        old = f"SurfaceView[{package}/.TvActivity](BLAST)#9"
        new = f"a0 SurfaceView[{package}/.TvActivity]@0(BLAST)#9"
        script = Path(__file__).resolve().parents[1] / "perf-android-cadence.sh"
        for layer in [old, f"RequestedLayerState{{{new} parentId=8}}"]:
            with self.subTest(layer=layer), tempfile.TemporaryDirectory() as directory:
                root = Path(directory)
                adb = root / "platform-tools" / "adb"
                adb.parent.mkdir()
                adb.write_text(
                    "#!/bin/sh\n"
                    'case "$*" in\n'
                    "  *'shell pidof '*) echo 4242 ;;\n"
                    "  *'SurfaceFlinger --list'*) cat \"$ANDROID_HOME/layers.txt\" ;;\n"
                    "  *'shell date '*) echo 1000000000 ;;\n"
                    "esac\n"
                )
                adb.chmod(0o755)
                (root / "layers.txt").write_text(
                    f"SurfaceView[{package}/.TvActivity](BLAST)#10\n{layer}\n"
                    f"SurfaceView[{package}.other/.TvActivity]@0(BLAST)#1\n"
                )
                subprocess.run(
                    ["bash", str(script), "fixture", "--seconds", "1", "--out", str(root / "out")],
                    env={**os.environ, "ANDROID_HOME": str(root)}, capture_output=True, check=True, timeout=10,
                )
                run = (root / "out" / "run.txt").read_text()
                self.assertIn(f"layer={old if layer == old else new}\n", run)
                self.assertIn("layers=2\n", run)

    def test_a_run_directory(self):
        with tempfile.TemporaryDirectory() as directory:
            d = Path(directory)
            end = START + 20_000_000_000
            (d / "run.txt").write_text(f"package=com.hantekllc.iptvrs.validation\npid=4242\n"
                                       f"layer=SurfaceView[x/y](BLAST)#9\nstart={START}\nend={end}\n")
            (d / "display-start.txt").write_text(MODE.format(id=299, hz="29.97003"))
            (d / "display-end.txt").write_text(MODE.format(id=301, hz="59.94006"))
            times = presents(600)
            (d / "latency.txt").write_text(latency(times, [START + k * 500_000_000 for k in range(1, 41)]))
            start_s, end_s = START / 1e9, end / 1e9
            (d / "logcat.txt").write_text("\n".join([
                f"{start_s - 5:.3f}  4242  4300 W CCodecBufferChannel: [c2.dec] no present fence",
                f"{start_s + 1:.3f}  4242  4300 W CCodecBufferChannel: no present fence for frame 1000",
                f"{start_s + 2:.3f}  4242  4300 D CCodecBufferChannel: [c2.dec] something else",
                f"{start_s + 13:.3f}  4242  4300 W CCodecBufferChannel: no present fence for frame 1363",
                f"{start_s + 1:.3f}  4242  4242 I PatinaVideo: token=3 rendered=100 gateSkips=4 fps=59.94",
                f"{start_s + 11:.3f}  4242  4242 I PatinaVideo: token=3 rendered=400 gateSkips=4 fps=59.94",
                f"{end_s + 1:.3f}  4242  4300 W CCodecBufferChannel: [c2.dec] no present fence",
            ]) + "\n")
            summary = cadence.summarize(d)
        self.assertEqual(summary["mode_start"], (299, 3840, 2160, 29.97003))
        self.assertEqual(summary["mode_end"], (301, 3840, 2160, 59.94006))
        self.assertEqual(summary["queued_per_s"], 30.25)
        self.assertEqual(summary["queued_from"], "surface frame numbers 1000..1363 over 12.0 s")
        self.assertEqual(summary["no_present_fence"], 2)
        self.assertEqual(summary["no_present_fence_per_min"], 6.0)
        self.assertEqual(summary["patina_video"]["rendered"], {"first": 100.0, "last": 400.0, "per_s": 30.0})
        self.assertEqual(summary["patina_video"]["gateSkips"], {"first": 4.0, "last": 4.0})
        self.assertEqual(summary["coverage"], 1.0)
        text = cadence.report(summary)
        self.assertIn("display: 3840x2160 @ 29.97 Hz (mode 299) -> 3840x2160 @ 59.9401 Hz (mode 301)", text)
        self.assertIn("queued: 30.25 frames/s", text)
        self.assertNotIn("warning", text)

    def test_without_numbered_drops_queued_is_presented_plus_dropped(self):
        with tempfile.TemporaryDirectory() as directory:
            d = Path(directory)
            end = START + 20_000_000_000
            (d / "run.txt").write_text(f"layer=L\nstart={START}\nend={end}\n")
            (d / "display-start.txt").write_text(MODE.format(id=299, hz="29.97003"))
            (d / "display-end.txt").write_text("")
            (d / "latency.txt").write_text(latency(presents(600), [START + k * 500_000_000 for k in range(1, 41)]))
            (d / "logcat.txt").write_text("")
            summary = cadence.summarize(d)
        self.assertEqual(summary["queued_per_s"], summary["presented_per_s"])
        self.assertIsNone(summary["mode_end"])


if __name__ == "__main__":
    unittest.main()
