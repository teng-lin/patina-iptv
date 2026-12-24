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
  row("cinema", "Apply");
  await press("gallery-cinema");
  row("cinema", "Active");
  await press("read");
  await app.waitFor("text:saved-cinema");
  await press("gallery-builtin");
  row("builtin", "Active");
  row("cinema", "Apply");
  trace("/cinema/apply-cinema/apply-builtin");
  await press("read");
  await app.waitFor("text:saved-builtin");
});

test("failed download preserves current selection and retry installs once", async () => {
  const { app, press, row, trace } = await start("restore");
  row("cinema", "Active");
  row("uhf", "Download & apply");
  await press("gallery-uhf");
  row("uhf", "Working…");
  row("cinema", "Active");
  trace("/restore-cinema/apply-cinema/ready/uhf");
  expect(app.texts()).toContain("Downloading and verifying guide…");
  await press("reject");
  await app.waitFor("text:/Could not load the verified guide/");
  row("cinema", "Active");
  row("uhf", "Download & apply");
  trace("/restore-cinema/apply-cinema/ready/uhf");
  await press("read");
  await app.waitFor("text:saved-cinema");
  await press("gallery-uhf");
  await press("accept");
  row("uhf", "Active");
  expect(app.texts()).toContain("UHF is active. Close Settings to view it.");
  trace("/restore-cinema/apply-cinema/ready/uhf/uhf/apply-uhf");
  await press("read");
  await app.waitFor("text:saved-uhf");
  await press("gallery-builtin");
  row("uhf", "Apply");
});

test("stale failure cannot roll back a newer guide but current failure restores previous", async () => {
  const { app, press, row, trace } = await start("restore");
  await press("gallery-uhf");
  await press("accept");
  row("uhf", "Active");
  await press("stale");
  trace("/restore-cinema/apply-cinema/ready/uhf/apply-uhf/stale");
  row("uhf", "Active");
  await press("read");
  await app.waitFor("text:saved-uhf");
  await press("fail");
  await app.waitFor("text:/Previous guide restored/");
  row("cinema", "Active");
  row("uhf", "Apply");
  trace("/restore-cinema/apply-cinema/ready/uhf/apply-uhf/stale/apply-cinema");
  await press("read");
  await app.waitFor("text:saved-cinema");
});

test("a saved uninstalled guide never triggers a startup download", async () => {
  const { row, trace } = await start("absent");
  trace("");
  row("builtin", "Active");
  row("uhf", "Download & apply");
});

test("API mismatch refuses installation and a throwing installer leaves the previous guide active", async () => {
  for (const mode of ["wrong","throws"]) {
    const {app, press, row, trace} = await start(mode);
    await press("gallery-uhf");
    await app.waitFor("text:/Could not load the verified guide/");
    trace("/restore-cinema/apply-cinema/ready/uhf" + (mode === "throws" ? "/apply-uhf" : ""));
    row("cinema", "Active");
    row("uhf", mode === "throws" ? "Apply" : "Download & apply");
    await press("read");
    await app.waitFor("text:saved-cinema");
    await press("gallery-builtin");
    row("builtin", "Active");
  }
});

test("immediate display failure cannot mark the broken download active or installed", async () => {
  const { app, press, row, trace } = await start("broken");
  await press("gallery-uhf");
  trace("/uhf/apply-uhf/apply-builtin");
  row("builtin", "Active");
  row("uhf", "Download & apply");
  expect(app.texts()).toContain("Guide could not display. Previous guide restored.");
  await press("gallery-cinema");
  row("cinema", "Active");
  await press("read");
  await app.waitFor("text:saved-cinema");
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
  await press("gallery-cinema");
  await press("gallery-uhf");
  await press("accept");
  row("uhf", "Active");
  await press("fail");
  row("builtin", "Active");
  await press("read");
  await app.waitFor("text:saved-builtin");
});

test("active update waits for draw and failed replacement rolls back", async () => {
  const {app,press,row,trace} = await start("restore");
  expect(app.count("id:gallery-update-cinema")).toBe(1);
  await press("defer");
  await press("gallery-update-cinema");
  trace("/restore-cinema/apply-cinema/ready/update-cinema/apply-update-cinema");
  expect(app.count("id:gallery-update-cinema")).toBe(0);
  await press("fail");
  trace("/restore-cinema/apply-cinema/ready/update-cinema/apply-update-cinema/apply-cinema");
  row("cinema","Active");
});

test("active removal resets, stale hooks cannot resurrect, reinstall and remove again", async () => {
  const {app,press,row,trace} = await start("restore");
  expect(app.count("id:gallery-remove-cinema")).toBe(1);
  await press("gallery-remove-cinema");
  await press("stale");
  row("builtin","Active");
  row("cinema","Download & apply");
  await press("read");
  await app.waitFor("text:saved-builtin");
  await press("gallery-cinema");
  await press("gallery-remove-cinema");
  trace("/restore-cinema/apply-cinema/ready/remove-cinema/apply-builtin/stale/cinema/apply-cinema/remove-cinema/apply-builtin");
  row("builtin","Active");
});

test("removed fallback cannot return when pending guide fails", async () => {
  const {app,press,row} = await start("restore");
  await press("defer");
  await press("gallery-uhf");
  await press("accept");
  row("uhf","Active");
  await press("gallery-remove-cinema");
  row("uhf","Active");
  await press("fail");
  row("builtin","Active");
  await press("read");
  await app.waitFor("text:saved-builtin");
});

test("inactive update rejects concurrent changes, retries without activating", async () => {
  const {app,press,row,trace} = await start("hold");
  await press("gallery-update-cinema");
  expect(app.enabled("id:gallery-remove-cinema")).toBe(false);
  await press("reject");
  await app.waitFor("text:/Could not update/");
  row("cinema","Apply");
  await press("gallery-update-cinema");
  await press("accept");
  await app.waitFor("text:/Cinema updated/");
  trace("/update-cinema/update-cinema");
  row("builtin","Active");
  expect(app.count("id:gallery-update-cinema")).toBe(0);
});

test("negative removal acknowledgement preserves active guide", async () => {
  const {app,press,row} = await start("refused");
  await press("gallery-remove-cinema");
  await app.waitFor("text:/Could not remove/");
  row("cinema","Active");
});

test("paused restore preserves preference and permits explicit apply", async () => {
  const {app,press,row,trace} = await start("paused");
  trace("/restore-cinema");
  row("builtin","Active");
  row("cinema","Apply");
  await press("read");
  await app.waitFor("text:saved-cinema");
  await press("gallery-cinema");
  trace("/restore-cinema/cinema/apply-cinema");
});

test("bundled guides are immutable, hidden entries never appear", async () => {
  const {app,press,row,trace} = await start("bundled");
  expect(app.count("id:gallery-hidden-news")).toBe(0);
  expect(app.count("id:gallery-remove-cinema")).toBe(0);
  expect(app.count("id:gallery-update-cinema")).toBe(0);
  row("cinema","Active");
  await press("gallery-builtin");
  trace("/cinema/apply-cinema/apply-builtin");
});

test("only a current first draw confirms automatic startup, exactly once", async () => {
  const {press,trace} = await start("startup");
  trace("/restore-cinema/apply-cinema");
  await press("drawn");
  await press("drawn");
  trace("/restore-cinema/apply-cinema/ready");
});

test("failed automatic startup never confirms, even on late draw", async () => {
  const {press,row,trace} = await start("startup");
  await press("fail");
  await press("drawn");
  trace("/restore-cinema/apply-cinema/apply-builtin");
  row("builtin","Active");
});
