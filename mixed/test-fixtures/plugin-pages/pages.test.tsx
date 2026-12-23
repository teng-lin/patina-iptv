// Plugin pages with the real rail, page and slot modules. Run with python3 mixed/test-plugin-pages.py.
import { expect, open, test } from "nsh/test";

const songs = "id:destination-songs", channels = "id:destination-channels", back = "id:destination-close";
const start = () => open("./App.tsx", { platform: "linux", width: 900, height: 700 });

for (const [how, leave] of [["Back", back], ["a reinstall", "id:reinstall"]] as const)
  test(`a star still being saved shows on the page opened after ${how}`, async () => {
    const app = await start();
    await app.press(songs);
    await app.press("id:hold-saves");
    await app.press("id:star");
    expect(app.shows("Starred Amber")).toBe(true);
    await app.press(leave);
    expect(app.count(back)).toBe(0);
    await app.press(songs);
    await app.press("id:finish-saves");
    expect(app.shows("Starred Amber")).toBe(true);
  });

test("a removed star still being saved does not come back on the next page", async () => {
  const app = await start();
  await app.press(songs);
  await app.press("id:star");
  await app.press("id:hold-saves");
  await app.press("id:star");
  await app.press(back);
  await app.press(songs);
  await app.press("id:finish-saves");
  expect(app.shows("Not starred Amber")).toBe(true);
});

const next = "id:next";
for (const [how, leave] of [["the page's Back", back], ["native Back", "id:native-back"]] as const)
  test(`${how} returns through nested pages one at a time and keeps their state`, async () => {
    const app = await start();
    await app.press(songs);
    await app.press("id:star");
    await app.press(next);
    expect(app.count("Next from Channels")).toBe(1);
    expect(app.count("Next from Songs")).toBe(0);
    await app.press(next);
    expect(app.count("Next from Songs")).toBe(1);
    await app.press(leave);
    expect(app.count("Next from Channels")).toBe(1);
    await app.press(leave);
    expect(app.shows("Starred Amber")).toBe(true);
    await app.press(leave);
    expect(app.count(back)).toBe(0);
  });

test("a native cover closes nested pages", async () => {
  const app = await start();
  await app.press(songs);
  await app.press(next);
  await app.press("id:native-cover");
  expect(app.count(back)).toBe(0);
});

test("a page cannot open what is not installed", async () => {
  const app = await start();
  await app.press(songs);
  await app.press("id:next-gone");
  expect(app.count("Next from Songs")).toBe(1);
});

for (const [page, left] of [[channels, 0], [songs, 1]] as const)
  test(`a guide view that fails ${left ? "keeps an open page of its own list" : "closes its lineup page"}`, async () => {
    const app = await start();
    expect(app.count("id:plugin-guide")).toBe(1);
    await app.press(page);
    expect(app.count(back)).toBe(1);
    await app.press("id:fail-guide");
    expect(app.count("id:plugin-guide")).toBe(0);
    expect(app.count(back)).toBe(left);
    expect(app.count(channels)).toBe(0);
    expect(app.count(songs)).toBe(1);
  });
