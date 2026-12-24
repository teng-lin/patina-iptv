// channelPages without a host. mixed/test-plugin-pages.py covers the real rail, Back and grants.
import { expect, open, test } from "nsh/test";

async function start(...steps: string[]) {
  const app = await open("./App.tsx", { platform: "linux", width: 700, height: 700 });
  for (const step of steps) await app.press("id:" + step);
  return { app, accent: () => app.viewStyle("id:accent")?.backgroundColor };
}

test("pages ask for channels, and for tune only when told to", async () => {
  const { app } = await start("shape");
  expect(JSON.parse(app.texts()[0]!)).toEqual([
    ["desk", "Desk", "channels", false, 0, null], ["boom", "Boom", "channels", false, 0, null]]);
});

test("an experience the host would drop or cut short is refused when it is built", async () => {
  const { app } = await start("refused");
  expect(JSON.parse(app.texts()[0]!)).toEqual(
    ["accepted", "destinations", "add[0].id", "add[0].capabilities[0]", "Page did not draw"]);
});

test("a mounted page updates in place through a withdrawal", async () => {
  const { app } = await start("mounted", "group");
  expect(app.shows("Sport")).toBe(true);
  await app.press("id:withdraw");
  expect(app.shows("No catalog")).toBe(true);
  await app.press("id:group");
  expect(app.shows("Sport")).toBe(true);
  expect(app.shows("Body 1")).toBe(true);
});

test("an older host draws the same page from each frame", async () => {
  const { app } = await start("older", "group");
  expect(app.shows("Sport")).toBe(true);
  expect(app.shows("Body 2")).toBe(true);
});

test("a header slot is drawn only when named", async () => {
  const { app } = await start("mounted");
  expect(app.count("id:band")).toBe(0);
  await app.press("id:header");
  expect(app.count("id:band")).toBe(1);
});

test("a theme inherits the host's colors, and tokens extend them", async () => {
  const { app, accent } = await start("mounted");
  expect(accent()).toBe("#74e4c4ff");
  await app.press("id:recolor");
  expect(accent()).toBe("#003366ff");
  expect(app.shows("Body 1")).toBe(true);
});

for (const step of ["extend", "edited"])
  test(`tokens are applied as given (${step})`, async () => {
    const { accent } = await start(step);
    expect(accent()).toBe("#ffaa00ff");
  });
