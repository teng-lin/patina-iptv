import { expect, open, test } from "nsh/test";

const start = () => open("./App.tsx", { platform: "linux", width: 960, height: 720, clock: { time: 0 } });

async function check(actions: string, trace: string, owner = "guide") {
  const app = await start();
  for (const id of actions.split(" ")) await app.press("id:" + id);
  expect(app.texts()).toContain("events=" + trace);
  expect(app.texts()).toContain(owner);
}

test("focus-only refresh keeps distance and reads the current offer", async () => {
  await check("half refresh half big half", "D1D1");
});
test("fractional lines, sign, units, Shift and dominant axis", async () => {
  await check("half fraction fraction half up up right shift left line", "D0U0R0L0D0");
});
test("cancel and modifier interrupt accumulation", async () => {
  await check("half cancel half ctrl half", "");
});
test("page fallback never becomes a signed row", async () => {
  await check("signed big fast half pages half half", "[3]0[-9]0P0");
});
test("native scroll retires the previous callback", async () => {
  await check("half native replay guide replay half native", "", "native");
});
test("a blocked region neither scrolls nor sends", async () => {
  await check("blocked replay line", "", "blocked");
});
test("a silent cover or drawer transition cancels pending motion", async () => {
  await check("half cover cover half drawer drawer half", "");
});
test("one pan owns completion and suppresses focus", async () => {
  await check("start competing focus release end end focus", "D0F");
});
test("cancelled, stale and interrupted gestures do not commit", async () => {
  await check("start stop start abort end start cover cover end start refresh end", "");
});
test("idle threshold is inclusive, with no cooldown", async () => {
  const app = await start();
  await app.press("id:half");
  await app.clock!.runFor(221);
  await app.press("id:half");
  expect(app.texts()).toContain("events=");
  await app.clock!.runFor(220);
  await app.press("id:half");
  await app.press("id:line");
  expect(app.texts()).toContain("events=D0D0");
});
test("NSH grants a directional pan once and yields after retirement", async () => {
  const app = await start();
  await app.drag("id:pan", { x: -60, y: 0 });
  expect(app.texts()).toContain("events=");
  await app.drag("id:pan", { x: 60, y: 0 });
  expect(app.texts()).toContain("events=D0");
  await app.press("id:refresh");
  await app.drag("id:pan", { x: 60, y: 0 });
  expect(app.texts()).toContain("events=D0");
});
test("only the fractional remainder survives a threshold crossing", async () => {
  await check("partial partial refresh tail", "D0D1");
});
test("a detached input owner cannot accept queued wheel or pan completion", async () => {
  await check("hold detach late", "");
});
test("a live input owner accepts the same wheel and pan", async () => {
  await check("hold late", "D0R0");
});
test("default guide ownership on Linux", async () => {
  const app = await start();
  expect(app.texts()).toContain("default guide");
});
test("default native ownership on a phone leaves no listener", async () => {
  const app = await open("./App.tsx", { platform: "android", width: 360, height: 720 });
  expect(app.texts()).toContain("default native");
});
test("nonfinite input cancels the fraction and zero cannot dispatch", async () => {
  await check("half invalid half zero", "");
});
