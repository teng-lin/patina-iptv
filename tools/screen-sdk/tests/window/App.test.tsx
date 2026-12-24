import { expect, open, test } from "nsh/test";

type App = Awaited<ReturnType<typeof open>>;
const start = () => open("./App.tsx", { platform: "linux", width: 900, height: 700 });
const line = (app: App, name: string) =>
  app.texts().find((t) => t.startsWith(name + " "))!.slice(name.length + 1);
/** The host's cursor row, whole inside the three-row viewport. */
function expectCursor(app: App, row: number) {
  expect(line(app, "cursor")).toBe(String(row));
  const at = app.layout("text:> Row " + row);
  expect(at === null ? "missing" : at.clipped ? "clipped" : "whole").toBe("whole");
  expect(app.count("text:> Row " + row)).toBe(1);
}
const repeat = (name: string, count: number) => Array(count).fill(name).join(",");

test("single steps walk past the nine rows to both ends with the cursor in view", async () => {
  const app = await start();
  expectCursor(app, 0);
  expect(app.enabled("id:up")).toBe(false);
  for (let row = 1; row <= 110; row++) {
    await app.press("id:down");
    expectCursor(app, row);
  }
  expect(app.enabled("id:down")).toBe(false);
  expect(app.enabled("id:page-down")).toBe(false);
  expect(app.enabled("id:up")).toBe(true);
  expect(line(app, "log")).toBe(repeat("+1", 110));
  await app.press("id:clear");
  for (let row = 109; row >= 0; row--) {
    await app.press("id:up");
    expectCursor(app, row);
  }
  expect(app.enabled("id:up")).toBe(false);
  expect(line(app, "log")).toBe(repeat("-1", 110));
}, 30_000);

test("one page press is one page command and clamps at both ends", async () => {
  const app = await start();
  for (let row = 9; row < 117; row += 9) {
    await app.press("id:page-down");
    expectCursor(app, Math.min(row, 110));
  }
  await app.press("id:page-down");
  expectCursor(app, 110);
  expect(app.enabled("id:page-down")).toBe(false);
  expect(line(app, "log")).toBe(repeat("+9", 13));
  await app.press("id:clear");
  for (let row = 101; row > -9; row -= 9) {
    await app.press("id:page-up");
    expectCursor(app, Math.max(row, 0));
  }
  expect(app.enabled("id:page-up")).toBe(false);
  expect(line(app, "log")).toBe(repeat("-9", 13));
});

test("mount, scrolling, list edges, cover and unmount send nothing", async () => {
  const app = await start();
  await app.press("id:page-down");
  await app.press("id:clear");
  await app.scroll("id:viewport", 400);
  await app.scroll("id:viewport", -900);
  await app.press("id:columns");
  expect(app.enabled("id:down")).toBe(false);
  await app.press("id:columns");
  await app.press("id:cover");
  for (const id of ["up", "down", "page-up", "page-down"]) expect(app.enabled("id:" + id)).toBe(false);
  await app.press("id:cover");
  await app.press("id:toggle");
  await app.press("id:toggle");
  expect(line(app, "log")).toBe("");
  expectCursor(app, 9);
});

test("a held command dies with its frame, under cover and after uncover", async () => {
  const app = await start();
  await app.press("id:hold");
  await app.press("id:replay");
  await app.press("id:replay");
  expectCursor(app, 1);
  await app.press("id:hold");
  await app.press("id:cover");
  await app.press("id:replay");
  await app.press("id:cover");
  await app.press("id:replay");
  expect(line(app, "log")).toBe("+1");
  expectCursor(app, 1);
});

test("a schedule update leaves the viewer's scroll alone until the cursor moves", async () => {
  const app = await start();
  await app.press("id:page-down");
  await app.press("id:look-away");
  await app.press("id:range");
  const away = line(app, "range");
  expect(away.startsWith("0..")).toBe(true);
  await app.press("id:epg");
  await app.press("id:range");
  expect(line(app, "range")).toBe(away);
  await app.press("id:down");
  expectCursor(app, 10);
});

test("rows without keys fall back to positions and still walk the list", async () => {
  const app = await start();
  await app.press("id:unkey");
  for (let row = 1; row <= 20; row++) {
    await app.press("id:down");
    expectCursor(app, row);
  }
  await app.press("id:page-down");
  expectCursor(app, 29);
});

test("a visible row's press reaches that row after the window has moved", async () => {
  const app = await start();
  await app.press("id:page-down");
  await app.press("id:down");
  await app.press("id:clear");
  await app.press("id:virtual-row-row:k11 >> id:virtual-row-select");
  expect(line(app, "log")).toBe("select 11");
});

test("a keyboard keeps its place on a control across moves", async () => {
  const app = await open("./App.tsx", { platform: "macos", width: 900, height: 700 });
  // Nine fixture buttons come first. Up is not offered on the first row.
  for (let i = 0; i < 10; i++) await app.keyboard.press("tab");
  for (let i = 0; i < 3; i++) await app.keyboard.press("enter");
  expect(line(app, "log")).toBe("+1,+1,+1");
  expectCursor(app, 3);
});

test("a press held across a cover is dropped, one held across a frame change moves once", async () => {
  for (const [between, moved] of [["epg", "+1"], ["cover", ""], ["columns", ""]] as const) {
    const app = await start();
    await app.dragAndHold("id:down", { x: 0, y: 0 });
    await app.host.send(between);
    if (between !== "epg") await app.host.send(between);
    expect(app.enabled("id:down")).toBe(true);
    await app.drop();
    expect(line(app, "log")).toBe(moved);
  }
});
