#!/usr/bin/env python3
"""Create an offline API 5 guide starter without overwriting an existing path."""
import argparse
import json
from pathlib import Path
import shutil
import os
import subprocess

from offline import compiler, executable

HERE = Path(__file__).resolve().parent


TIMELINE = """import { Scroll, Text, View } from "nsh";
import {
  ChannelTile, createGuide, createGuideInput, createTheme, revealRow,
  TimelineRow, TimelineRuler, type Guide,
} from "patina-sdk";

export const api = 5;
export const views = {
  guide(snapshot: Guide) {
    return mountedGuide(() => snapshot);
  },
};

export function mountedGuide(read: () => Guide) {
  const guide = createGuide(read);
  const theme = createTheme(() => read().theme);
  const input = createGuideInput(read);
  const scale = { theme, time: guide.time, compact: () => true };
  const channelWidth = "35%";
  const anchors = Array.from({ length: 9 }, (_, i) =>
    revealRow(() => !guide.covered() && guide.row(i).focused()));
  const rows = anchors.map((anchor, index) => {
    const slot = guide.row(index);
    const label = () => [slot.playing() ? "Playing" : "", slot.channel(), slot.title(),
      slot.nextTitle() && "Next " + slot.nextTitle()].filter(Boolean).join(" · ");
    return () => !guide.covered() && slot.visible() ? (
      <View ref={anchor.ref} onLayout={anchor.onLayout} style={{
        flexDirection: "row", height: theme().target + 12, flexShrink: 0, gap: theme().gap,
      }}>
        <View style={{ width: channelWidth }}>
          <ChannelTile theme={theme} command={slot.select} label={label}
            focused={slot.keyFocused} playing={slot.playing} testID={"station-" + index}>
            <View style={{ flex: 1, justifyContent: "center", paddingHorizontal: theme().gap }}>
              <Text style={{ color: slot.select() ? theme().text : theme().muted,
                fontSize: theme().bodySize, numberOfLines: 2, textOverflow: "ellipsis" }}>
                {slot.channel}
              </Text>
            </View>
          </ChannelTile>
        </View>
        <TimelineRow {...scale} testID={"schedule-" + index} row={() => read().rows[index]} />
      </View>
    ) : null;
  });
  return (
    <View style={{ flex: 1, backgroundColor: theme().background, padding: theme().inset }}>
      {() => guide.covered() ? null : !guide.count() ? (
        <Text style={{ color: theme().text }}>{() => read().emptyMessage}</Text>
      ) : (
        <View style={{ flexDirection: "row", gap: theme().gap }}>
          <Text style={{ width: channelWidth, color: theme().accent }}>{guide.time}</Text>
          <TimelineRuler {...scale} testID="ruler" />
        </View>
      )}
      <Scroll style={{ flex: 1 }} scrollable={input.scrollable()}
        onLayout={() => anchors[guide.focusIndex()]?.onLayout()}>
        <View onWheel={input.wheel()}>{rows}</View>
      </Scroll>
    </View>
  );
}
"""

TIMELINE_TEST = """
test("schedule follows the live guide independently of the snapshot", async () => {
  const app = await open("./App.tsx");
  const row = "id:live >> id:schedule-0";
  const ruler = "id:live >> id:ruler";
  await app.waitFor(row + " >> text:Morning");
  expect(app.layout(row)!.x).toBe(app.layout(ruler)!.x);
  expect(app.layout(row)!.width).toBe(app.layout(ruler)!.width);
  await app.press("id:advance");
  await app.waitFor("id:live >> role:button[Hill · Morning]");
  await app.press("id:advance");
  expect(app.count(row)).toBe(0);
  expect(app.count(ruler)).toBe(0);
  expect(app.count("id:legacy >> id:schedule-0")).toBe(1);
  await app.press("id:advance");
  await app.waitFor("text:No scheduled channels");
  expect(app.count(row)).toBe(0);
  await app.press("id:advance");
  await app.waitFor(row);
});
"""


def sources(sdk):
    if sdk.is_symlink():
        raise ValueError("Use a real SDK directory, not a symbolic link.")
    for name in ("nsh.json", "index.ts", "guide.ts", "targets.tsx", "ViewSDK.ts", "ScreenSDK.ts", "SurfaceSDK.ts"):
        if (sdk / name).is_symlink():
            raise ValueError(f"Replace SDK symlink {sdk / name} with a regular file.")
        if not (sdk / name).is_file():
            raise ValueError(f"Missing {sdk / name}. Pass --sdk pointing to the unpacked patina-sdk module.")
    try:
        manifest = json.loads((sdk / "nsh.json").read_text(encoding="utf-8"))
    except ValueError as exc:
        raise ValueError(f"Invalid {sdk / 'nsh.json'} ({exc})") from exc
    if not isinstance(manifest, dict) or manifest.get("name") != "patina-sdk" or not isinstance(
        manifest.get("exports"), dict
    ) or manifest["exports"].get("patina-sdk") not in ("index.ts", "./index.ts"):
        raise ValueError("Expected patina-sdk/nsh.json exporting patina-sdk from index.ts.")
    if any(manifest.get(key) for key in ("dependencies", "modules", "rust", "targets", "platform")):
        raise ValueError("Use the standalone TypeScript SDK without external dependencies or Rust.")
    if not isinstance(manifest.get("version"), str) or not manifest["version"].strip():
        raise ValueError("Missing module version in patina-sdk/nsh.json.")
    for item in sdk.rglob("*"):
        if item.is_symlink():
            raise ValueError(f"Replace SDK symlink {item} with local source files.")
        if item.is_dir():
            continue
        if not item.is_file() or not (
            item == sdk / "nsh.json" or item.name == "LICENSE" or item.suffix in (".ts", ".tsx", ".md")
        ):
            raise ValueError(f"Unexpected SDK file {item}. Use the clean TypeScript module.")
        yield item


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path, help="new project directory")
    parser.add_argument("--template", choices=("starter", "timeline"), default="starter",
                        help="station list (starter, default) or compact programme timeline")
    parser.add_argument("--sdk", type=Path, default=HERE / "patina-sdk", help="local patina-sdk directory")
    parser.add_argument("--verify", action="store_true", help="run nsh check and tests on the trusted SDK")
    args = parser.parse_args()
    out, sdk = args.output.expanduser(), args.sdk.expanduser()
    if out.exists() or out.is_symlink():
        parser.error(f"{out} already exists. Choose a new directory.")
    if not out.parent.is_dir():
        parser.error(f"Create the parent directory {out.parent} first.")
    if sdk.resolve() in out.resolve().parents or HERE / "starter" in out.resolve().parents:
        parser.error("Choose a destination outside the SDK and starter directories.")
    cli = executable() if args.verify else None
    if cli:
        os.environ["NSH_TSC"] = compiler()
    try:
        files = list(sources(sdk))
        out.mkdir()
        try:
            for name in ("App.tsx", "App.test.tsx", "Plugin.tsx", "nsh.json", "README.md", "AGENTS.md", "guide-review.html", "tsconfig.json"):
                shutil.copyfile(HERE / "starter" / name, out / name)
            if args.template == "timeline":
                (out / "Plugin.tsx").write_text(TIMELINE, encoding="utf-8")
                with (out / "App.test.tsx").open("a", encoding="utf-8") as tests:
                    tests.write(TIMELINE_TEST)
            for path in files:
                dest = out / "patina-sdk" / path.relative_to(sdk)
                dest.parent.mkdir(parents=True, exist_ok=True)
                shutil.copyfile(path, dest)
        except BaseException:
            shutil.rmtree(out)
            raise
    except (ValueError, OSError) as exc:
        parser.error(str(exc))
    if cli:
        for command in (["check", "App.tsx", "--tsc", os.environ["NSH_TSC"]], ["test", "App.test.tsx"]):
            try:
                subprocess.run([str(Path(cli).resolve()), *command], cwd=out, check=True, timeout=120)
            except (OSError, subprocess.SubprocessError) as exc:
                parser.error(f"Created {out}, but nsh {' '.join(command)} failed. Check SDK exports and NSH_RUNTIME, then retry there. {exc}")
    print(f"Created {out}. Edit Plugin.tsx and see {out / 'README.md'} for the verification command.")


if __name__ == "__main__":
    main()
