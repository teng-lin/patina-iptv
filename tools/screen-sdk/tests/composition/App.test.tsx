// Registration, a card in another module's theme and guarded page history,
// joined in one shell. Run with python3 -B tools/screen-sdk/test_components.py.
import { expect, open, test } from "nsh/test";

async function start(...steps: string[]) {
  const app = await open("./App.tsx", { platform: "linux", width: 900, height: 800, clock: { time: 0 } });
  const press = async (...ids: string[]) => { for (const id of ids) await app.press("id:" + id); };
  const state = () => app.texts()[0];
  const log = () => app.texts()[1];
  const fill = (id: string) => app.viewStyle("id:" + id)?.backgroundColor;
  const pinned = (id: string) => app.accessibility("id:" + id)?.label;
  await press(...steps);
  return { app, press, state, log, fill, pinned };
}

test("two modules join at once and the card opens its page", async () => {
  const t = await start();
  expect(t.log()).toBe("log=start ok;");
  expect([t.app.count("id:now-card"), t.app.count("id:theme-dusk"), t.app.count("id:theme-paper")]).toEqual([1, 1, 1]);
  await t.press("now-card");
  expect(t.state()).toBe("pages=now ticket=1");
  expect(t.app.texts()).toContain("On now · Garden Hour");
  // The card stays mounted behind the page, where it must offer nothing.
  await t.press("offer", "back-now", "offer");
  expect(t.log()).toBe("log=start ok;offer false;offer true;");
});

test("a refused registration adds none of its modules", async () => {
  const t = await start("add-both");
  expect(t.log()).toBe("log=start ok;both collision add[1].id,collision add[1].now,collision add[1].later,collision add[1].now-card;");
  expect(t.app.count("id:theme-faint")).toBe(0);
  expect(t.app.count("id:now-card")).toBe(1);
});

test("the card takes each theme of the other module without remounting", async () => {
  const t = await start("pin-card");
  const seen = [t.fill("now-card-surface")];
  await t.press("theme-dusk");
  seen.push(t.fill("now-card-surface"));
  await t.press("theme-paper");
  seen.push(t.fill("now-card-surface"));
  expect(seen[2]).toBe("#f4f1eaff");
  expect(new Set(seen).size).toBe(3);
  await t.press("programme");
  expect(t.app.accessibility("id:now-card")?.label).toBe("On now · Studio News");
  expect(t.pinned("pin-card")).toBe("Pinned");
  await t.press("theme-host");
  expect(t.fill("now-card-surface")).toBe(seen[0]);
});

test("an open page and the card behind it change theme together and keep their state", async () => {
  const t = await start("pin-card", "now-card", "pin-now", "theme-paper");
  expect([t.fill("pin-now-surface"), t.fill("shell")]).toEqual(["#f4f1eaff", "#ffffffff"]);
  expect(t.state()).toBe("pages=now ticket=1");
  expect(t.pinned("pin-now")).toBe("Pinned");
  await t.press("back-now");
  expect(t.state()).toBe("pages= ticket=0");
  expect(t.fill("now-card-surface")).toBe("#f4f1eaff");
  expect(t.pinned("pin-card")).toBe("Pinned");
});

test("when the theme's module leaves, the host palette returns and stays", async () => {
  const t = await start("pin-card");
  const host = t.fill("now-card-surface");
  await t.press("theme-paper", "remove-looks");
  expect(t.app.count("id:theme-paper")).toBe(0);
  expect(t.fill("now-card-surface")).toBe(host);
  await t.press("add-looks");
  expect(t.app.count("id:theme-paper")).toBe(1);
  expect(t.fill("now-card-surface")).toBe(host);
  expect(t.pinned("pin-card")).toBe("Pinned");
});

test("an unreadable replacement theme leaves the host palette in place", async () => {
  const t = await start("add-faint");
  const host = [t.fill("shell"), t.fill("now-card-surface")];
  await t.press("theme-faint");
  expect(t.log()).toBe("log=start ok;faint ok;");
  expect([t.fill("shell"), t.fill("now-card-surface")]).toEqual(host);
});

test("a page pushes another, and Back returns to it with its state", async () => {
  const t = await start("now-card", "pin-now", "now-to-later");
  expect(t.state()).toBe("pages=now,later ticket=2");
  await t.press("native-back");
  expect(t.state()).toBe("pages=now ticket=3");
  expect(t.pinned("pin-now")).toBe("Pinned");
  await t.press("native-back");
  expect(t.state()).toBe("pages= ticket=0");
});

test("the host's refusal disables the card and closes the page", async () => {
  const t = await start("deny-now");
  expect(t.app.enabled("id:now-card")).toBe(false);
  const u = await start("now-card", "deny-later");
  expect(u.app.enabled("id:now-to-later")).toBe(false);
  await u.press("deny-now");
  expect(u.state()).toBe("pages= ticket=0");
});

test("a saved command cannot pass the host's refusal or a refused ticket", async () => {
  const t = await start("save", "deny-now", "open-saved");
  expect(t.state()).toBe("pages= ticket=0");
  const u = await start("refuse", "now-card");
  expect(u.state()).toBe("pages= ticket=0");
});

test("cover closes the history, and a command saved before it stays retired", async () => {
  const t = await start("save", "now-card", "now-to-later", "cover");
  expect(t.state()).toBe("pages= ticket=0");
  expect(t.app.count("id:now-card")).toBe(0);
  await t.press("uncover", "open-saved");
  expect(t.state()).toBe("pages= ticket=0");
  await t.press("now-card");
  expect(t.state()).toBe("pages=now ticket=3");
});

test("a new host mount closes pages whose ticket is still held", async () => {
  const t = await start("now-card", "now-to-later", "remount");
  expect(t.state()).toBe("pages= ticket=0");
  await t.press("now-card");
  expect(t.state()).toBe("pages=now ticket=3");
});

test("another owner's ticket closes the pages and is left alone", async () => {
  const t = await start("now-card", "other-owner");
  expect(t.state()).toBe("pages= ticket=900");
});

for (const how of ["unshare", "remove-schedule"])
  test(`${how} takes the card and every page but not the themes`, async () => {
    const t = await start("theme-paper", "now-card", "now-to-later", how);
    expect(t.state()).toBe("pages= ticket=0");
    expect(t.app.count("id:now-card")).toBe(0);
    expect(t.fill("shell")).toBe("#ffffffff");
  });

for (const [change, opened] of [["light-later", "pages=now ticket=1"], ["replace-later", "pages= ticket=0"]])
  test(`a held card press after ${change} ends at ${opened}`, async () => {
    const t = await start(change);
    const before = t.fill("shell");
    await t.app.dragAndHold("id:now-card", { x: 0, y: 0 }, { hold: 0 });
    try {
      expect(t.fill("shell")).toBe(before);
      await t.app.clock!.runFor(300);
      expect(t.fill("shell") === before).toBe(change === "replace-later");
    } finally {
      await t.app.drop();
    }
    expect(t.state()).toBe(opened);
    // The contrasting control: a fresh press works in both cases.
    if (change === "replace-later") {
      await t.press("now-card");
      expect(t.state()).toBe("pages=now ticket=1");
    }
  });
