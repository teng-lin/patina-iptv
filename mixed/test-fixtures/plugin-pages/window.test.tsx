import { expect, open, test } from "nsh/test";

const start = () => open("./WindowApp.tsx", { platform: "linux", width: 900, height: 800 });
type App = Awaited<ReturnType<typeof start>>;
const log = (app: App) => app.texts().find((t) => t.startsWith("Log "))!.slice(4);
function expectCursor(app: App, row: number) {
  const at = app.layout("text:> Channel " + row);
  expect(at === null ? "missing" : at.clipped ? "clipped" : "whole").toBe("whole");
}

test("opting in walks the whole lineup, tunes only on a row press, and opts out cleanly", async () => {
  const app = await start();
  expect(app.shows("Snapshot of 9")).toBe(true);
  await app.press("id:opt-in");
  expectCursor(app, 0);
  expect(log(app)).toBe("");
  for (let row = 1; row <= 39; row++) {
    await app.press("id:down");
    expectCursor(app, row);
  }
  expect(app.enabled("id:down")).toBe(false);
  for (const row of [30, 21, 12, 3, 0]) {
    await app.press("id:page-up");
    expectCursor(app, row);
  }
  expect(app.enabled("id:page-up")).toBe(false);
  expect(log(app)).toBe([...Array(39).fill("move 1"), ...Array(5).fill("move -9")].join(","));
  await app.press("id:virtual-row-row:token-1 >> id:virtual-row-select");
  expect(log(app).endsWith("move -9,tune 1")).toBe(true);
  const before = log(app);
  await app.press("id:opt-out");
  expect(app.shows("Snapshot of 9")).toBe(true);
  expect(log(app)).toBe(before);
});

test("a held page command is dead after a move, a cover and an uninstall", async () => {
  const app = await start();
  await app.press("id:opt-in");
  await app.press("id:hold");
  await app.press("id:down");
  await app.press("id:replay");
  expect(log(app)).toBe("move 1");
  await app.press("id:hold");
  await app.press("id:cover");
  await app.press("id:replay");
  expect(app.enabled("id:page-down")).toBe(false);
  await app.press("id:cover");
  await app.press("id:replay");
  expectCursor(app, 1);
  await app.press("id:hold");
  await app.press("id:opt-out");
  await app.press("id:replay");
  expect(log(app)).toBe("move 1");
});
