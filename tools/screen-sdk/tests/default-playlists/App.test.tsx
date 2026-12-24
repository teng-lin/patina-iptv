import { expect, open, test } from "nsh/test";

test("Playlist header and side sheet retain action state and callbacks", async () => {
  const app = await open("./App.tsx", { platform: "linux", width: 960, height: 600 });
  expect(app.shows("Choose a list")).toBe(true);
  expect(app.shows("Offline")).toBe(true);
  expect(app.accessibility("Close")?.disabled).toBe(true);
  expect(app.texts()).not.toContain("Close");
  expect(app.layout("Close")).toMatchObject({ width: 48, height: 48 });
  expect(app.accessibility("Add list")?.selected).toBe(true);
  expect(app.viewStyle("Remove list")?.backgroundColor).toBe("#5a2424ff");
  expect(app.layout("Remove list")?.width).toBe(372);
  await app.press("Add list");
  expect(app.shows("Adding")).toBe(true);
  await app.press("Remove list");
  expect(app.shows("Removing")).toBe(true);
});
