import { expect, open, test } from "nsh/test";

const preview = () => open("./App.tsx", {
  platform: "linux", width: 1440, height: 960, clock: { time: 0 },
});

test("browse without tuning, then move the independent pin", async () => {
  const app = await preview();
  await app.waitFor("text:Focus · Cedar 1   /   Playing · None");
  await app.press("id:gallery-tile-0");
  await app.waitFor("id:gallery-tile-0-playing");
  await app.press("id:lab-next");
  await app.waitFor("text:Focus · Glasshouse 2   /   Playing · Cedar 1");
  const panel = app.layout("id:gallery")!;
  const third = app.layout("id:gallery-tile-2")!;
  expect(third.height).toBe(52);
  expect(third.y + third.height <= panel.y + panel.height - 10).toBe(true);
  expect(app.count("id:gallery-tile-0-playing")).toBe(1);
  expect(app.count("id:gallery-tile-1-playing")).toBe(0);
  expect(app.count("id:gallery-tile-2-selected")).toBe(1);
  expect(app.accessibility("id:gallery-tile-0")?.selected).toBe(false);
  await app.press("id:gallery-pin");
  await app.waitFor("id:gallery-tile-1-selected");
  expect(app.count("id:gallery-tile-2-selected")).toBe(0);
  await app.press("id:gallery-card");
  await app.waitFor("text:Generated · 640×360 · Dark · Glasshouse 2 · Options · Glasshouse 2");
  for (let i = 0; i < 8; i++) await app.press("id:lab-next");
  await app.waitFor("text:Focus · Summit 10   /   Playing · Off page");
  await app.press("id:lab-prev");
  await app.waitFor("text:Focus · Glasshouse 9   /   Playing · Off page");
  await app.press("id:lab-last");
  await app.waitFor("text:Focus · Summit 24   /   Playing · Off page");
  const last = app.layout("id:gallery-tile-8")!;
  expect(last.height).toBe(52);
  expect(last.y + last.height <= panel.y + panel.height - 10).toBe(true);
  expect(app.count("id:gallery-tile-1-selected")).toBe(0);
});

test("palette, viewport and cursor changes reach the gallery", async () => {
  const app = await preview();
  await app.waitFor("id:gallery-time-0-current");
  expect(app.viewStyle("id:gallery")?.backgroundColor).toBe("#0e1522ff");
  await app.press("id:lab-theme");
  expect(app.viewStyle("id:gallery")?.backgroundColor).toBe("#fafafaff");
  await app.press("id:lab-size");
  expect(app.layout("id:gallery")?.width).toBe(390);
  expect(app.count("id:gallery-ruler-tick-2")).toBe(0);
  await app.press("id:lab-size");
  await app.waitFor("id:gallery-ruler-tick-2");
  expect(app.layout("id:gallery")?.width).toBe(1280);
  expect(app.layout("id:gallery-time-0")?.x).toBe(app.layout("id:gallery-ruler")?.x);
  await app.press("id:lab-later");
  await app.waitFor("text:19:30");
  await app.press("id:gallery-now");
  await app.waitFor("text:18:00");
});

test("cover retires a press and empty data offers recovery", async () => {
  const app = await preview();
  await app.waitFor("id:gallery-tile-0");
  await app.dragAndHold("id:gallery-tile-0", { y: 0 }, { hold: 100 });
  await app.press("id:lab-cover");
  await app.waitFor("text:Guide covered");
  expect(app.count("id:gallery-tile-0")).toBe(0);
  await app.press("id:lab-cover");
  await app.drop();
  expect(app.texts()).toContain("Focus · Cedar 1   /   Playing · None");
  await app.press("id:lab-data");
  await app.waitFor("text:No scheduled channels");
  await app.press("id:gallery-restore");
  await app.waitFor("id:gallery-time-0-current");
  await app.press("id:lab-data");
  await app.press("id:lab-data");
  await app.waitFor("text:Schedule unavailable");
  expect(app.enabled("id:gallery-tile-1")).toBe(false);
});
