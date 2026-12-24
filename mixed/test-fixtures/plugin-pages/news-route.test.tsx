// The host's News entry on the real rail, page and slot modules. Run with python3 mixed/test-plugin-pages.py.
import { expect, open, test } from "nsh/test";

const news = "id:destination-news", back = "id:destination-close", page = "id:news-select-0";
async function start(...steps: string[]) {
  const app = await open("./NewsRouteApp.tsx", { platform: "linux", width: 1000, height: 900 });
  await app.press("id:offer");
  for (const step of steps) await app.press(step);
  return app;
}
type App = Awaited<ReturnType<typeof start>>;
const fill = (app: App) => String(app.viewStyle("id:press-page")?.backgroundColor).toLowerCase();

test("News is off until the viewer asks, and the choice is kept", async () => {
  const app = await start();
  expect(app.shows("News off")).toBe(true);
  expect(app.count(news)).toBe(0);
  await app.press("id:news-on");
  expect(app.count(news)).toBe(1);
  await app.press("id:offer");
  expect(app.count(news)).toBe(1);
  await app.press("id:news-off");
  expect(app.count(news)).toBe(0);
});

test("a build without the switch has no News, even if it was turned on", async () => {
  const app = await open("./NewsRouteApp.tsx", { platform: "linux", width: 1000, height: 900 });
  await app.press("id:news-on");
  expect(app.shows("News on")).toBe(true);
  expect(app.count(news)).toBe(0);
  await app.press("id:offer");
  expect(app.count(news)).toBe(1);
});

test("a choice made while the saved one is still being read wins", async () => {
  const app = await start("id:choose-while-restoring");
  expect(app.shows("News on")).toBe(true);
});

/** Opens News with the keyboard on its paging control, wherever Tab finds it. */
async function onPaging() {
  for (let tabs = 1; tabs < 12; tabs++) {
    const reach = async () => {
      const app = await start("id:news-on", news);
      for (let i = 0; i < tabs; i++) await app.keyboard.press("tab");
      return app;
    };
    const probe = await reach();
    await probe.keyboard.press("enter");
    if (probe.shows("Paged 1")) return reach();
  }
  throw new Error("Tab never reached the paging control");
}

test("the keyboard stays on a control while its page of rows changes", async () => {
  const app = await onPaging();
  await app.keyboard.press("enter");
  await app.keyboard.press("enter");
  expect(app.shows("Paged 2")).toBe(true);
});

test("an update leaves the focus on Back", async () => {
  const app = await onPaging();
  await app.keyboard.press("shift+tab");
  await app.keyboard.press("a");
  expect(app.shows("Station 1")).toBe(true);
  expect(app.shows("Station 0")).toBe(false);
  await app.keyboard.press("enter");
  expect(app.shows("Paged 0")).toBe(true);
  expect(app.count(back)).toBe(0);
});

for (const [name, title] of [["builtin", "Built-in guide"], ["cinema", "Cinema guide"], ["uhf", "UHF guide"]] as const) {
  test(`${name}: News opens over the guide and both Backs return to it`, async () => {
    const app = await start("id:news-on", "id:use-" + name);
    const guide = () => app.count(title);
    expect(guide()).toBe(1);
    for (const leave of [back, "id:escape"]) {
      await app.press(news);
      expect(app.count(page)).toBe(1);
      expect(app.shows("No catalog")).toBe(true);
      await app.press(leave);
      expect(app.count(back)).toBe(0);
      expect(app.count(page)).toBe(0);
      expect(app.shows("Asked nothing")).toBe(true);
      expect(guide()).toBe(1);
    }
    expect(app.shows("Sent none")).toBe(true);
  });

  test(`${name}: paging keeps the page, a row and its menu leave it`, async () => {
    const app = await start("id:news-on", "id:use-" + name, news, "id:news-rows-down");
    expect(app.shows("Sent page")).toBe(true);
    expect(app.count(back)).toBe(1);
    await app.press("id:news-select-1");
    expect(app.shows("Sent watch 4")).toBe(true);
    expect(app.count(back)).toBe(0);
    await app.press(news);
    await app.press("id:news-menu-2");
    expect(app.shows("Sent menu 5")).toBe(true);
    expect(app.count(back)).toBe(0);
  });
}

test("a package palette reaches the page, and a broken one leaves the host's", async () => {
  const app = await start("id:news-on", "id:use-builtin", news);
  const host = fill(app);
  await app.press(back);
  await app.press("id:use-bad");
  await app.press(news);
  expect(fill(app)).toBe(host);
  await app.press(back);
  await app.press("id:use-cinema");
  await app.press(news);
  expect(fill(app) === host).toBe(false);
});

for (const change of ["id:use-uhf", "id:use-builtin", "id:news-off", "id:peer"])
  test(`${change.slice(3)} closes an open News page and its request`, async () => {
    const app = await start("id:news-on", "id:use-cinema", news, change);
    expect(app.count(back)).toBe(0);
    expect(app.shows("Asked nothing")).toBe(true);
    expect(app.shows("rolled back")).toBe(false);
  });

test("a covered guide offers News nothing", async () => {
  const app = await start("id:news-on", news, "id:cover");
  expect(app.count(page)).toBe(0);
  expect(app.count("id:news-rows-down")).toBe(0);
});

test("an empty list keeps its recovery action", async () => {
  const app = await start("id:news-on", "id:empty", news);
  expect(app.shows("No channels")).toBe(true);
  await app.press("id:news-empty");
  expect(app.shows("Sent empty")).toBe(true);
  expect(app.count(back)).toBe(0);
});

test("only the main window offers News", async () => {
  const app = await start("id:news-on", "id:peer");
  expect(app.count(news)).toBe(0);
});

test("a package cannot open the host's News, and its own takes the place", async () => {
  const app = await start("id:news-on", "id:use-foreign", "id:destination-page", "id:foreign-open");
  expect(app.shows("Sent not opened")).toBe(true);
  await app.press(back);
  await app.press("id:use-own");
  expect(app.count(news)).toBe(1);
  await app.press(news);
  expect(app.shows("Foreign page")).toBe(true);
  expect(app.shows("Asked nothing")).toBe(true);
});
