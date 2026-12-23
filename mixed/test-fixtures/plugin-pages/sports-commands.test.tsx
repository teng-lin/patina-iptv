import { expect, open, test } from "nsh/test";

// watch and details of a live game, watch of a later one, and back.
const ALL = "Sent 0:11 0:12 0:12 0:13.";
const RAW = "Sent 0:13.";
const NONE = "Sent.";

const start = async (name = "A") => {
  const app = await open("./SportsApp.tsx", { platform: "linux", width: 1100, height: 700 });
  if (name !== "A") await app.press("id:offer-" + name);
  expect(app.shows("Sports " + name)).toBe(true);
  return app;
};
type App = Awaited<ReturnType<typeof start>>;
const sends = async (app: App, draw: string, expected: string) => {
  await app.press("id:" + draw);
  expect(app.shows(expected)).toBe(true);
};

for (const [name, commands] of [["A", ALL], ["R", RAW]] as const)
  test(`Sports commands of ${name} end with its package`, async () => {
    const app = await start(name);
    await sends(app, "last-" + name, commands);
    await app.press("id:offer-B");
    expect(app.shows("Sports B")).toBe(true);
    await sends(app, "last-" + name, NONE);
    await sends(app, "last-B", ALL);
  });

test("old commands end with the install, before the slot draws again", async () => {
  const app = await start();
  await app.press("id:replace-and-send");
  expect(app.shows("Sports B")).toBe(true);
  expect(app.shows(NONE)).toBe(true);
  await sends(app, "last-B", ALL);
});

test("a startup package that throws leaves no commands behind the host view", async () => {
  const app = await start();
  await app.press("id:install-T");
  expect(app.count("id:sports-built-in")).toBe(1);
  await sends(app, "last-T", NONE);
});

test("the same package installed again does not revive its old commands", async () => {
  const app = await start();
  await app.press("id:offer-B");
  await app.press("id:offer-A");
  expect(app.shows("Sports A")).toBe(true);
  await sends(app, "first-A", NONE);
  await sends(app, "last-A", ALL);
});

test("a package that throws leaves no commands and the restored one gets new ones", async () => {
  const app = await start();
  await app.press("id:offer-T");
  expect(app.shows("Sports A")).toBe(true);
  expect(app.shows("Log [1 applied][1 failed to draw, previous view restored]")).toBe(true);
  await sends(app, "last-T", NONE);
  await sends(app, "first-A", NONE);
  await sends(app, "last-A", ALL);
});

test("a draw that gives way to the host view leaves no commands", async () => {
  const app = await start();
  await app.press("id:offer-N");
  expect(app.count("id:sports-built-in")).toBe(1);
  await sends(app, "last-N", NONE);
});

test("a package that cannot be installed leaves the running commands alone", async () => {
  const app = await start();
  await app.press("id:offer-half");
  expect(app.shows("Log [1 could not be installed, view kept]")).toBe(true);
  expect(app.shows("Sports A")).toBe(true);
  await sends(app, "first-A", ALL);
});

test("a new frame ends the commands of the last draw", async () => {
  const app = await start();
  await app.press("id:refresh");
  expect(app.shows("Draw 1")).toBe(true);
  await sends(app, "first-A", NONE);
  await sends(app, "last-A", ALL);
});

test("a failed draw in one window leaves the other window's commands alone", async () => {
  const app = await start();
  await app.press("id:second-window");
  expect(app.shows("Sports A")).toBe(true);
  await app.press("id:install-P");
  expect(app.count("id:sports-plugin")).toBe(1);
  expect(app.count("id:sports-built-in")).toBe(1);
  await sends(app, "last-P", ALL);
});
