// The experience registry with real buttons and focus. Run with python3 test_experience.py.
import { expect, open, test } from "nsh/test";

async function start(...steps: string[]) {
  const app = await open("./App.tsx", { platform: "linux", width: 900, height: 700, clock: { time: 0 } });
  const read = () => JSON.parse(app.texts()[0]);
  const run = async (name: string) => { await app.press("id:do-" + name); return read(); };
  for (const step of steps) await app.press(step.startsWith("open-") ? "id:" + step : "id:do-" + step);
  return { app, run, read };
}

test("a module joins, draws and leaves", async () => {
  const { app, run } = await start("music");
  expect(app.count("id:ticker")).toBe(1);
  await app.press("id:open-songs");
  expect(app.count("id:songs")).toBe(1);
  expect(await run("theme")).toEqual([{ mode: "extend", tokens: { accent: "#ffaa00" } }, 1]);
  expect(await run("remove-music")).toBe(true);
  expect(await run("ids")).toEqual([]);
  expect(app.count("id:ticker")).toBe(0);
  expect(app.count("id:songs")).toBe(0);
  expect(app.count("id:fallback")).toBe(1);
  expect(await run("theme")).toEqual([{}, 0]);
  expect(await run("remove-music")).toBe(false);
});

test("a malformed experience is refused with the field that is wrong", async () => {
  const { run } = await start("news");
  expect(await run("invalid")).toEqual([
    ["invalid add[0]"], ["invalid add[0]"], ["invalid add[0].schema"], ["invalid add[0].id", "invalid add[0].title"],
    ["invalid add[0].destination"], ["invalid add[0].destinations[0].need"], ["invalid add[0].destinations[0].render"],
    ["duplicate add[0].destinations[1].id"], ["invalid add[0].themes[0].options"], ["invalid add[0]"],
  ]);
  expect(await run("ids")).toEqual(["headlines"]);
});

test("a part gets only what it declared and the shell knows", async () => {
  const { run } = await start();
  expect(await run("capability")).toEqual([
    ["capability add[0].capabilities[0]"], ["capability add[0].capabilities[0]"], ["capability add[0].components[0].wants[0]"],
  ]);
  expect(await run("undeclared")).toEqual(["ok", ["function", "undefined", "undefined", "undefined"]]);
});

test("the first owner of a name keeps it and nothing is dropped silently", async () => {
  const { run } = await start("music");
  const refused = await run("collisions");
  expect(refused.map((r: string[]) => r[0])).toEqual([
    "collision add[0].id", "collision add[0].songs", "collision add[0].ticker", "collision add[0].ink", "collision add[0].home"]);
  expect(await run("limit")).toEqual(["limit destinations"]);
  expect(await run("ids")).toEqual(["songs"]);
});

test("a change with one bad part changes nothing and remounts nothing", async () => {
  const { app, run } = await start("music", "news", "open-headlines");
  expect(await run("half-swap")).toEqual(["invalid add[1].id", "invalid add[1].title"]);
  expect((await run("refused-replace"))[0]).toBe("collision add[0].songs");
  expect(await run("ids")).toEqual(["songs", "headlines"]);
  expect(app.count("id:story")).toBe(1);
  expect(await run("calls")).toEqual({ "ticker mounted": 1, "open headlines": 1, "news mounted": 1 });
});

test("a swap lands whole and keeps the place of the module it replaces", async () => {
  const { run } = await start("news");
  expect(await run("swap")).toEqual(["ok", ["brief", "songs"]]);
  expect(await run("replace-news")).toBe("ok");
  expect(await run("ids")).toEqual(["headlines", "songs"]);
});

test("editing a manifest after it was accepted changes nothing", async () => {
  const { run } = await start();
  expect(await run("mutate")).toEqual(["ok", ["late"]]);
});

test("only the newest hold can remove a replaced module", async () => {
  const { run } = await start("news");
  expect(await run("replace")).toBe("ok");
  expect(await run("old-unregister")).toEqual([false, ["headlines"]]);
  expect(await run("remove-news")).toBe(true);
});

test("a service updates in place, and an optional one can leave", async () => {
  const { app, run } = await start("news", "open-headlines");
  await app.press("id:do-retitle");
  expect(app.texts()).toContain("News Evening");
  await app.press("id:inside");
  await app.press("id:do-withdraw-tune");
  await app.press("id:inside");
  expect(await run("calls")).toEqual({ "open headlines": 1, "news mounted": 1, tune: 1, "no tune": 1 });
});

test("a withdrawn need takes the page and its saved command, also after it returns", async () => {
  const { app, run } = await start("news", "open-headlines", "save", "withdraw");
  expect(app.count("id:story")).toBe(0);
  expect(app.count("id:open-headlines")).toBe(0);
  expect(await run("press-saved")).toEqual([false, true]);
  await app.press("id:do-grant");
  expect(app.count("id:open-headlines")).toBe(1);
  expect(app.count("id:story")).toBe(0);
  expect(await run("press-saved")).toEqual([false, true]);
  expect(await run("calls")).toEqual({ "open headlines": 1, "news mounted": 1 });
});

for (const how of ["flicker", "replace"])
  test(`a saved command stays retired after a ${how} within one handler`, async () => {
    const { run } = await start("news", "save", how);
    expect(await run("press-saved")).toEqual([false, true]);
    expect(await run("calls")).toEqual({});
  });

test("a grant that leaves and returns retires a command even when nothing is drawn", async () => {
  const { run } = await start();
  expect(await run("press-unseen")).toBe(1);
  await run("flicker");
  expect(await run("press-unseen")).toBe(1);
});

test("a part's body mounts once, whatever it reads", async () => {
  const { app, run } = await start("music", "retitle");
  expect(app.texts()).toContain("Ticker Morning");
  expect((await run("calls"))["ticker mounted"]).toBe(1);
});

for (const [change, opened] of [["ids", 1], ["replace-later", 0]] as const)
  test(`a held press ${opened ? "opens when nothing changed" : "does nothing once the module is replaced"}`, async () => {
    const { app, run } = await start("news", change);
    await app.dragAndHold("id:open-headlines", { x: 0, y: 0 }); // touch() does not drive presses.
    expect(app.count("id:replaced")).toBe(0);
    await app.clock!.runFor(6000);
    expect(app.count("id:replaced")).toBe(opened ? 0 : 1);
    await app.drop();
    expect((await run("calls"))["open headlines"] ?? 0).toBe(opened);
  });

test("a part that fails to draw leaves alone", async () => {
  const { app, run } = await start("broken", "open-boom");
  expect(await run("ids")).toEqual(["fine"]);
  expect(app.count("id:fallback")).toBe(1);
  await app.press("id:open-fine");
  expect(app.texts()).toContain("Fine page");
});

test("an unrelated change keeps the page mounted and the keyboard focus on it", async () => {
  const { app, run } = await start("news", "open-headlines", "arm-music");
  // Tab goes through every control, so stop at the page's own.
  for (let i = 0; i < 20 && !app.count("id:ticker"); i++) {
    await app.keyboard.press("tab");
    if (app.texts().includes("inside focused")) await app.keyboard.press("enter");
  }
  expect(app.count("id:ticker")).toBe(1);
  await app.keyboard.press("enter");
  const calls = await run("calls");
  expect([calls.tune, calls["news mounted"], calls["ticker mounted"]]).toEqual([2, 1, 2]);
});

test("a closed shell accepts nothing and retires every part", async () => {
  const { app, read } = await start("news", "keep-saved");
  expect(read()).toBe(true);
  await app.press("id:dispose");
  expect(read()).toEqual([["retired "], false]);
});

const pages = async (...steps: string[]) => {
  const app = await open("./Pages.tsx", { platform: "linux", width: 900, height: 700 });
  for (const step of steps) await app.press("id:" + step);
  return { app, state: () => app.texts()[0] };
};

async function focusPlay(app: Awaited<ReturnType<typeof open>>, state: () => string) {
  for (let i = 0; i < 20 && !state().endsWith("focus=news"); i++) await app.keyboard.press("tab");
  expect(state()).toBe("pages=news focus=news");
  await app.keyboard.press("enter");
}

test("with navigation, another module joining leaves page and focus alone", async () => {
  const { app, state } = await pages("open-news", "arm-other");
  await focusPlay(app, state);
  expect(app.count("id:open-other")).toBe(1);
  expect(state()).toBe("pages=news focus=news");
});

test("with navigation, losing the top page goes back and restores focus", async () => {
  const { app, state } = await pages("open-news", "arm-songs");
  await focusPlay(app, state);
  expect(state().startsWith("pages=news,songs ")).toBe(true);
  await app.keyboard.press("enter"); // The covered control must not push again.
  expect(state().startsWith("pages=news,songs ")).toBe(true);
  await app.press("id:withdraw");
  await app.waitUntil(() => state() === "pages=news focus=news");
  expect(app.count("id:open-songs")).toBe(0);
  await app.press("id:grant");
  expect(app.count("id:open-songs")).toBe(1);
  expect(state().startsWith("pages=news ")).toBe(true);
});

test("with navigation, a replaced module's page closes and its successor opens", async () => {
  const { app, state } = await pages("open-news", "replace-news");
  expect(state()).toBe("pages= focus=");
  await app.press("id:open-news");
  expect(state()).toBe("pages=news focus=");
});
