import { expect, open, test } from "nsh/test";

async function start() {
  const app = await open("./App.tsx", {
    width: 480, height: 960, clock: { time: 0 }, host: { handlers: { channels: null, media: null } },
  });
  async function press(id: string, expected?: string) {
    await app.press("id:" + id);
    if (expected) expect(app.texts()).toContain(expected);
  }
  const sent = () => app.host.posts().map(({ name, data }) => {
    const v = data as { surface: number; mount: number; version: number; action: number };
    return [name, v.surface, v.mount, v.version, v.action].join("/");
  });
  return { press, sent };
}

const next = "channels/0/7/1/9", tune = "channels/0/7/1/11", resume = "media/0/8/1/21";

test("guide redraw keeps the facade and only explicit playback rights", async () => {
  const { press, sent } = await start();
  await press("both", "Local/Spring");
  await press("capture");
  await press("redraw");
  await press("same", "same true");
  await press("replay");
  expect(sent()).toEqual([next, tune, resume]);
});

test("frame updates revoke only stale offers before redraw", async () => {
  const { press, sent } = await start();
  await press("both");
  await press("capture");
  await press("change", "Fresh/Spring");
  expect(sent()).toEqual([resume]);
  await press("movie", "Fresh/Autumn");
  await press("same", "same true");
  await press("replay");
  expect(sent()).toEqual([resume]);
  await press("capture");
  await press("replay");
  expect(sent()).toEqual([resume, "channels/0/7/2/9", "channels/0/7/2/11", "media/0/8/2/22"]);
});

test("cover, drawer and invisible guide retire both lanes across restoration", async () => {
  for (const state of ["cover", "drawer", "inactive", "hidden"]) {
    const { press, sent } = await start();
    await press("both");
    await press("capture");
    await press(state, "absent");
    await press("replay");
    await press("restore", "Local/Spring");
    await press("retired", "retired true");
    await press("replay");
    expect(sent()).toEqual([]);
    await press("capture");
    await press("replay");
    expect(sent()).toEqual([next, tune, resume]);
  }
});

test("guide and pilot replacement retire the whole grant", async () => {
  for (const state of ["replace", "remount", "withdraw"]) {
    const { press, sent } = await start();
    await press("both");
    await press("capture");
    await press(state, state === "withdraw" ? "-/Spring" : "Local/Spring");
    if (state === "withdraw") await press("renew", "Local/Spring");
    await press("retired", "retired true");
    await press("replay");
    expect(sent()).toEqual([]);
  }
});

test("registration loss and owner cleanup revoke held access", async () => {
  for (const state of ["retire", "off"]) {
    const { press, sent } = await start();
    await press("both");
    await press("capture");
    await press(state);
    await press("replay");
    await press("retired", "retired true");
    expect(sent()).toEqual([]);
  }
});

test("requests never subscribe to an unrequested lane", async () => {
  for (const [request, reads] of [["none", "0/0"], ["channels", "1/0"], ["media", "0/1"]] as const) {
    const { press } = await start();
    await press(request);
    await press("reads", "reads " + reads);
    await press("reset");
    await press("change");
    await press("movie");
    await press("reads", "reads " + reads);
  }
});

test("covered and unmounted consumers release subscriptions", async () => {
  for (const state of ["cover", "off"]) {
    const { press } = await start();
    await press("both", "Local/Spring");
    await press(state);
    await press("reset");
    await press("change");
    await press("movie");
    await press("reads", "reads 0/0");
    if (state === "cover") await press("restore", "Fresh/Autumn");
  }
});

test("a foreign pilot cannot publish or dispatch through the local sibling", async () => {
  for (const state of ["foreignC", "foreignM"]) {
    const { press, sent } = await start();
    await press("both");
    await press("capture");
    await press(state);
    await press("replay");
    expect(sent()).toEqual([]);
    await press("capture");
    await press("replay");
    expect(sent()).toEqual(state === "foreignC" ? [resume] : [next, tune]);
    await press("reset", state === "foreignC" ? "-/Spring" : "Local/-");
  }
});

test("first access cannot select a window different from the guide", async () => {
  for (const state of ["foreignC", "foreignM"]) {
    const { press, sent } = await start();
    await press(state);
    await press("probe", "ready");
    await press(state === "foreignC" ? "firstC" : "firstM");
    expect(sent()).toEqual([]);
    await press(state === "foreignC" ? "firstM" : "firstC");
    expect(sent()).toEqual(state === "foreignC" ? [resume] : [next]);
  }
});

test("covering one window leaves the other window's held offer live", async () => {
  const { press, sent } = await start();
  await press("pair", "Local/Spring");
  await press("replay");
  await press("cover", "absent");
  await press("replay");
  await press("restore", "Local/Spring");
  await press("replay");
  const other = "media/1/8/1/21";
  expect(sent()).toEqual([next, other, other, other]);
});
