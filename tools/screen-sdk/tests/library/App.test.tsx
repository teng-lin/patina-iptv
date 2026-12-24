import { expect, open, test } from "nsh/test";

const start = () => open("./App.tsx", { platform: "linux", width: 1400, height: 900 });
async function runs(app: Awaited<ReturnType<typeof start>>, ...steps: string[]) {
  await app.press("id:zero");
  for (const step of steps) await app.press("id:" + step);
  await app.press("id:report");
  const text = app.texts().find(t => t.startsWith("titles "))!;
  const [titles, focus, head, mounts] = text.match(/\d+/g)!.map(Number);
  return { titles, focus, head, mounts };
}

test("a focus move redraws only the two cards it changes", async () => {
  const app = await start();
  expect(app.shows("Head Shelf 24")).toBe(true);
  expect(await runs(app, "focus-next")).toEqual({ titles: 2, focus: 2, head: 0, mounts: 1 });
  expect(app.shows("Focus 1 browse")).toBe(true);
  expect(app.viewStyle("id:card-1")).not.toBe(null);
});

test("an offer with the same picture redraws nothing but replaces commands", async () => {
  const app = await start();
  await app.press("id:hold");
  expect(await runs(app, "same")).toEqual({ titles: 0, focus: 0, head: 0, mounts: 1 });
  await app.press("id:replay");
  expect(app.shows("Result none")).toBe(true);
  await app.press("id:card-4");
  expect(app.shows("Result 2:4")).toBe(true);
});

test("a changed title redraws its card", async () => {
  const app = await start();
  expect((await runs(app, "rename")).titles).toBe(1);
  expect(app.shows("Renamed 3")).toBe(true);
});

test("removed, empty and regrown rows stay current", async () => {
  const app = await start();
  await app.press("id:shrink");
  expect(app.shows("Head Shelf 2")).toBe(true);
  expect(app.shows("Film 1")).toBe(true);
  expect(app.shows("Film 2")).toBe(false);
  expect(app.enabled("id:card-5")).toBe(false);
  await app.press("id:empty");
  expect(app.shows("Focus -1 browse")).toBe(true);
  expect(app.shows("Film 0")).toBe(false);
  await app.press("id:same");
  expect(app.shows("Film 23")).toBe(true);
});

test("pages switch kinds without leaving stale fields or commands", async () => {
  const app = await start();
  await app.press("id:hold");
  await app.press("id:detail");
  await app.press("id:replay");
  expect(app.shows("Result none")).toBe(true);
  expect(app.shows("Head Tides 2")).toBe(true);
  expect(app.shows("Focus 1 detail")).toBe(true);
  await app.press("id:hold-play");
  await app.press("id:replay");
  expect(app.shows("Result 2:run1")).toBe(true);
  await app.press("id:recordings");
  expect(app.shows("Harbor Saved")).toBe(true);
  expect(app.shows("Focus 0 recordings")).toBe(true);
  await app.press("id:hold-options");
  await app.press("id:replay");
  expect(app.shows("Result 3:options")).toBe(true);
  await app.press("id:hold-action");
  await app.press("id:busy");
  expect(app.shows("Harbor busy Working")).toBe(true);
  expect(app.shows("Head Recorded 1 Disk low")).toBe(true);
  await app.press("id:replay");
  expect(app.shows("Result 3:options")).toBe(true);
});

test("a command saved from A stays retired after A, B, A", async () => {
  const app = await start();
  await app.press("id:hold");
  await app.press("id:focus-next");
  await app.press("id:first");
  await app.press("id:replay");
  expect(app.shows("Result none")).toBe(true);
  await app.press("id:card-0");
  expect(app.shows("Result 1:0")).toBe(true);
});

test("disposal retires commands and readers", async () => {
  const app = await start();
  await app.press("id:hold");
  await app.press("id:unmount");
  await app.press("id:replay");
  expect(app.shows("Result none")).toBe(true);
  await app.press("id:read-held");
  expect(app.shows("held []")).toBe(true);
});
