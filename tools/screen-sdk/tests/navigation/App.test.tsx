// Page history over a synthetic native ticket: answered at once, answered later, and in a NavStack. Run with python3 test_navigation.py.
import { expect, open, test as define } from "nsh/test";

for (const [entry, drawn] of [["./App.tsx", "plain"], ["./Later.tsx", "later"], ["./Native.tsx", "NavStack"]]) {
const test = (name: string, run: () => Promise<void>) => define(`${drawn}: ${name}`, run);
async function start(...steps: string[]) {
  const app = await open(entry, { platform: "linux", width: 900, height: 1200, clock: {} });
  const press = async (...ids: string[]) => { for (const id of ids) await app.press("id:" + id); };
  const state = () => app.texts()[0];
  const log = () => app.texts().find((text) => text.startsWith("log="));
  const focus = () => app.texts().find((text) => text.startsWith("focus="));
  // Tab goes through every control, so stop at the wanted one.
  const tabTo = async (id: string) => {
    for (let i = 0; i < 40 && focus() !== "focus=" + id; i++) await app.keyboard.press("tab");
    expect(focus()).toBe("focus=" + id);
  };
  await press(...steps);
  return { app, press, state, log, focus, tabTo };
}
const three = ["open-songs", "songs-albums", "albums-lyrics"];

test("each page has its own ticket and native Back returns one page at a time", async () => {
  const t = await start(...three);
  expect(t.state()).toBe("pages=songs,albums,lyrics ticket=3");
  await t.press("native-back");
  expect(t.state()).toBe("pages=songs,albums ticket=4");
  await t.press("native-back");
  expect(t.state()).toBe("pages=songs ticket=5");
  await t.press("native-back");
  expect(t.state()).toBe("pages= ticket=0");
  await t.press("native-back");
  expect(t.state()).toBe("pages= ticket=0");
});

test("the page's Back button takes the same path and gives the last ticket back", async () => {
  const t = await start("open-songs", "songs-albums", "albums-back");
  expect(t.state()).toBe("pages=songs ticket=3");
  await t.press("songs-back");
  expect(t.state()).toBe("pages= ticket=0");
  expect(t.log()).toBe("log=open true;close 3;");
});

test("the page below keeps its state", async () => {
  const t = await start("open-songs", "songs-count", "songs-count", "songs-albums", "native-back");
  expect(t.app.shows("text:songs live 2")).toBe(true);
});

test("Escape is left to native code", async () => {
  const t = await start("open-songs", "songs-albums");
  await t.app.keyboard.press("escape");
  expect(t.state()).toBe("pages=songs,albums ticket=2");
});

test("replace takes the place of the page", async () => {
  const t = await start("open-songs", "songs-albums", "albums-swap");
  expect(t.state()).toBe("pages=songs,lyrics ticket=3");
  await t.press("native-back");
  expect(t.state()).toBe("pages=songs ticket=4");
});

test("a new open starts a new history", async () => {
  const t = await start("open-songs", "songs-lyrics", "open-albums");
  expect(t.state()).toBe("pages=albums ticket=3");
  await t.press("native-back");
  expect(t.state()).toBe("pages= ticket=0");
});

for (const change of ["cover", "remount"])
  test(`${change} closes every page for good`, async () => {
    const t = await start("open-songs", "songs-albums", change);
    expect(t.state()).toBe("pages= ticket=0");
    await t.press("uncover");
    expect(t.state()).toBe("pages= ticket=0");
    await t.press("open-songs");
    expect(t.state()).toBe("pages=songs ticket=3");
  });

test("a page shows only once native code has accepted it, and nothing works meanwhile", async () => {
  const t = await start("open-songs", "hold", "songs-albums");
  expect(t.state()).toBe("pages=songs ticket=1");
  expect(t.app.shows("text:songs idle 0")).toBe(true);
  await t.press("songs-back", "songs-lyrics", "answer");
  expect(t.state()).toBe("pages=songs,albums ticket=2");
});

test("Back during a push takes the push back", async () => {
  const t = await start("open-songs", "hold", "songs-albums", "native-back", "answer");
  expect(t.state()).toBe("pages=songs ticket=3");
  expect(t.app.shows("text:songs live 0")).toBe(true);
});

test("cover during a push closes everything, and a late answer changes nothing", async () => {
  const t = await start("open-songs", "hold", "songs-albums", "cover", "answer", "uncover");
  expect(t.state()).toBe("pages= ticket=0");
});

test("without an answer the pages close, and a late one is given back", async () => {
  const t = await start("open-songs", "songs-albums", "hold", "native-back");
  await t.app.wait(1500);
  expect(t.state()).toBe("pages= ticket=0");
  await t.press("answer");
  expect(t.state()).toBe("pages= ticket=0");
});

test("a page withdrawn before it was accepted never shows", async () => {
  const t = await start("open-songs", "hold", "songs-albums", "withdraw-albums", "answer");
  expect(t.state()).toBe("pages=songs ticket=3");
});

test("nothing opens under cover", async () => {
  const t = await start("cover", "open-songs");
  expect(t.state()).toBe("pages= ticket=0");
  expect(t.log()).toBe("log=open false;");
  // The next ticket is the first one, so native code was not even asked.
  await t.press("uncover", "open-songs");
  expect(t.state()).toBe("pages=songs ticket=1");
});

test("another owner's ticket closes the pages and stays", async () => {
  const t = await start("open-songs", "songs-albums", "other-owner");
  expect(t.state()).toBe("pages= ticket=900");
});

test("a refused page closes the history, because native Back has let go of it", async () => {
  const t = await start("open-songs", "refuse", "songs-albums");
  await t.app.wait(1500);
  expect(t.state()).toBe("pages= ticket=0");
});

test("a refused return closes the history", async () => {
  const t = await start("open-songs", "songs-albums", "refuse", "native-back");
  await t.app.wait(1500);
  expect(t.state()).toBe("pages= ticket=0");
});

test("a withdrawn top page gives way to the one below under a new ticket", async () => {
  const t = await start("open-songs", "songs-albums", "withdraw-albums");
  expect(t.state()).toBe("pages=songs ticket=3");
});

test("a withdrawn lower page leaves the top one alone", async () => {
  const t = await start("open-songs", "songs-albums", "albums-count", "withdraw-songs");
  expect(t.state()).toBe("pages=albums ticket=2");
  expect(t.app.shows("text:albums live 1")).toBe(true);
  await t.press("native-back");
  expect(t.state()).toBe("pages= ticket=0");
});

test("withdrawing everything closes everything", async () => {
  const t = await start("open-songs", "songs-albums", "withdraw-all");
  expect(t.state()).toBe("pages= ticket=0");
  await t.press("open-songs");
  expect(t.state()).toBe("pages= ticket=0");
});

test("a destination that is not installed is refused and the page stays", async () => {
  const t = await start("open-songs", "songs-missing");
  expect(t.state()).toBe("pages=songs ticket=1");
  expect(t.log()).toBe("log=open true;missing false;");
});

test("commands of a page that is not on top do nothing", async () => {
  const t = await start("open-songs", "songs-albums", "stale-commands");
  expect(t.state()).toBe("pages=songs,albums ticket=2");
});

test("disposal gives the ticket back once and ends every command", async () => {
  const t = await start("open-songs", "songs-albums", "dispose");
  expect(t.state()).toBe("pages= ticket=0");
  expect(t.log()).toBe("log=open true;close 2;");
  await t.press("all-commands");
  expect(t.state()).toBe("pages= ticket=0");
  expect(t.log()).toBe("log=open true;close 2;");
});

test("the history is bounded and keeps the newest pages", async () => {
  const t = await start("open-songs");
  for (let i = 0; i < 9; i++) await t.press(i ? "lyrics-albums" : "songs-albums", "albums-lyrics");
  const names = t.state().replace(/pages=(.*) ticket.*/, "$1").split(",");
  expect(names.length).toBe(16);
  expect(names.slice(-2).join()).toBe("albums,lyrics");
  expect(names.includes("songs")).toBe(false);
});

for (const [how, back] of [["native Back", "native-back"], ["the page's Back", "albums-back"], ["a withdrawal", "withdraw-albums"]])
  test(`focus returns to the control the user left, after ${how}`, async () => {
    const t = await start("open-songs");
    await t.tabTo("songs-b");
    await t.press("songs-albums", back);
    expect(t.focus()).toBe("focus=songs-b");
  });

test("a covered control loses the focus, so Enter cannot press it", async () => {
  const t = await start("open-songs");
  await t.tabTo("songs-b");
  await t.app.keyboard.press("enter");
  expect(t.state()).toBe("pages=songs,albums ticket=2");
  expect(t.log()).toBe("log=open true;pressed songs-b;");
  expect(t.focus()).toBe("focus=");
  await t.app.keyboard.press("enter");
  expect(t.log()).toBe("log=open true;pressed songs-b;");
  await t.press("native-back");
  expect(t.focus()).toBe("focus=songs-b");
});

test("focus follows the content when the page below was reordered and redrawn", async () => {
  const t = await start("open-songs");
  await t.tabTo("songs-b");
  await t.press("songs-albums", "reorder", "redraw", "native-back");
  expect(t.focus()).toBe("focus=songs-b");
});

test("focus follows a control that moved to another part of the page", async () => {
  const t = await start("open-songs");
  await t.tabTo("songs-b");
  await t.press("songs-albums", "move-b", "native-back");
  expect(t.focus()).toBe("focus=songs-moved");
});

test("focus does not move to a neighbour when the control is gone", async () => {
  const t = await start("open-songs");
  await t.tabTo("songs-b");
  await t.press("songs-albums", "drop-b", "native-back");
  expect(t.state()).toBe("pages=songs ticket=3");
  expect(t.focus()).toBe("focus=");
});

test("a page that never had the focus does not take it", async () => {
  const t = await start("open-songs", "songs-albums", "native-back");
  expect(t.focus()).toBe("focus=");
});
}
