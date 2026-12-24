import { expect, open, test } from "nsh/test";
const preview = (width = 1280, height = 720) =>
  open("./App.tsx", { width, height, clock: { time: 0 } });

test("duplicate channel names have independent selection and menus", async () => {
  const app = await preview();
  await app.waitFor("id:trial-select-1");
  expect(app.accessibility("id:trial-select-1")?.selected).toBe(false);
  expect(app.count("id:trial-select-1-selected")).toBe(0);
  expect(app.accessibility("id:trial-select-1")?.label).toBe("Twin · PLAYING · Journal 1");
  expect(app.count("id:trial-select-1-playing")).toBe(1);
  expect(app.count("id:trial-select-0-playing")).toBe(0);
  expect(app.accessibility("id:trial-select-3")?.disabled).toBe(true);
  await app.press("id:trial-select-1");
  expect(app.texts()).toContain("normal selected 1");
  await app.press("id:trial-options-0");
  expect(app.texts()).toContain("Options 0");
  await app.press("id:swap");
  await app.press("id:trial-select-1");
  expect(app.texts()).toContain("swap selected 1");
});

test("no guide toolbar or page controls", async () => {
  const app = await preview(640, 480);
  await app.waitFor("id:trial-row-0");
  for (const id of ["rail", "groups", "all", "earlier", "later", "now", "up", "down"])
    expect(app.count("id:press-" + id)).toBe(0);
});

test("each station uses its own supplied logo or fallback and renews on replacement", async () => {
  const app = await preview();
  await app.waitFor("id:station-logo-0");
  expect(app.count("id:station-logo-0 >> id:fixture-logo-0")).toBe(1);
  expect(app.count("id:station-logo-1 >> id:fixture-logo-1")).toBe(1);
  expect(app.count("id:station-logo-2 >> text:ST")).toBe(1);
  await app.press("id:swap");
  expect(app.texts()).toContain("swap icon 0");
  expect(app.texts().includes("normal icon 0")).toBe(false);
});

test("cover withdraws actions and empty state offers refresh", async () => {
  const app = await preview();
  await app.press("id:cover");
  expect(app.count("id:trial-select-0")).toBe(0);
  await app.press("id:empty");
  await app.press("id:press-empty");
  expect(app.texts()).toContain("Reload");
});

test("snapshot gap keeps channel usable and drops placeholder time", async () => {
  const app = await preview();
  await app.press("id:snapshot");
  expect(app.texts()).toContain("Schedule unavailable");
  expect(app.texts().includes("bogus")).toBe(false);
  await app.press("id:trial-select-2");
  expect(app.texts()).toContain("snapshot selected 2");
});

test("browsing past the playing station keeps its marker and column at phone width", async () => {
  const app = await preview(390, 600);
  await app.waitFor("id:trial-select-0-focus");
  await app.keyboard.press("ArrowDown");
  await app.waitFor("id:trial-select-1-focus");
  await app.keyboard.press("ArrowDown");
  await app.waitFor("id:trial-select-2-focus");
  expect(app.count("id:trial-select-1-focus")).toBe(0);
  expect(app.shows("id:trial-select-1-playing")).toBe(true);
  expect(app.count("id:trial-select-2-playing")).toBe(0);
  expect(app.layout("id:airtime-1-current")!.x).toBe(app.layout("id:airtime-0-current")!.x);
});

test("host focus follows Down then Up", async () => {
  const app = await preview(640, 480);
  await app.waitFor("id:trial-guide");
  for (let i = 0; i < 8; i++) await app.keyboard.press("ArrowDown");
  expect(app.shows("id:trial-focus >> text:Studio 8")).toBe(true);
  await app.keyboard.press("ArrowUp");
  expect(app.shows("id:trial-focus >> text:Studio 7")).toBe(true);
});
for (const [width, height] of [
  [1280, 720],
  [640, 480],
  [768, 1024],
]) {
  test("visible focus and separate targets " + width, async () => {
    const app = await preview(width, height);
    await app.waitFor("id:trial-row-0");
    for (let i = 0; i < (width === 1280 ? 5 : 3); i++) {
      const row = app.layout("id:trial-row-" + i)!;
      const select = app.layout("id:trial-select-" + i)!;
      expect(
        !row.hidden && !row.clipped && row.height >= 48 && row.y >= 0 && row.y + row.height <= height,
      ).toBe(true);
      if (i !== 3) {
        const menu = app.layout("id:trial-options-" + i)!;
        expect(
          select.x + select.width <= menu.x && menu.width >= 48 && menu.x + menu.width <= width,
        ).toBe(true);
      }
      expect(
        app.shows(
          "id:trial-row-" +
            i +
            " >> text:" +
            (i === 4 ? "Unnamed station" : i < 2 ? "Twin" : "Studio " + i),
        ),
      ).toBe(true);
    }
    expect(app.count("id:trial-options-3")).toBe(0);
    for (let i = 0; i < 8; i++) await app.keyboard.press("ArrowDown");
    expect(app.layout("id:trial-row-8")?.clipped).toBe(false);
    await app.press("id:palette");
    await app.waitFor("text:Day");
    expect(app.shows("id:trial-focus >> text:Studio 8")).toBe(true);
    expect(app.layout("id:trial-row-8")?.clipped).toBe(false);
    await app.press("id:trial-select-8");
    expect(app.texts()).toContain("day selected 8");
    for (let i = 0; i < 8; i++) await app.keyboard.press("ArrowUp");
    await app.press("id:trial-options-0");
    expect(app.texts()).toContain("Options 0");
  });
}
test("panel insets the compact guide, close restores comparison", async () => {
  const app = await preview(640, 480);
  await app.press("id:panel");
  expect(app.layout("id:trial-row-0")!.x >= 256).toBe(true);
  expect(app.shows("id:trial-row-0 >> text:Journal 0")).toBe(true);
  await app.press("id:press-close");
  expect(app.layout("id:trial-row-0")!.x < 256).toBe(true);
  expect(app.texts()).toContain("17:30");
});

test("gap and unnamed station stay reachable", async () => {
  const app = await preview();
  await app.waitFor("id:trial-guide");
  for (let i = 0; i < 2; i++) await app.keyboard.press("ArrowDown");
  expect(app.shows("id:trial-focus >> text:Studio 2")).toBe(true);
  await app.press("id:trial-select-2");
  expect(app.texts()).toContain("normal selected 2");
  for (let i = 0; i < 2; i++) await app.keyboard.press("ArrowDown");
  expect(app.shows("id:trial-focus >> text:Unnamed station")).toBe(true);
  await app.press("id:trial-select-4");
  expect(app.texts()).toContain("normal selected 4");
});

test("hour and half hour align, adjacent cells touch, missing EPG has no invented cell", async () => {
  const app = await preview();
  await app.waitFor("id:press-ruler");
  expect(app.texts()).toContain("17:00");
  expect(app.texts()).toContain("17:30");
  expect(app.texts()).toContain("18:00");
  const ruler = app.layout("id:press-ruler")!,
    first = app.layout("id:airtime-0-current")!,
    next = app.layout("id:airtime-0-next")!;
  expect(Math.abs(first.x - ruler.x) < 1.1).toBe(true);
  expect(Math.abs(first.width - (ruler.width * 2) / 3) < 1.1).toBe(true);
  expect(Math.abs(first.x + first.width - next.x) < 1.1).toBe(true);
  expect(app.count("id:airtime-2-current")).toBe(0);
  expect(app.count("id:airtime-2-next")).toBe(0);
});

test("one mounted guide repaints from the host palette without losing focus", async () => {
  const app = await preview();
  await app.waitFor("id:trial-select-0");
  await app.keyboard.press("ArrowDown");
  await app.waitFor("id:trial-focus >> text:Journal 1");
  const fill = (id: string) => app.viewStyle("id:" + id)?.backgroundColor;
  const night = fill("trial-select-1-surface");
  expect(fill("press-page")).toBe("#101820ff");
  expect(fill("airtime-1-current")).toBe("#74e4c4ff");
  await app.press("id:palette");
  await app.waitFor("text:Day");
  expect(fill("press-page")).toBe("#fffaf1ff");
  expect(fill("press-mark")).toBe("#873311ff");
  expect(fill("airtime-1-current")).toBe("#873311ff");
  expect(fill("trial-select-1-surface") !== night).toBe(true);
  expect(app.shows("id:trial-focus >> text:Journal 1")).toBe(true);
  expect(app.texts()).toContain("Idle");
  await app.press("id:trial-select-1");
  expect(app.texts()).toContain("day selected 1");
  await app.press("id:palette");
  await app.waitFor("text:Night");
  expect(fill("trial-select-1-surface")).toBe(night);
  expect(fill("airtime-1-current")).toBe("#74e4c4ff");
  await app.press("id:trial-select-1");
  expect(app.texts()).toContain("normal selected 1");
});

test("a palette revision retires a held offer even with the same channel", async () => {
  const app = await open("./App.tsx", {
    width: 1280,
    height: 720,
    platform: "linux",
    clock: { time: 0 },
  });
  await app.waitFor("id:trial-select-0");
  for (const target of ["trial-select-0", "trial-options-0"]) {
    await app.dragAndHold("id:" + target, { x: 0, y: 0 }, { hold: 80 });
    await app.keyboard.press("ArrowRight");
    await app.waitFor(target === "trial-select-0" ? "text:Day" : "text:Night");
    await app.drop();
    expect(app.texts()).toContain("Idle");
  }
  await app.dragAndHold("id:trial-select-0", { x: 0, y: 0 }, { hold: 80 });
  await app.drop();
  expect(app.texts()).toContain("normal selected 0");
});

test("a composed header and snapshot use the same host theme", async () => {
  const app = await preview(640, 480);
  await app.press("id:palette");
  await app.press("id:embed");
  await app.waitFor("text:Desk 1");
  expect(app.viewStyle("id:press-page")?.backgroundColor).toBe("#fffaf1ff");
  await app.press("id:trial-options-0");
  expect(app.texts()).toContain("Options 0");
  await app.press("id:palette");
  await app.waitFor("text:Night");
  expect(app.shows("text:Desk 1")).toBe(true);
  expect(app.viewStyle("id:press-page")?.backgroundColor).toBe("#101820ff");
  await app.press("id:palette");
  await app.waitFor("text:Day");
  await app.press("id:snapshot");
  await app.waitFor("text:day icon 0");
  expect(app.count("text:Desk 1")).toBe(0);
  expect(app.viewStyle("id:press-page")?.backgroundColor).toBe("#fffaf1ff");
  await app.press("id:trial-select-0");
  expect(app.texts()).toContain("day selected 0");
});
