// Pages made by channelPages on the real rail. Run with python3 mixed/test-plugin-pages.py.
import { expect, open, test } from "nsh/test";

const desk = "id:destination-desk", back = "id:destination-close";
async function start(...steps: string[]) {
  const app = await open("./ComposedApp.tsx", { platform: "linux", width: 1000, height: 900 });
  for (const step of steps) await app.press(step);
  const log = () => JSON.parse(app.texts().find(t => t.startsWith('{"sent"'))!);
  const fill = (id: string) => app.viewStyle(id)?.backgroundColor;
  return { app, log, fill };
}

test("pages join the rail beside the built-in guide and ask for the catalog only", async () => {
  const { app } = await start();
  expect(app.shows("Built-in guide")).toBe(true);
  expect(app.shows("channel-catalog,extension-desk,extension-brief")).toBe(true);
  await app.press(desk);
  expect(app.shows("Garden Seeds")).toBe(true);
  expect(app.count("id:band")).toBe(1);
});

test("a catalog update reaches the page without mounting it again", async () => {
  const { app } = await start(desk, "id:update");
  expect(app.shows("Garden Edition 1")).toBe(true);
  expect(app.shows("Body 1")).toBe(true);
  await app.press("id:update");
  expect(app.shows("Garden Edition 2")).toBe(true);
  expect(app.shows("Body 1")).toBe(true);
});

test("Watch sends the current offer and a kept one from an older page is dead", async () => {
  const { app, log } = await start(desk, "id:save", "id:replay");
  expect(log().sent).toContain("[1:7]");
  await app.press("id:update");
  await app.press("id:replay");
  expect(log().sent.split("[1:7]").length).toBe(2);
  await app.press("id:watch");
  expect(log().sent).toContain("[2:7]");
});

for (const how of ["id:destination-close", "id:cover", "id:reinstall", "id:withdraw"])
  test(`${how.slice(3)} retires the page's kept commands`, async () => {
    const { app, log } = await start(desk, "id:save", how);
    if (how === "id:withdraw") {
      expect(app.shows("Withdrawn")).toBe(true);
      await app.press("id:replay");
      expect(log().sent).toBe("");
      await app.press(back);
    }
    expect(app.count(back)).toBe(0);
    await app.press("id:replay-kept");
    expect(log().sent).toBe("[retired]");
    expect(app.count(back)).toBe(0);
  });

test("a page opens another, and Back returns to the same view and focus", async () => {
  const { app, log } = await start(desk);
  for (let i = 0; i < 20 && log().inside !== "more 1"; i++) await app.keyboard.press("tab");
  expect(log().inside).toBe("more 1");
  await app.keyboard.press("enter");
  expect(app.count("id:brief")).toBe(1);
  expect(log().inside).toBe("");
  await app.press(back);
  expect(app.count("id:brief")).toBe(0);
  await app.waitUntil(() => log().inside === "more 1");
  expect(app.shows("Garden Seeds")).toBe(true);
  expect(app.shows("Body 1")).toBe(true);
});

test("pages follow the viewer's colors in place", async () => {
  const { app, fill } = await start(desk);
  expect(fill("id:page-desk")).toBe("#101820ff");
  expect(fill("id:band")).toBe("#74e4c4ff");
  await app.press("id:recolor");
  expect(fill("id:page-desk")).toBe("#ffffffff");
  expect(fill("id:band")).toBe("#003366ff");
  expect(app.shows("Body 1")).toBe(true);
});

test("pages can take the colors of their package's guide and leave the host's alone", async () => {
  const { app, fill } = await start("id:with-guide", desk);
  expect(fill("id:page-desk")).toBe("#201008ff");
  expect(fill("id:band")).toBe("#ffb040ff");
  expect(app.accessibility(back)?.name).toBe("Back");
  expect(app.texts().some((text) => text.includes("Back"))).toBe(false);
  expect(app.layout(back)).toMatchObject({ x: 20, y: 16, width: 48, height: 48 });
  expect(fill("id:destination-close-fill")).toBe("#fff4e0ff");
  await app.press("id:recolor");
  expect(fill("id:page-desk")).toBe("#201008ff");
  await app.press(back);
  expect(app.shows("Package guide")).toBe(true);
  expect(fill("id:host")).toBe("#ffffffff");
});

test("Back stays readable over colors that are not", async () => {
  const { fill } = await start("id:dim-colors", desk);
  expect(fill("id:destination-close-fill") === "#201008ff").toBe(false);
});

test("a header that fails leaves the page, and a page that fails leaves Back", async () => {
  const { app } = await start("id:broken-band", desk);
  expect(app.count("id:band")).toBe(0);
  expect(app.shows("Garden Seeds")).toBe(true);
  await app.press("id:fail");
  expect(app.shows("View unavailable")).toBe(true);
  await app.press(back);
  expect(app.count(back)).toBe(0);
});

test("removing the package returns the host whole", async () => {
  const { app } = await start("id:with-guide", "id:remove");
  expect(app.count(desk)).toBe(0);
  expect(app.shows("Built-in guide")).toBe(true);
  expect(app.shows("extension-")).toBe(false);
});
