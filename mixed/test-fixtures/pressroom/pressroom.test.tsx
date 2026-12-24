// Headless tests for mixed/Pressroom.tsx. Run with python3 mixed/test-pressroom.py.
import { expect, open, test } from "nsh/test";

const preview = (width = 1280, height = 720) =>
  open("./App.tsx", { width, height, platform: "linux", clock: { time: 0 } });

test("duplicate channel names have independent selection, menus, and disabled unavailable row", async () => {
  const app = await preview();
  await app.waitFor("id:news-select-1");
  expect(app.accessibility("id:news-select-1")?.selected).toBe(true);
  expect(app.accessibility("id:news-select-3")?.disabled).toBe(true);
  expect(app.count("id:news-menu-3")).toBe(0);
  await app.press("id:news-select-1");
  expect(app.texts()).toContain("cinema-v1-normal selected 1");
  await app.press("id:news-menu-0");
  expect(app.texts()).toContain("cinema-v1-normal options 0");
  await app.press("id:bump");
  await app.press("id:news-select-1");
  expect(app.texts()).toContain("cinema-v2-normal selected 1");
});

test("no guide toolbar, page controls, or self-drawn Back button", async () => {
  const app = await preview(640, 480);
  await app.waitFor("id:press-row-0");
  for (const id of ["rail", "groups", "all", "earlier", "later", "now", "up", "down", "back"]) {
    expect(app.count("id:press-" + id)).toBe(0);
  }
  expect(app.count("id:press-close")).toBe(0);
  expect(app.count("id:destination-close")).toBe(0);
});

test("shows listName and station initials without requiring logo", async () => {
  const app = await preview();
  await app.waitFor("id:press-list");
  expect(app.count("id:press-list")).toBe(1);
  expect(app.shows("All channels")).toBe(true);
  expect(app.count("id:press-logo-0 >> text:TW")).toBe(1);
  expect(app.count("id:press-logo-2 >> text:ST")).toBe(1);
});

test("cover withdraws view and actions; empty state offers refresh or disabled refresh", async () => {
  const app = await preview();
  await app.waitFor("id:news-select-0");
  await app.press("id:mode-cover");
  expect(app.count("id:press-page")).toBe(0);
  expect(app.count("id:news-select-0")).toBe(0);
  expect(app.count("id:news-rows-up")).toBe(0);
  expect(app.count("id:news-rows-down")).toBe(0);
  await app.press("id:mode-empty");
  await app.waitFor("id:news-empty");
  expect(app.accessibility("id:news-empty")?.disabled).toBe(false);
  await app.press("id:news-empty");
  expect(app.texts()).toContain("cinema-v3-empty reload");
  await app.press("id:mode-empty-disabled");
  await app.waitFor("id:news-empty");
  expect(app.accessibility("id:news-empty")?.disabled).toBe(true);
});

test("gap drops placeholder timeSpan and unnamed station stays reachable", async () => {
  const app = await preview();
  await app.waitFor("id:press-root");
  expect(app.texts().includes("bogus")).toBe(false);
  for (let i = 0; i < 2; i++) await app.keyboard.press("ArrowDown");
  expect(app.shows("id:press-focus >> text:Studio 2")).toBe(true);
  expect(app.shows("id:press-focus >> text:Schedule unavailable")).toBe(true);
  await app.press("id:news-select-2");
  expect(app.texts()).toContain("cinema-v1-normal selected 2");
  for (let i = 0; i < 2; i++) await app.keyboard.press("ArrowDown");
  expect(app.shows("id:press-focus >> text:Unnamed station")).toBe(true);
  await app.press("id:news-select-4");
  expect(app.texts()).toContain("cinema-v1-normal selected 4");
});

test("hour and half hour align, adjacent cells touch, missing EPG has no invented cell", async () => {
  const app = await preview();
  await app.waitFor("id:press-ruler");
  expect(app.texts()).toContain("17:00");
  expect(app.texts()).toContain("17:30");
  expect(app.texts()).toContain("18:00");
  const ruler = app.layout("id:press-ruler")!;
  const first = app.layout("id:press-airtime-0-current")!;
  const next = app.layout("id:press-airtime-0-next")!;
  expect(Math.abs(first.x - ruler.x) < 1.1).toBe(true);
  expect(Math.abs(first.width - (ruler.width * 2) / 3) < 1.1).toBe(true);
  expect(Math.abs(first.x + first.width - next.x) < 1.1).toBe(true);
  expect(app.count("id:press-airtime-2-current")).toBe(0);
  expect(app.count("id:press-airtime-2-next")).toBe(0);
});

test("one mounted view repaints across Cinema, UHF, and Built-in host palettes without losing focus", async () => {
  const app = await preview();
  await app.waitFor("id:news-select-0");
  await app.keyboard.press("ArrowDown");
  await app.waitFor("id:press-focus >> text:Journal 1");
  const fill = (id: string) => app.viewStyle("id:" + id)?.backgroundColor;
  const cinemaSurface = fill("news-select-1-surface");
  expect(fill("press-page")).toBe("#101820ff");
  expect(fill("press-mark")).toBe("#74e4c4ff");
  expect(fill("press-airtime-1-current")).toBe("#74e4c4ff");

  await app.press("id:cycle-palette");
  await app.waitFor("text:Route:uhf");
  expect(fill("press-page")).toBe("#fff8ecff");
  expect(fill("press-mark")).toBe("#873311ff");
  expect(fill("press-airtime-1-current")).toBe("#873311ff");
  expect(fill("news-select-1-surface") !== cinemaSurface).toBe(true);
  expect(app.shows("Breaking Desk")).toBe(true);
  expect(app.shows("id:press-focus >> text:Journal 1")).toBe(true);
  expect(app.texts()).toContain("Idle");
  await app.press("id:news-select-1");
  expect(app.texts()).toContain("uhf-v2-normal selected 1");

  await app.press("id:cycle-palette");
  await app.waitFor("text:Route:builtin");
  expect(fill("press-page")).toBe("#141c21ff");
  expect(fill("press-mark")).toBe("#3ba7ffff");
  expect(fill("press-airtime-1-current")).toBe("#3ba7ffff");
  await app.press("id:news-select-1");
  expect(app.texts()).toContain("builtin-v3-normal selected 1");
});

test("a palette revision retires a held offer even with the same channel", async () => {
  const app = await preview();
  await app.waitFor("id:news-select-0");
  for (const target of ["news-select-0", "news-menu-0"]) {
    await app.dragAndHold("id:" + target, { x: 0, y: 0 }, { hold: 80 });
    await app.keyboard.press("ArrowRight");
    await app.waitFor(target === "news-select-0" ? "text:Route:uhf" : "text:Route:builtin");
    await app.drop();
    expect(app.texts()).toContain("Idle");
  }
  await app.dragAndHold("id:news-select-0", { x: 0, y: 0 }, { hold: 80 });
  await app.drop();
  expect(app.texts()).toContain("builtin-v3-normal selected 0");
});

for (const [width, height] of [
  [1280, 720],
  [640, 480],
  [768, 1024],
]) {
  test("visible focus and separate targets " + width, async () => {
    const app = await preview(width, height);
    await app.waitFor("id:press-row-0");
    for (let i = 0; i < (width === 1280 ? 5 : 3); i++) {
      const row = app.layout("id:press-row-" + i)!;
      const select = app.layout("id:news-select-" + i)!;
      expect(
        !row.hidden && !row.clipped && row.height >= 48 && row.y >= 0 && row.y + row.height <= height,
      ).toBe(true);
      if (i !== 3) {
        const menu = app.layout("id:news-menu-" + i)!;
        expect(
          select.x + select.width <= menu.x && menu.width >= 48 && menu.x + menu.width <= width,
        ).toBe(true);
      }
    }
    for (let i = 0; i < 8; i++) await app.keyboard.press("ArrowDown");
    expect(app.layout("id:press-row-8")?.clipped).toBe(false);
    expect(app.shows("id:press-focus >> text:Studio 8")).toBe(true);
  });
}

test("panel insets compact guide and close restores comparison", async () => {
  const app = await preview(640, 480);
  await app.press("id:mode-panel");
  expect(app.layout("id:press-row-0")!.x >= 256).toBe(true);
  expect(app.shows("id:press-row-0 >> text:Journal 0")).toBe(true);
  await app.press("id:press-close");
  expect(app.layout("id:press-row-0")!.x < 256).toBe(true);
  expect(app.texts()).toContain("17:30");
});

test("focusable callback registers focus key on tabbing to row control", async () => {
  const app = await preview();
  await app.waitFor("id:news-select-0");
  await app.keyboard.press("Tab");
  expect(app.shows("FocusKey:news-rows-up")).toBe(true);
});

test("strict pF NewsFrame subset renders, pages, and selects without optional Guide fields", async () => {
  const app = await preview();
  await app.waitFor("id:news-select-0");
  await app.press("id:mode-news-only");
  await app.waitFor("text:News Only");
  expect(app.count("id:press-close")).toBe(0);
  expect(app.shows("id:press-focus >> text:Twin")).toBe(true);
  expect(app.shows("id:press-focus >> text:Journal 0")).toBe(true);
  await app.press("id:news-rows-down");
  expect(app.shows("Wheel:PD")).toBe(true);
  await app.press("id:news-rows-up");
  expect(app.shows("Wheel:PDPU")).toBe(true);
  await app.press("id:news-select-0");
  expect(app.texts()).toContain("cinema-v2-news-only selected 0");
});
