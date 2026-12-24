import { expect, open, test } from "nsh/test";

const preview = (width = 900) => open("./App.tsx", { width, height: 320, clock: { time: 0 } });

test("signed ranges clip at both edges, preserving a quarter-hour gap across midnight", async () => {
  const app = await preview();
  expect(app.texts()).toContain("23:30");
  expect(app.texts()).toContain("00:00");
  expect(app.texts()).toContain("00:30");
  const current = app.layout("id:track-current")!;
  const next = app.layout("id:track-next")!;
  expect([current.x, current.width, next.x, next.width]).toEqual([0, 300, 450, 450]);
  expect(app.layout("id:scale-tick-1")!.x).toBe(300);
  expect(app.layout("id:scale-cursor")!.x).toBe(150);
  expect(app.layout("id:track-cursor")!.x).toBe(150);
  expect(app.texts()).toContain("23:00–00:00");
});

test("station receives a press, switches theme size and trims overlap in compact mode", async () => {
  const app = await preview(360);
  expect(app.layout("id:scale")!.height).toBe(28);
  expect(app.count("id:track >> role:button")).toBe(0);
  await app.press("id:station");
  expect(app.texts()).toContain("Phase 1");
  expect(app.layout("id:scale")!.height).toBe(32);
  expect(app.count("id:scale-tick-2")).toBe(0);
  expect(app.layout("id:scale-tick-1")!.x).toBe(180);
  expect(app.layout("id:track-current")!.width).toBe(90);
  expect(app.layout("id:track-next")!.x).toBe(90);
  expect(app.layout("id:track-next")!.width).toBe(270);
  expect(app.texts()).toContain("River");
  expect(app.texts().includes("23:00–00:00")).toBe(false);
});

test("unavailable, nonfinite, empty and off-window intervals leave no stale blocks", async () => {
  const app = await preview();
  expect(app.texts()).toContain("Reef");
  await app.press("id:station");
  for (const phase of [2, 3, 4, 5]) {
    await app.press("id:station");
    expect(app.texts()).toContain("Phase " + phase);
    expect(app.count("id:track-current")).toBe(0);
    expect(app.count("id:track-next")).toBe(0);
    expect(app.texts().includes("Reef")).toBe(false);
    expect(app.count("text:Schedule unavailable")).toBe(phase === 5 ? 0 : 1);
    if (phase === 2) expect(app.texts()).toContain("25:61");
    if (phase === 3) expect(app.texts()).toContain("00:00");
  }
});

test("a dated cursor aligns a next-only programme without filling a missing current slot", async () => {
  const app = await preview();
  for (let i = 1; i <= 6; i++) {
    await app.press("id:station");
    expect(app.texts()).toContain("Phase " + i);
  }
  expect(app.texts()).toContain("17:00");
  expect(app.layout("id:scale-cursor")!.x).toBe(200);
  expect(app.count("id:track-current")).toBe(0);
  expect(app.layout("id:track-next")!.x).toBe(300);
  expect(app.layout("id:track-next")!.width).toBe(600);
  expect(app.texts()).toContain("River");

  await app.press("id:station");
  expect(app.texts()).toContain("Phase 7");
  expect(app.texts()).toContain("Reef");
  expect(app.count("id:track-current")).toBe(0);
  expect(app.count("id:track-next")).toBe(0);

  await app.press("id:station");
  expect(app.texts()).toContain("Phase 8");
  expect(app.layout("id:track-current")!.width).toBe(10);
  expect(app.layout("id:track-next")!.x).toBe(10);
  expect(app.texts().includes("Reef")).toBe(false);
});

test("short programmes fill the whole track and keep their gaps", async () => {
  const app = await preview();
  for (let i = 1; i <= 9; i++) await app.press("id:station");
  expect(app.texts()).toContain("Phase 9");
  const at = (kind: string) => [app.layout("id:track-" + kind)!.x, app.layout("id:track-" + kind)!.width];
  // Ten points a minute from 20:30. The first programme ended before that.
  expect(app.texts().includes("Early")).toBe(false);
  expect(at("airing-1")).toEqual([0, 150]);
  expect(at("current")).toEqual([150, 150]);
  expect(at("next")).toEqual([300, 150]);
  expect(at("airing-4")).toEqual([600, 150]);
  for (const title of ["Reef", "Dunes", "Tide", "Shoal"]) expect(app.texts()).toContain(title);
});
