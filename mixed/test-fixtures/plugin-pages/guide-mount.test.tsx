import { expect, open, test } from "nsh/test";

const start = () => open("./GuideMountApp.tsx", { platform: "linux", width: 900, height: 700 });

test("mounted guide updates without remount and rejects stale or covered actions", async () => {
  const app = await start();
  expect(app.shows("Mounted 1 Garden")).toBe(true);
  await app.press("id:capture");
  await app.press("id:advance");
  expect(app.shows("Mounted 1 Meadow")).toBe(true);
  await app.press("id:replay");
  expect(app.shows("Result none")).toBe(true);
  await app.press("id:fresh");
  expect(app.shows("Result 2:7")).toBe(true);
  await app.press("id:capture");
  await app.press("id:cover");
  await app.press("id:replay");
  await app.press("id:fresh");
  expect(app.shows("Result 2:7")).toBe(true);
});

test("same renderer reinstall and owner disposal retire accessors", async () => {
  const app = await start();
  await app.press("id:capture");
  await app.press("id:reinstall");
  expect(app.shows("Mounted 2 Garden")).toBe(true);
  await app.press("id:inspect-retired");
  expect(app.shows("Held rows 0")).toBe(true);
  await app.press("id:replay");
  expect(app.shows("Result none")).toBe(true);
  await app.press("id:capture");
  await app.press("id:unmount");
  await app.press("id:inspect-retired");
  expect(app.shows("Held rows 0")).toBe(true);
  await app.press("id:replay");
  expect(app.shows("Result none")).toBe(true);
});

for (const mode of ["decline", "throw"])
  test("a mounted renderer can " + mode + " and retain the snapshot fallback", async () => {
    const app = await start();
    await app.press("id:capture");
    await app.press("id:" + mode);
    expect(app.shows("Snapshot Garden")).toBe(true);
    await app.press("id:replay");
    expect(app.shows("Result none")).toBe(true);
    await app.press("id:advance");
    expect(app.shows("Snapshot Meadow")).toBe(true);
  });
