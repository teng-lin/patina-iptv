import { expect, open, test } from "nsh/test";

async function start(mode = "fresh") {
  const app = await open("./App.tsx", { width: 960, height: 800, clock: { time: 0 } });
  const press = (id: string) => app.press("id:" + id);
  const row = (id: string, label: string) =>
    expect(app.count("id:gallery-" + id + " >> text:" + label)).toBe(1);
  const trace = (events: string) => expect(app.texts()).toContain("start/index" + events);
  expect(app.texts()).toContain("No gallery");
  await press(mode);
  await app.waitFor("text:ready");
  expect(app.count("id:guide-gallery")).toBe(1);
  return { app, press, row, trace };
}

test("switch installed guide and return to built-in without another import", async () => {
  const { app, press, row, trace } = await start();
  row("builtin", "Active");
  row("first", "Apply");
  await press("gallery-first");
  row("first", "Active");
  await press("read");
  await app.waitFor("text:saved-first");
  await press("gallery-builtin");
  row("builtin", "Active");
  row("first", "Apply");
  trace("/first/apply-first/apply-builtin");
  await press("read");
  await app.waitFor("text:saved-builtin");
});

test("failed download preserves current selection and retry installs once", async () => {
  const { app, press, row, trace } = await start("restore");
  row("first", "Active");
  row("second-news", "Download & apply");
  await press("gallery-second-news");
  row("second-news", "Working…");
  row("first", "Active");
  trace("/first/apply-first/second-news");
  expect(app.texts()).toContain("Downloading and verifying guide…");
  await press("reject");
  await app.waitFor("text:/Could not load the verified guide/");
  row("first", "Active");
  row("second-news", "Download & apply");
  trace("/first/apply-first/second-news");
  await press("read");
  await app.waitFor("text:saved-first");
  await press("gallery-second-news");
  await press("accept");
  row("second-news", "Active");
  expect(app.shows("Close Settings. Press Esc until the left menu opens, then click Pressroom and choose a group.")).toBe(true);
  trace("/first/apply-first/second-news/second-news/apply-second-news");
  await press("read");
  await app.waitFor("text:saved-second-news");
  await press("gallery-builtin");
  row("second-news", "Apply");
});

test("stale failure cannot roll back a newer guide but current failure restores previous", async () => {
  const { app, press, row, trace } = await start("restore");
  await press("gallery-second-news");
  await press("accept");
  row("second-news", "Active");
  await press("stale");
  trace("/first/apply-first/second-news/apply-second-news/stale");
  row("second-news", "Active");
  await press("read");
  await app.waitFor("text:saved-second-news");
  await press("fail");
  await app.waitFor("text:/Previous guide restored/");
  row("first", "Active");
  row("second-news", "Apply");
  trace("/first/apply-first/second-news/apply-second-news/stale/apply-first");
  await press("read");
  await app.waitFor("text:saved-first");
});

test("a saved uninstalled guide never triggers a startup download", async () => {
  const { row, trace } = await start("absent");
  trace("");
  row("builtin", "Active");
  row("second-news", "Download & apply");
});

test("API mismatch refuses installation and a throwing installer leaves the previous guide active", async () => {
  const { app, press, row, trace } = await start("restore");
  await press("gallery-wrong");
  await app.waitFor("text:/Could not load the verified guide/");
  trace("/first/apply-first/wrong");
  row("wrong", "Download & apply");
  await press("gallery-throws");
  trace("/first/apply-first/wrong/throws/apply-throws");
  row("first", "Active");
  row("throws", "Apply");
  await press("read");
  await app.waitFor("text:saved-first");
  await press("gallery-builtin");
  row("builtin", "Active");
});

test("immediate display failure cannot mark the broken download active or installed", async () => {
  const { app, press, row, trace } = await start();
  await press("gallery-broken");
  trace("/broken/apply-broken/apply-builtin");
  row("builtin", "Active");
  row("broken", "Download & apply");
  expect(app.texts()).toContain("Guide could not display. Previous guide restored.");
  await press("gallery-first");
  row("first", "Active");
  await press("read");
  await app.waitFor("text:saved-first");
});

for (const [mode, done] of [["missing", "index rejected"], ["empty", "empty catalog"]] as const) {
  test(mode + " index leaves gallery unavailable", async () => {
    const app = await open("./App.tsx", { width: 960, height: 800, clock: { time: 0 } });
    await app.press("id:" + mode);
    await app.waitFor("text:" + done);
    expect(app.texts()).toContain("start/index");
    expect(app.texts()).toContain("No gallery");
    expect(app.count("id:guide-gallery")).toBe(0);
  });
}

test("two pending views fall back to the last drawn guide", async () => {
  const {app, press, row} = await start("deferred");
  await press("gallery-first");
  await press("gallery-second-news");
  await press("accept");
  row("second-news", "Active");
  await press("fail");
  row("builtin", "Active");
  await press("read");
  await app.waitFor("text:saved-builtin");
});
