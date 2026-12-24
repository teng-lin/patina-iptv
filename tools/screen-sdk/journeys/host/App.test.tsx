// Journeys for any API 5 design. Everything is found by what a viewer or a
// screen reader gets, never by a design's own test IDs. Names are the evidence
// IDs in ranks.json.
import { expect, open, test, type AccessibilityNode, type App } from "nsh/test";

const start = () => open("./App.tsx", { width: 1280, height: 720, platform: "linux" });
const scene = (app: App, name: string) => app.press("id:scene-" + name);

function journal(app: App): string[] {
  const text = app.texts().find((line) => line.startsWith("journal:"));
  if (text === undefined) throw new Error("the synthetic host is not on screen");
  return text.slice(8).split("|").filter(Boolean);
}

/** Waits until one text matching `pattern` is inside the window and cut by no scroller. */
async function readable(app: App, pattern: string) {
  const at = `id:design >> text:/${pattern}/`;
  const seen = () => Array.from({ length: app.count(at) }, (_, i) => app.layout(`${at} >> nth=${i}`)).some((box) =>
    box && !box.hidden && !box.clipped && box.x >= 0 && box.y >= 0 && box.x + box.width <= 1280 && box.y + box.height <= 720);
  await app.waitUntil(seen, { timeout: 1500 }).catch(() => {});
  expect(seen() ? "" : `/${pattern}/ is not whole on screen`).toBe("");
}

function nodes(app: App): AccessibilityNode[] {
  const all = (node: AccessibilityNode | null): AccessibilityNode[] => node ? [node, ...node.children.flatMap(all)] : [];
  return all(app.accessibility("id:design"));
}

/** Presses the `index`th main button named after `title`, leaving out its options button. */
async function choose(app: App, title: RegExp, index = 0) {
  const names = nodes(app).filter((n) => n.role === "button" && !n.disabled && title.test(n.name) && !/options|menu|more/i.test(n.name)).map((n) => n.name);
  const name = names[index];
  if (name === undefined) throw new Error(`no enabled button ${index} for ${title}: ${JSON.stringify(names)}`);
  const same = names.slice(0, index).filter((n) => n === name).length;
  const quoted = name.replace(/[.*+?^${}()|[\]\\/]/g, "\\$&");
  await app.press(`id:design >> role:button[/^${quoted}$/] >> nth=${same}`);
}

const CHANNELS = ["Amber", "Birch", "Cobalt", "Dune", "Ember", "Fjord", "Grove", "Haven", "Islet"];

test("LIVE03.browse-dispatches-nothing", async () => {
  const app = await start();
  for (let i = 0; i < 9; i++) await scene(app, "focus-" + i);
  await readable(app, "Islet One");
  expect(journal(app)).toEqual([]);
  // Control: the journal does hear this design.
  await choose(app, /Islet One/);
  expect(journal(app)).toEqual(["select 9"]);
});

test("LIVE03.focused-station-readable", async () => {
  const app = await start();
  for (let i = 0; i < 9; i++) {
    await scene(app, "focus-" + i);
    await readable(app, CHANNELS[i] + " One");
    await readable(app, "Early Report " + (i + 1));
  }
});

test("LIVE03.playing-station-named", async () => {
  // Focus is on the sixth station both times. Only the first row's playing flag differs.
  const app = await start();
  const said = () => JSON.stringify([app.texts().filter((t) => !t.startsWith("journal:")), nodes(app).map((n) => [n.name, n.selected, n.value, n.description])]);
  await scene(app, "focus-5");
  await readable(app, "Fjord One");
  const playing = said();
  await scene(app, "none-playing");
  await readable(app, "Fjord One");
  expect(said() === playing ? "nothing readable marks the playing station" : "").toBe("");
});

test("GUIDE02.future-programme-readable", async () => {
  const app = await start();
  await scene(app, "focus-3");
  await scene(app, "later-3");
  await readable(app, "Dune One");
  await readable(app, "Night Match 4");
  await readable(app, "20:00");
  expect(journal(app)).toEqual([]);
});

test("GUIDE02.future-not-called-current", async () => {
  const app = await start();
  await scene(app, "later-3");
  await readable(app, "Night Match 4");
  const claims = [...app.texts(), ...nodes(app).map((n) => n.name)].filter((t) => /\bon now\b|\bnow playing\b|\blive now\b/i.test(t));
  expect(claims).toEqual([]);
});

test("EPISODES04.same-name-other-season", async () => {
  const app = await start();
  await scene(app, "season-2");
  await choose(app, /The Crossing/);
  await scene(app, "season-1");
  await choose(app, /The Crossing/);
  expect(journal(app)).toEqual(["play S2E3", "play S1E3"]);
});

test("EPISODES01.season-switch", async () => {
  const app = await start();
  await scene(app, "season-1");
  await readable(app, "Harbor Lights");
  await choose(app, /Season 2/);
  expect(journal(app)).toEqual(["season 2"]);
  await scene(app, "season-2");
  await readable(app, "Second Dawn");
  expect(app.count("id:design >> text:/Harbor Lights/")).toBe(0);
  await readable(app, "Season 2");
  expect(nodes(app).filter((n) => /Season \d/.test(n.name) && n.selected).map((n) => n.name.match(/Season \d/)![0])).toEqual(["Season 2"]);
});

test("FILM02.resume-is-its-own-action", async () => {
  const app = await start();
  await scene(app, "film");
  await readable(app, "Generated Aurora");
  await choose(app, /^Resume/);
  expect(journal(app)).toEqual(["resume"]);
});

test("MOVIES01.category-and-results", async () => {
  const app = await start();
  await scene(app, "comedies");
  await readable(app, "Family comedy");
  await readable(app, "Quince");
  for (const title of ["Quince", "Rhubarb", "Saffron", "Tamarind", "Umbra", "Vetiver"]) {
    expect(nodes(app).some((n) => n.name.includes(title)) ? "" : title + " is missing").toBe("");
  }
  await choose(app, /Saffron/);
  expect(journal(app)).toEqual(["open Saffron"]);
});

test("REC02.same-title-told-apart", async () => {
  const app = await start();
  await scene(app, "recordings");
  await readable(app, "Generated Evening News");
  await readable(app, "22:00");
  await readable(app, "18:00");
  await choose(app, /Evening News/, 0);
  expect(journal(app)).toEqual(["play 22:00"]);
});
