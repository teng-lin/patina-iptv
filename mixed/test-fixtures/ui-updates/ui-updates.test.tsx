import { expect, open, test } from "nsh/test";

async function start() {
  const app = await open("./App.tsx", { platform: "linux", width: 360, height: 640, clock: { time: 0 } });
  const press = (id: string) => app.press("id:" + id);
  return { app, press };
}

test("disabled host hides updates and enabling reads only local identity", async () => {
  const { app, press } = await start();
  expect(app.texts()).not.toContain("Check for UI updates");
  expect(app.texts()).not.toContain("Running built-in UI");
  await press("package");
  await press("enable");
  expect(app.texts()).toContain("Running UI 1.1 (build 11)");
  expect(app.texts()).toContain("Calls 0.");
});

test("check and download need separate consent, even across remounts", async () => {
  const { app, press } = await start();
  await press("enable");
  expect(app.texts()).toContain("Running built-in UI");
  await app.press("role:button[Check for UI updates]");
  expect(app.texts()).toContain("Checking for UI updates…");
  await press("toggle");
  await press("toggle");
  await press("ok");
  await app.waitFor("UI 1.2 (build 12) available");
  expect(app.texts()).toContain("Calls 1 · C.");
  await app.press("role:button[Download UI update]");
  expect(app.texts()).toContain("Downloading UI update…");
  await press("ok");
  await app.waitFor("Downloaded. Try the new UI the next time you launch Patina.");
  await press("toggle");
  await press("toggle");
  expect(app.texts()).not.toContain("Download UI update");
  expect(app.texts()).toContain("Downloaded. Try the new UI the next time you launch Patina.");
  expect(app.texts()).toContain("Running built-in UI");
  expect(app.texts()).toContain("Calls 2 · CD.");
});

test("failed checks, no offer and failed downloads leave a safe retry", async () => {
  const { app, press } = await start();
  await press("enable");
  await press("ui-updates-check");
  await press("fail");
  await app.waitFor("Could not check for UI updates. Try again.");
  await press("ui-updates-check");
  await press("none");
  await app.waitFor("No UI update available.");
  await press("ui-updates-check");
  await press("ok");
  await press("ui-updates-download");
  await press("fail");
  await app.waitFor("Download failed. Check again to retry.");
  await press("ui-updates-check");
  expect(app.texts()).toContain("Calls 5 · CCCDC.");
});

test("keyboard activation checks once and cannot download while checking", async () => {
  const { app, press } = await start();
  await press("enable");
  await app.keyboard.press("tab");
  await app.keyboard.press("enter");
  expect(app.texts()).toContain("Checking for UI updates…");
  await app.keyboard.press("enter");
  await press("ok");
  await app.waitFor("UI 1.2 (build 12) available");
  expect(app.texts()).toContain("Calls 1 · C.");
  await app.keyboard.press("tab");
  await app.keyboard.press("enter");
  expect(app.texts()).toContain("Downloading UI update…");
  expect(app.texts()).toContain("Calls 2 · CD.");
});

test("host focus and OK drive the control without replaying an earlier press", async () => {
  const { app, press } = await start();
  await press("enable");
  expect(app.shows("id:plain-ui-updates-check")).toBe(true);
  await press("host-focus");
  expect(app.shows("id:focused-ui-updates-check")).toBe(true);
  // The count was already 7 when the panel mounted.
  expect(app.texts()).toContain("Calls 0.");
  await press("host-ok");
  expect(app.texts()).toContain("Checking for UI updates…");
  await press("host-ok");
  await press("ok");
  await app.waitFor("UI 1.2 (build 12) available");
  expect(app.texts()).toContain("Calls 1 · C.");
  await press("toggle");
  await press("toggle");
  expect(app.shows("id:focused-ui-updates-download")).toBe(true);
  expect(app.texts()).toContain("Calls 1 · C.");
  await press("host-ok");
  expect(app.texts()).toContain("Calls 2 · CD.");
});
