import { expect, open, test } from "nsh/test";

const start = async () => {
  const app = await open("./ReloadApp.tsx", { platform: "linux", width: 1100, height: 700 });
  expect(app.shows("View A")).toBe(true);
  expect(app.shows("Sports A")).toBe(true);
  await app.press("id:player");
  expect(app.shows("Player 1 taps 1")).toBe(true);
  return app;
};
type App = Awaited<ReturnType<typeof start>>;
const shows = (app: App, name: string) => {
  expect(app.shows("View " + name)).toBe(true);
  expect(app.shows("Sports " + name)).toBe(true);
  expect(app.count("id:view")).toBe(1);
  // The same shell instance, with its state.
  expect(app.shows("Player 1 taps 1")).toBe(true);
};

test("reloads replace the whole package in turn and keep the shell", async () => {
  const app = await start();
  await app.press("id:offer-B");
  shows(app, "B");
  await app.press("id:offer-C");
  shows(app, "C");
  expect(app.shows("Log [1 applied][2 applied]")).toBe(true);
});

test("a command the old package kept does nothing after the reload", async () => {
  const app = await start();
  await app.press("id:replay");
  expect(app.shows("Sent 1")).toBe(true); // The held command works until then.
  await app.press("id:offer-B");
  await app.press("id:replay");
  shows(app, "B");
  expect(app.shows("Sent 1")).toBe(true);
});

for (const [build, reason] of [
  ["broken", "failed to start, view kept"],
  ["api4", "not API 5, view kept"],
  ["empty", "no views, view kept"],
  ["unreadable", "failed to start, view kept"],
  ["half", "could not be installed, view kept"],
] as const)
  test(`${build} never replaces the view, and the next build does`, async () => {
    const app = await start();
    await app.press("id:offer-" + build);
    shows(app, "A");
    expect(app.shows(`Log [1 ${reason}]`)).toBe(true);
    await app.press("id:offer-B");
    shows(app, "B");
  });

for (const build of ["throws", "mount", "sports"])
  test(`a render error in ${build} brings back the last view that drew`, async () => {
    const app = await start();
    await app.press("id:offer-B");
    shows(app, "B");
    await app.press("id:offer-" + build);
    shows(app, "B");
    expect(app.shows("Log [1 applied][2 applied][2 failed to draw, previous view restored]")).toBe(true);
    await app.press("id:offer-C");
    shows(app, "C");
  });

test("a view that fails after drawing also gives way", async () => {
  const app = await start();
  await app.press("id:offer-later");
  expect(app.shows("View late")).toBe(true);
  await app.press("id:break");
  shows(app, "A");
});

for (const [refused, reason] of [
  ["half", "could not be installed, view kept"],
  ["broken", "failed to start, view kept"],
  ["api4", "not API 5, view kept"],
] as const)
  test(`a view kept after ${refused} still rolls back when it fails later`, async () => {
    const app = await start();
    await app.press("id:offer-later");
    expect(app.shows("View late")).toBe(true);
    await app.press("id:offer-" + refused);
    expect(app.shows("View late")).toBe(true);
    await app.press("id:break");
    shows(app, "A");
    expect(app.shows(`Log [1 applied][2 ${reason}][1 failed to draw, previous view restored]`)).toBe(true);
    await app.press("id:offer-B");
    shows(app, "B");
  });

test("the reloader stops when the host closes the session", async () => {
  const app = await start();
  await app.press("id:offer-B");
  await app.press("id:close");
  await app.press("id:offer-C");
  shows(app, "B");
  expect(app.shows("Log [1 applied]")).toBe(true);
  expect(app.shows("Asked 2")).toBe(true);
});
