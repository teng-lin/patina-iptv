import { expect, open, test } from "nsh/test";

const preview = () => open("./App.tsx", {width: 540, height: 800, platform: "linux", clock:{time:0}});
const controls = ["button","card","station","drawer-close","dialog-close"];

test("each hit retires on replacement, stays disabled without an offer and restores", async () => {
  const app = await preview();
  let log = "_";
  for (const id of controls) {
    const name = "id:"+id;
    await app.press("id:old");
    await app.dragAndHold(name, {y:0}, {hold:100});
    await app.press("id:new");
    await app.drop();
    expect(app.texts()).toContain(log);
    await app.press(name);
    log += "B-"+id;
    expect(app.texts()).toContain(log);
    await app.dragAndHold(name, {y:0}, {hold:100});
    await app.press("id:off");
    await app.drop();
    expect(app.enabled(name)).toBe(false);
    expect(app.accessibility(name)?.disabled).toBe(true);
    expect(app.texts()).toContain(log);
    await app.press("id:old");
    await app.press(name);
    log += "A-"+id;
    expect(app.texts()).toContain(log);
  }
});

test("theme and semantic focus update without replacing a held offer or changing geometry", async () => {
  const app = await preview();
  const layout = app.layout("id:button");
  expect(layout).toEqual(app.layout("id:slot"));
  expect(app.viewStyle("id:button-surface")?.backgroundColor).toBe("#181818ff");
  await app.dragAndHold("id:button",{y:0},{hold:100});
  await app.press("id:focus");
  await app.press("id:light");
  await app.press("id:selected");
  expect(app.accessibility("id:button")?.selected).toBe(true);
  expect(app.layout("id:button")).toEqual(layout);
  expect(app.viewStyle("id:button-surface")?.backgroundColor).toBe("#eeeeeeff");
  expect(app.layout("id:dialog-close")?.height).toBe(52);
  await app.drop();
  expect(app.texts()).toContain("_A-button");
});

test("panel roles, child controls, custom content and close labels remain addressable", async () => {
  const app = await preview();
  expect(app.count("role:navigation[Channels]")).toBe(1);
  expect(app.count("role:dialog[Clear list?]")).toBe(1);
  expect(app.count("role:button[Film]")).toBe(1);
  expect(app.texts()).toContain("Decorative cover");
  await app.press("id:drawer >> role:button[Choose]");
  await app.press("id:dialog >> role:button[Cancel]");
  expect(app.texts()).toContain("_CA-dialog-close");
  await app.press("id:off");
  expect(app.count("role:button[Unavailable]")).toBe(1);
});

test("owner removal cancels pending press even when same offer returns", async () => {
  const app = await preview();
  await app.dragAndHold("id:button",{x:0},{hold:100});
  await app.press("id:away");
  expect(app.count("id:button")).toBe(0);
  await app.press("id:old");
  await app.drop();
  expect(app.texts()).toContain("_");
  await app.press("id:button");
  expect(app.texts()).toContain("_A-button");
});

test("hover reflects live theme and disabled state", async () => {
  const app = await preview();
  await app.hover("id:card");
  expect(app.viewStyle("id:card-surface")?.backgroundColor).toBe("#333333ff");
  await app.press("id:off");
  expect(app.viewStyle("id:card-surface")?.backgroundColor).toBe("#181818ff");
});

test("keyboard crosses one stop per action, including custom card content", async () => {
  const app = await preview();
  for (const history of ["_A-button", "_A-buttonA-card", "_A-buttonA-cardA-station"]) {
    await app.keyboard.press("tab");
    await app.keyboard.press("enter");
    expect(app.texts()).toContain(history);
  }
});

test("tablet drag, stale close and fresh selection stay distinct", async () => {
  const app = await open("./App.tsx", {width: 720, height: 960, platform:"android", clock:{time:0}});
  await app.drag("id:station", {y:120}, {hold:100});
  expect(app.texts()).toContain("_");
  await app.dragAndHold("id:dialog-close",{y:0},{hold:100});
  await app.press("id:new");
  await app.drop();
  expect(app.texts()).toContain("_");
  await app.press("id:station");
  expect(app.texts()).toContain("_B-station");
});

test("playing stays visible as focus and independent selection move", async () => {
  const app = await preview();
  const tile = app.layout("id:station");
  const name = app.layout("id:station-name")!;
  expect(app.count("id:station-playing")).toBe(1);
  expect(app.accessibility("id:station")?.label).toBe("En cours · Station");
  expect(app.accessibility("id:station")?.selected).toBe(false);
  expect(app.count("id:station-selected")).toBe(0);
  await app.press("id:focus");
  await app.press("id:selected");
  expect(app.accessibility("id:station")?.selected).toBe(true);
  expect(app.count("id:station-focus")).toBe(1);
  const playing = app.layout("id:station-playing")!;
  const tick = app.layout("id:station-selected")!;
  expect(playing.x + playing.width <= tick.x && tick.x + tick.width <= name.x).toBe(true);
  expect(app.texts()).toContain("✓");
  expect(app.texts()).toContain("▶");
  await app.press("id:focus");
  expect(app.count("id:station-playing")).toBe(1);
  expect(app.count("id:station-focus")).toBe(0);
  await app.press("id:playing");
  expect(app.count("id:station-playing")).toBe(0);
  expect(app.count("id:station-selected")).toBe(1);
  expect(app.accessibility("id:station")?.label).toBe("Station");
  expect(app.layout("id:station")).toEqual(tile);
  expect(app.layout("id:station-name")).toEqual(name);
});
