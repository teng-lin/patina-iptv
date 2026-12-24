import { expect, open, test } from "nsh/test";

const start = async (...steps: string[]) => {
  const app = await open("./LibraryMountApp.tsx", { platform: "linux", width: 900, height: 1000 });
  for (const step of steps) await app.press("id:" + step);
  return app;
};

for (const [page, code] of [["browse", 7], ["detail", 8], ["recordings", 6]] as const)
  test("mounted " + page + " keeps its nodes and local state, and retires old commands", async () => {
    const app = await start(...(page === "browse" ? [] : [page]), "local", "hold", "next");
    const v = page === "browse" ? 2 : 3, id = page === "browse" ? 1 : 2;
    const kind = page === "recordings" ? "recordings" : "movies";
    expect(app.shows(`Mounted ${id} ${kind} v${v} local 1`)).toBe(true);
    await app.press("id:replay");
    expect(app.shows("Result none")).toBe(true);
    await app.press("id:fresh");
    expect(app.shows(`Result ${v}:${code}`)).toBe(true);
  });

test("a new native mount, kind or package starts a new view", async () => {
  const app = await start("hold", "remount");
  expect(app.shows("Mounted 2 movies v2 local 0")).toBe(true);
  await app.press("id:replay");
  expect(app.shows("Result none")).toBe(true);
  await app.press("id:shows");
  expect(app.shows("Mounted 3 shows v3 local 0")).toBe(true);
  await app.press("id:hold");
  await app.press("id:reinstall");
  expect(app.shows("Mounted 4 shows v3 local 0")).toBe(true);
  await app.press("id:replay");
  expect(app.shows("Result none")).toBe(true);
});

test("closing the page retires commands and reopening mounts afresh", async () => {
  const app = await start("local", "hold", "close");
  expect(app.count("id:placed")).toBe(0);
  await app.press("id:replay");
  await app.press("id:fresh");
  expect(app.shows("Result none")).toBe(true);
  await app.press("id:open");
  expect(app.shows("Mounted 2 movies v3 local 0")).toBe(true);
});

test("peer windows and an uninstalled package use the ordinary path", async () => {
  const app = await start("hold", "peer");
  expect(app.shows("Snapshot movies v2")).toBe(true);
  await app.press("id:replay");
  await app.press("id:fresh");
  expect(app.shows("Result none")).toBe(true);
  const other = await start("hold", "uninstall");
  expect(other.texts().some((t) => /^(Mounted|Snapshot)/.test(t))).toBe(false);
  await other.press("id:replay");
  expect(other.shows("Result none")).toBe(true);
});

for (const mode of ["decline", "throw"])
  test("a mounted library view can " + mode + " and leave the snapshot", async () => {
    const app = await start("hold", mode);
    expect(app.shows("Snapshot movies v1")).toBe(true);
    await app.press("id:next");
    expect(app.shows("Snapshot movies v2")).toBe(true);
    await app.press("id:replay");
    expect(app.shows("Result none")).toBe(true);
  });

test("reload hooks hear a drawn view, and a throw rolls back", async () => {
  const app = await start("reload", "note");
  expect(app.shows("hooks drawn mounts 2")).toBe(true);
  const broken = await start("reload-throw", "note");
  expect(broken.shows("hooks failed mounts 2")).toBe(true);
  expect(broken.shows("Mounted 2 movies v1 local 0")).toBe(true);
});

test("host disposal retires the reader's commands", async () => {
  const app = await start("hold", "unmount", "replay", "fresh");
  expect(app.shows("Result none")).toBe(true);
});

for (const at of ["text", "node"]) {
  test("a mounted " + at + " that fails on a later frame leaves the snapshot", async () => {
    const app = await start("next", "hold", "break-" + at);
    expect(app.shows("Snapshot movies v2")).toBe(true);
    expect(app.texts().some((t) => t.startsWith("Mounted"))).toBe(false);
    await app.press("id:replay");
    await app.press("id:fresh");
    expect(app.shows("Result none")).toBe(true);
    await app.press("id:next");
    expect(app.shows("Snapshot movies v3")).toBe(true);
  });

  test("a reloaded " + at + " that fails on a later frame rolls back once", async () => {
    const app = await start("reload-late", "next", "break-" + at, "note");
    expect(app.shows("hooks drawn failed mounts 3")).toBe(true);
    expect(app.shows("Mounted 3 movies v2 local 0")).toBe(true);
  });
}

test("a detail page under a cover keeps its state and offers nothing", async () => {
  const app = await start("detail", "local", "hold", "cover");
  expect(app.shows("Mounted 2 movies v3 local 1")).toBe(true);
  for (const press of ["replay", "fresh", "uncover", "replay"]) await app.press("id:" + press);
  expect(app.shows("Result none")).toBe(true);
  expect(app.shows("Mounted 2 movies v4 local 1")).toBe(true);
  await app.press("id:fresh");
  expect(app.shows("Result 4:8")).toBe(true);
});
