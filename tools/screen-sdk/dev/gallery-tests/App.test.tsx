import { expect, open, test } from "nsh/test";
const key = "patina.guide-gallery.v1";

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
  async function confirm(id: string) {
    await press(id);
    expect(app.count("id:gallery-confirm")).toBe(1);
    await press("gallery-confirm");
  }
  return { app, press, confirm, row, trace };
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
  const { app, press, confirm, row, trace } = await start("restore");
  row("cinema", "Active");
  row("uhf", "Download & apply");
  await confirm("gallery-uhf");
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
  await confirm("gallery-uhf");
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
  const { app, press, confirm, row, trace } = await start("restore");
  await confirm("gallery-uhf");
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
    const {app, press, confirm, row, trace} = await start(mode);
    if (mode === "wrong") await confirm("gallery-uhf");
    else await press("gallery-uhf");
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
  const { app, press, confirm, row, trace } = await start("broken");
  await confirm("gallery-uhf");
  trace("/uhf/apply-uhf/apply-builtin");
  await app.waitFor("text:first-builtin");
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
  const {app, press, confirm, row} = await start("deferred");
  await press("gallery-cinema");
  await confirm("gallery-uhf");
  await press("accept");
  row("uhf", "Active");
  await press("fail");
  row("builtin", "Active");
  await press("read");
  await app.waitFor("text:saved-builtin");
});

test("active update waits for draw and failed replacement rolls back", async () => {
  const {app, press, confirm, row, trace} = await start("restore");
  expect(app.count("id:gallery-update-cinema")).toBe(1);
  await press("defer");
  await confirm("gallery-update-cinema");
  trace("/restore-cinema/apply-cinema/ready/update-cinema/apply-update-cinema");
  expect(app.count("id:gallery-update-cinema")).toBe(0);
  await press("fail");
  trace("/restore-cinema/apply-cinema/ready/update-cinema/apply-update-cinema/apply-cinema/rollback-cinema/index");
  expect(app.count("id:gallery-update-cinema")).toBe(1);
  await press("drawn");
  expect(app.storage()[key]).toBe("cinema");
  row("cinema","Active");
});

test("active removal resets, stale hooks cannot resurrect, reinstall and remove again", async () => {
  const {app, press, confirm, row, trace} = await start("restore");
  expect(app.count("id:gallery-remove-cinema")).toBe(1);
  await confirm("gallery-remove-cinema");
  await press("stale");
  row("builtin","Active");
  row("cinema","Download & apply");
  await press("read");
  await app.waitFor("text:saved-builtin");
  await confirm("gallery-cinema");
  await confirm("gallery-remove-cinema");
  trace("/restore-cinema/apply-cinema/ready/remove-cinema/apply-builtin/stale/cinema/apply-cinema/remove-cinema/apply-builtin");
  row("builtin","Active");
});

test("removed fallback cannot return when pending guide fails", async () => {
  const {app, press, confirm, row} = await start("restore");
  await press("defer");
  await confirm("gallery-uhf");
  await press("accept");
  row("uhf","Active");
  await confirm("gallery-remove-cinema");
  row("uhf","Active");
  await press("fail");
  row("builtin","Active");
  await press("read");
  await app.waitFor("text:saved-builtin");
});

test("inactive update rejects concurrent changes, retries without activating", async () => {
  const {app, press, confirm, row, trace} = await start("hold");
  await confirm("gallery-update-cinema");
  expect(app.enabled("id:gallery-remove-cinema")).toBe(false);
  await press("reject");
  await app.waitFor("text:/Could not update/");
  row("cinema","Apply");
  await confirm("gallery-update-cinema");
  await press("accept");
  await app.waitFor("text:/Cinema updated/");
  trace("/update-cinema/index/update-cinema");
  row("builtin","Active");
  expect(app.count("id:gallery-update-cinema")).toBe(0);
});

test("negative removal acknowledgement preserves active guide", async () => {
  const {app, confirm, row} = await start("refused");
  await confirm("gallery-remove-cinema");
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

test("bundled layouts follow each new pick from the host once", async () => {
  const {app,press,trace} = await start("bundled");
  const layout = (text: string) => expect(app.texts()).toContain("layout " + text);
  layout("cinema ");
  await press("pick-builtin");
  layout("builtin ");
  // Settings closes and reopens with the same last pick.
  await press("closed");
  await press("pick-builtin");
  trace("/cinema/apply-cinema/apply-builtin");
  // A layout that cannot load leaves the current one.
  await press("pick-cinema");
  layout("builtin unavailable:cinema");
});

test("a developer gallery never offers the host's Layout row", async () => {
  const {app,press,trace} = await start();
  expect(app.texts()).toContain("layout none ");
  await press("pick-cinema");
  trace("");
});

test("a pick made while another is loading applies after it", async () => {
  const {app,press} = await start("bundled-slow");
  await press("pick-uhf");
  expect(app.texts()).toContain("layout cinema busy:uhf");
  await press("pick-builtin");
  await press("accept");
  await app.waitFor("text:layout builtin ");
});

test("an automatic bundled start is counted before its code runs and cleared by a draw", async () => {
  const {app,press,trace} = await start("started-once");
  trace("/cinema/apply-cinema");
  await press("starts");
  await app.waitFor("text:starts-cinema:2.0:2");
  await press("drawn");
  await press("starts");
  await app.waitFor("text:starts-none");
});

test("a bundled guide that twice never drew is paused until chosen again", async () => {
  const {app,press,trace} = await start("started-twice");
  trace("");
  expect(app.texts()).toContain("layout builtin paused:cinema");
  await press("read");
  await app.waitFor("text:saved-cinema");
  await press("pick-cinema");
  trace("/cinema/apply-cinema");
  await press("drawn");
  await press("starts");
  await app.waitFor("text:starts-none");
});

test("keeping Built-in ends the wait for a paused layout", async () => {
  const {app,press} = await start("started-twice");
  await press("pick-builtin");
  expect(app.texts()).toContain("layout builtin ");
  await press("read");
  await app.waitFor("text:saved-builtin");
});

test("a new build of a bundled guide gets fresh starts", async () => {
  const {trace} = await start("started-old");
  trace("/cinema/apply-cinema");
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

test("preview shows installed and target versions, cancellation never invokes the host", async () => {
  const {app, press, trace, row} = await start("restore");
  for (const [id, preview] of [
    ["update-cinema", "Update Cinema from 1.0 to 2.0?"],
    ["remove-cinema", "Remove Cinema 1.0 and restore Built-in?"],
    ["uhf", "Download and apply UHF 3.0?"],
  ] as const) {
    await press("gallery-" + id);
    expect(app.texts()).toContain(preview);
    await press("gallery-cancel");
    row("cinema", "Active");
    trace("/restore-cinema/apply-cinema/ready");
    expect(app.storage()[key]).toBe("cinema");
  }
});

test("manual rollback restores the cached version and keeps an inactive guide inactive", async () => {
  const {app, press, confirm, row, trace} = await start();
  await confirm("gallery-update-cinema");
  await press("gallery-rollback-cinema");
  expect(app.texts()).toContain("Roll back Cinema from 2.0 to 1.0?");
  await press("gallery-confirm");
  row("builtin", "Active");
  row("cinema","Apply");
  trace("/update-cinema/rollback-cinema/index");
  expect(app.count("id:gallery-update-cinema")).toBe(1);
  expect(app.storage()[key]).toBe("builtin");
});

test("only a pinned catalog permits an explicit check, offline keeps installed guides usable", async () => {
  for (const mode of ["bundled","fresh","published","offline"]) {
    const {app,press,trace,row} = await start(mode);
    if (mode === "bundled" || mode === "fresh") {
      expect(app.count("id:gallery-check")).toBe(0);
      continue;
    }
    trace("");
    await press("gallery-check");
    trace("/check");
    expect(app.texts()).toContain(mode === "offline" ? "Could not check for updates. Try again." : "Updates available.");
    expect(app.count("id:gallery-hidden-news")).toBe(0);
    await press("gallery-cinema");
    row("cinema","Active");
  }
});

test("publication followed by import or installation failure repairs the saved version", async () => {
  for (const mode of ["syntax","invalid"]) {
    const {app,confirm,trace,row} = await start(mode);
    await confirm("gallery-update-cinema");
    trace("/restore-cinema/apply-cinema/ready/update-cinema/" +
      (mode === "syntax" ? "index" : "apply-update-cinema") + "/rollback-cinema/index");
    expect(app.texts()).toContain("Cinema update failed. Previous version restored.");
    row("cinema","Installed · 1.0");
    expect(app.storage()[key]).toBe("cinema");
  }
});

test("failed disk rollback never saves the broken replacement or claims it was restored", async () => {
  const {app,press,confirm,row} = await start("denied");
  await confirm("gallery-update-cinema");
  row("cinema","Installed · 2.0");
  await press("fail");
  row("cinema","Active");
  expect(app.texts()).toContain("Cinema update failed. Could not restore the previous file.");
  expect(app.storage()[key]).toBe("builtin");
  await confirm("gallery-rollback-cinema");
  expect(app.texts()).toContain("Could not roll back the guide. Try again.");
  expect(app.storage()[key]).toBe("builtin");
});

test("rejected import and rejected disk repair leave a safe startup choice", async () => {
  const {app,confirm,row} = await start("unrecoverable");
  await confirm("gallery-update-cinema");
  expect(app.texts()).toContain("Cinema update failed. Could not restore the previous file.");
  row("cinema","Active");
  expect(app.storage()[key]).toBe("builtin");
});

test("a late render error invalidates the open removal preview", async () => {
  const {app,press,trace,row} = await start("restore");
  await press("gallery-remove-cinema");
  await press("fail");
  await press("gallery-confirm");
  trace("/restore-cinema/apply-cinema/ready/apply-builtin");
  row("cinema","Apply");
  expect(app.texts()).toContain("The guide changed. Review your choice again.");
});

test("manual rollback of an active update persists only on draw and ignores the old hook", async () => {
  const {app, press, confirm, row, trace} = await start("restore");
  await confirm("gallery-update-cinema");
  await press("defer");
  await confirm("gallery-rollback-cinema");
  trace("/restore-cinema/apply-cinema/ready/update-cinema/apply-update-cinema/rollback-cinema/index/apply-rollback-cinema");
  expect(app.storage()[key]).toBe("builtin");
  await press("stale");
  await press("drawn");
  expect(app.storage()[key]).toBe("cinema");
  row("cinema","Installed · 1.0");
  row("cinema","Active");
  expect(app.count("id:gallery-rollback-cinema")).toBe(0);
});

test("desktop News works without a gallery index or plugin commands", async () => {
  for (const [mode, done] of [["missing","index rejected"],["empty","empty catalog"]] as const) {
    const app = await open("./App.tsx", {width:800,height:400,clock:{time:0}});
    await app.press("id:desktop");
    await app.waitFor("text:desktop ready");
    await app.press("id:" + mode);
    await app.waitFor("text:" + done);
    expect(app.count("id:news-rail")).toBe(1);
    expect(app.count("id:gallery-builtin")).toBe(0);
    expect(app.count("id:gallery-check")).toBe(0);
    await app.press("id:news-rail");
    expect(app.storage()["patina.news-rail.v1"]).toBe("on");
    expect(app.texts()).toContain("start/index");
  }
});
