import { expect, open, test } from "nsh/test";

test("Multiview preserves hint, toolbar, tile and focused menu actions", async () => {
  const app = await open("./App.tsx", { platform: "linux", width: 390, height: 600 });
  expect(app.shows("Choose a tile")).toBe(true);
  expect(app.shows("Hidden")).toBe(false);
  expect(app.shows("2 of 4")).toBe(true);
  expect(app.accessibility("Add screen")?.role).toBe("button");
  expect(app.accessibility("Remove River")?.role).toBe("button");
  expect(app.layout("id:remove")?.width).toBe(40);
  expect(app.layout("id:remove")?.height).toBe(40);
  expect(app.viewStyle("id:remove")?.backgroundColor).toBe("#123456ff");
  expect(app.accessibility("Listen")?.role).toBe("menuitem");
  expect(app.accessibility("Listen")?.selected).toBe(false);
  expect(app.accessibility("Expand")?.selected).toBe(true);
  expect(app.layout("Expand")?.height).toBe(44);
  expect(app.viewStyle("Expand")?.backgroundColor).toBe("#c8ddebff");
  await app.press("id:add");
  await app.press("id:remove");
  await app.press("Expand");
  await app.press("Listen");
  expect(app.shows("Start A R E L")).toBe(true);
});
