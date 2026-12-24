import { expect, open, test } from "nsh/test";

const start = () => open("./App.tsx", { platform: "linux", width: 640, height: 480, clock: { time: 0 } });

test("stock guide shows programme metadata, live progress and named controls", async () => {
  const app = await start();
  for (const text of ["Final", "Delayed", "Garden", "★", "Rain", "Local", "12–13",
    "15 min", "Forecast", "Friday 12:45", "No listings"]) {
    expect(app.texts()).toContain(text);
  }
  const bar = app.layout("id:guide-header-progress")!;
  expect([bar.width, bar.height]).toEqual([72, 4]);
  expect(app.count("id:guide-ruler-label >> role:button")).toBe(1);
  await app.longPress("id:guide-header-program");
  expect(app.shows("Rain menu 1")).toBe(true);
  await app.press("label:Retry");
  expect(app.shows("Retried")).toBe(true);
});

test("Now removes unavailable controls and replaces the programme menu and slot", async () => {
  const app = await start();
  await app.press("label:Now");
  expect(app.shows("Clouds")).toBe(true);
  expect(app.shows("Replacement")).toBe(true);
  for (const id of ["guide-ruler-now", "guide-header-progress", "guide-game-title",
    "guide-game-notice", "guide-header-description"]) {
    expect(app.count("id:" + id)).toBe(0);
  }
  expect(app.texts().includes("★")).toBe(false);
  await app.rightClick("id:guide-header-program");
  expect(app.shows("Clouds menu 2")).toBe(true);
});
