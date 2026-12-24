import { expect, open, test } from "nsh/test";

test("playback header and distinct text button identities", async () => {
  const app = await open("./App.tsx", { width: 640, height: 360, clock: { time: 0 } });
  await app.waitFor("id:tsx-play-bar-header");
  for (const label of ["Field", "·", "Match", "LIVE", "Check", "HD", "50 fps", "Next highlights", "12:30", "Games"]) {
    expect(app.texts()).toContain(label);
  }
  await app.waitFor("id:play-bar-record >> id:bar-record-end");
  await app.waitFor("id:games >> id:play-bar-live-games-label");
});

test("playback controls retain labels, states and individual callbacks", async () => {
  const app = await open("./App.tsx", { width: 390, height: 600, clock: { time: 0 } });
  await app.waitFor("id:tsx-play-bar >> id:pause");
  expect(app.accessibility("id:pause")?.label).toBe("Pause playback");
  expect(app.accessibility("id:pause")?.selected).toBe(true);
  expect(app.accessibility("id:browse")?.disabled).toBe(true);
  expect(app.accessibility("id:play-bar-record")?.label).toBe("Stop recording");
  for (const id of ["volume", "pause", "play-bar-record", "games"]) await app.press("id:" + id);
  await app.waitFor("text:Events/volume/pause/play-bar-record/games");
});
